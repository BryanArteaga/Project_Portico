//! F3: cliente Android de Pórtico. Recibe access units H.264 por TCP y las
//! decodifica directamente sobre el `ANativeWindow` de la Activity.
//!
//! No usa Kotlin, Java, Gradle ni Android Studio. `cargo-apk` genera el
//! manifiesto a partir de `[package.metadata.android]` en `Cargo.toml`.

#![cfg(target_os = "android")]

use android_activity::input::{InputEvent, MotionAction};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
};
use ndk::media::media_format::MediaFormat;
use ndk::native_window::NativeWindow;
use portico_wire::{
    decode, encode, Feedback, Hello, Input, Message, CODEC_H264, FLAG_KEYFRAME, INPUT_TOUCH,
    MAX_FRAME_LEN, SOURCE_TOUCH, VERSION,
};

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const HOST: &str = "127.0.0.1";
const PORT: u16 = 8787;
const WIDTH: u16 = 800;
const HEIGHT: u16 = 1280;
const FPS: u64 = 60;

struct Frame {
    pts: u32,
    key: bool,
    data: Vec<u8>,
    arrived: Instant,
}

type Queue = Arc<Mutex<VecDeque<Frame>>>;
type Writer = Arc<Mutex<Option<TcpStream>>>;

/// Frames descartados por cola llena desde el último `Feedback`. Se pone a
/// cero al reportar para que el host vea la tendencia, no un total acumulado.
type Dropped = Arc<AtomicU64>;

/// Eventos táctiles pendientes, coordinados por `android_main` y el hilo de red.
type TouchQueue = Arc<Mutex<VecDeque<Input>>>;

/// Normaliza una coordenada de la vista a 0..65535. Android entrega píxeles
/// relativos al `ANativeWindow` de la Activity.
fn normalize(coord: f32, size: u16) -> u16 {
    if !coord.is_finite() || size == 0 {
        return 0;
    }
    ((coord / size as f32) * 65535.0).round().clamp(0.0, 65535.0) as u16
}

/// Convierte un `MotionEvent` a mensajes del wire. Los dedos secundarios se
/// ignoran en v1: el protocolo representa un único puntero activo.
fn motion_inputs(event: &android_activity::input::MotionEvent<'_>) -> Vec<Input> {
    let action = event.action();
    let pointer_index = if matches!(action, MotionAction::Down | MotionAction::Up) {
        event.pointer_index()
    } else {
        0
    };
    let Some(pointer) = event.pointers().nth(pointer_index) else {
        return Vec::new();
    };
    let down = matches!(
        action,
        MotionAction::Down | MotionAction::Move | MotionAction::PointerDown
    );
    let pressure = if down {
        ((pointer.pressure().clamp(0.0, 1.0)) * 65535.0).round() as u16
    } else {
        0
    };
    vec![Input {
        source: SOURCE_TOUCH,
        id: pointer.pointer_id() as u16,
        x: normalize(pointer.x(), WIDTH),
        y: normalize(pointer.y(), HEIGHT),
        pressure,
        buttons: if down { 1 } else { 0 },
        ts_us: 0,
    }]
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    println!("[portico] android_main iniciado");

    let queue: Queue = Arc::new(Mutex::new(VecDeque::with_capacity(4)));
    let writer: Writer = Arc::new(Mutex::new(None));
    let touches: TouchQueue = Arc::new(Mutex::new(VecDeque::with_capacity(16)));
    let stop = Arc::new(AtomicBool::new(false));
    let dropped: Dropped = Arc::new(AtomicU64::new(0));

    let mut codec: Option<MediaCodec> = None;
    // Se conserva vivo mientras el codec esté configurado sobre esa superficie.
    let mut _window: Option<NativeWindow> = None;
    let mut network: Option<thread::JoinHandle<()>> = None;
    let mut pending: HashMap<u32, Instant> = HashMap::new();
    let mut submitted = 0u64;
    let mut rendered = 0u64;
    let mut inputs_sent = 0u64;
    let mut last_report = Instant::now();

    loop {
        let mut destroy = false;
        let mut init = false;
        let mut terminate = false;

        app.poll_events(Some(Duration::from_millis(8)), |event| match event {
            PollEvent::Main(MainEvent::InitWindow { .. }) => init = true,
            PollEvent::Main(MainEvent::TerminateWindow { .. }) => terminate = true,
            PollEvent::Main(MainEvent::Destroy) => destroy = true,
            PollEvent::Main(MainEvent::InputAvailable) => {
                match app.input_events_iter() {
                    Ok(mut iter) => loop {
                        let read = iter.next(|input| match input {
                            InputEvent::MotionEvent(motion) => {
                                let mut queue = touches.lock().unwrap();
                                queue.extend(motion_inputs(&motion));
                                while queue.len() > 16 {
                                    queue.pop_front();
                                }
                                InputStatus::Handled
                            }
                            _ => InputStatus::Unhandled,
                        });
                        if !read {
                            break;
                        }
                    },
                    Err(error) => println!("[portico] input_events_iter: {}", error),
                }
            }
            _ => {}
        });

        if destroy {
            break;
        }
        if terminate {
            println!("[portico] TerminateWindow, soltando MediaCodec");
            // Despedida ordenada antes de cerrar: el host lo registra y deja
            // de esperar frames de esta conexión.
            if let Some(socket) = writer.lock().unwrap().as_mut() {
                let _ = socket.write_all(&encode(&Message::Goodbye(4)));
            }
            stop.store(true, Ordering::SeqCst);
            codec = None;
            _window = None;
            *writer.lock().unwrap() = None;
            pending.clear();
        }
        // Los eventos táctiles salen por el mismo socket que el Feedback,
        // bajo el mutex del escritor: no compiten con la lectura de frames.
        {
            let pending: Vec<Input> = {
                let mut q = touches.lock().unwrap();
                q.drain(..).collect()
            };
            if !pending.is_empty() {
                if let Some(socket) = writer.lock().unwrap().as_mut() {
                    for input in pending {
                        if socket.write_all(&encode(&Message::Input(input))).is_err() {
                            break;
                        }
                        inputs_sent += 1;
                        if inputs_sent == 1 || inputs_sent % 60 == 0 {
                            println!(
                                "[portico] input #{}: x={} y={} p={} down={}",
                                inputs_sent, input.x, input.y, input.pressure, input.pressure > 0
                            );
                        }
                    }
                }
            }
        }

        if init {
            if let Some(native_window) = app.native_window() {
                match make_codec(&native_window) {
                    Ok(decoder) => {
                        println!(
                            "[portico] MediaCodec listo para {}x{}",
                            native_window.width(),
                            native_window.height()
                        );
                        _window = Some(native_window);
                        codec = Some(decoder);
                        stop.store(false, Ordering::SeqCst);
                        if network.is_none() {
                            let q = Arc::clone(&queue);
                            let w = Arc::clone(&writer);
                            let s = Arc::clone(&stop);
                            let dropped_network = Arc::clone(&dropped);
                            network = Some(thread::spawn(move || {
                                network_loop(q, w, s, dropped_network)
                            }));
                        }
                    }
                    Err(error) => println!("[portico] no se pudo crear MediaCodec: {}", error),
                }
            }
        }

        if let Some(decoder) = codec.as_ref() {
            let (new_submitted, new_rendered) =
                service_codec(decoder, &queue, &writer, &mut pending, &dropped);
            submitted += new_submitted;
            rendered += new_rendered;
            if last_report.elapsed() >= Duration::from_secs(2) {
                println!(
                    "[portico] enviados={} renderizados={} cola={}",
                    submitted,
                    rendered,
                    queue.lock().unwrap().len()
                );
                last_report = Instant::now();
            }
        }
    }

    stop.store(true, Ordering::SeqCst);
    if let Some(handle) = network.take() {
        let _ = handle.join();
    }
    println!("[portico] android_main terminado");
}

fn make_codec(window: &NativeWindow) -> Result<MediaCodec, String> {
    let codec = MediaCodec::from_decoder_type("video/avc").ok_or("sin decodificador video/avc")?;
    let mut format = MediaFormat::new();
    format.set_str("mime", "video/avc");
    format.set_i32("width", WIDTH as i32);
    format.set_i32("height", HEIGHT as i32);
    format.set_i32("max-input-size", 2 * 1024 * 1024);
    codec
        .configure(&format, Some(window), MediaCodecDirection::Decoder)
        .map_err(|e| format!("configure: {:?}", e))?;
    codec.start().map_err(|e| format!("start: {:?}", e))?;
    Ok(codec)
}

fn network_loop(queue: Queue, writer: Writer, stop: Arc<AtomicBool>, dropped: Dropped) {
    let mut intentos = 0u32;
    while !stop.load(Ordering::SeqCst) {
        intentos += 1;
        let mut stream = match TcpStream::connect((HOST, PORT)) {
            Ok(stream) => stream,
            Err(error) => {
                if intentos == 1 || intentos % 20 == 0 {
                    println!(
                        "[portico] conectando a {}:{} (intento {}): {}",
                        HOST, PORT, intentos, error
                    );
                }
                thread::sleep(Duration::from_millis(500));
                continue;
            }
        };
        let _ = stream.set_nodelay(true);

        let hello = Hello {
            version: VERSION,
            panel_w: WIDTH,
            panel_h: HEIGHT,
            refresh_hz: FPS as u16,
            density_dpi: 240,
            codecs: CODEC_H264,
            input_caps: INPUT_TOUCH,
            max_decode_w: 1920,
            max_decode_h: 1280,
            reserved: 0,
        };
        if stream.write_all(&encode(&Message::Hello(hello))).is_err() {
            thread::sleep(Duration::from_millis(500));
            continue;
        }

        let mut ack = [0u8; 14 + 16];
        if stream.read_exact(&mut ack).is_err() {
            println!("[portico] el host cerró antes del HelloAck");
            thread::sleep(Duration::from_millis(500));
            continue;
        }
        match decode(&ack) {
            Ok(Message::HelloAck(a)) => {
                println!(
                    "[portico] negociado {}x{} @ {} fps, codec {}, {} bps (conexión {})",
                    a.width, a.height, a.fps, a.codec, a.bitrate_bps, intentos
                );
                // R6: el primer access unit después de cada conexión debe ser
                // un IDR, o el decodificador arranca en negro.
                if let Err(error) = stream.write_all(&encode(&Message::KeyframeReq)) {
                    println!("[portico] no se pudo pedir keyframe: {}", error);
                    continue;
                }
            }
            other => {
                println!("[portico] handshake inesperado: {:?}", other.map(|_| ()));
                thread::sleep(Duration::from_millis(500));
                continue;
            }
        }

        if let Ok(clone) = stream.try_clone() {
            *writer.lock().unwrap() = Some(clone);
        }
        println!("[portico] recibiendo frames");
        read_frames(&mut stream, &queue, &stop, &dropped);
        *writer.lock().unwrap() = None;
        if !stop.load(Ordering::SeqCst) {
            println!("[portico] host desconectado, reintentando");
            thread::sleep(Duration::from_millis(500));
        }
    }
}

fn read_frames(stream: &mut TcpStream, queue: &Queue, stop: &AtomicBool, dropped: &Dropped) {
    let mut header = [0u8; 14];
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        if stream.read_exact(&mut header).is_err() {
            return;
        }
        let length = u32::from_le_bytes([header[10], header[11], header[12], header[13]]) as usize;
        if length == 0 || length as u32 > MAX_FRAME_LEN {
            println!("[portico] longitud de frame inválida: {}", length);
            return;
        }
        let mut payload = vec![0u8; length];
        if stream.read_exact(&mut payload).is_err() {
            return;
        }
        let mut message = header.to_vec();
        message.extend_from_slice(&payload);

        match decode(&message) {
            Ok(Message::Frame { pts, flags, payload }) => {
                let frame = Frame {
                    pts,
                    key: flags & FLAG_KEYFRAME != 0,
                    data: payload.to_vec(),
                    arrived: Instant::now(),
                };
                let mut q = queue.lock().unwrap();
                while q.len() >= 3 {
                    q.pop_front();
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
                q.push_back(frame);
            }
            Ok(Message::Goodbye(reason)) => {
                println!("[portico] el host despidió con razón {}", reason);
                return;
            }
            Err(error) => {
                println!("[portico] mensaje inválido: {:?}", error);
                return;
            }
            _ => {}
        }
    }
}

/// Entrega un access unit al codec y drena los buffers listos para pantalla.
/// Devuelve (enviados, renderizados) en esta pasada.
fn service_codec(
    codec: &MediaCodec,
    queue: &Queue,
    writer: &Writer,
    pending: &mut HashMap<u32, Instant>,
    dropped: &Dropped,
) -> (u64, u64) {
    let mut sent = 0;
    let mut shown = 0;

    // El guard se suelta al terminar la sentencia: en edición 2021 un `if let`
    // directo sobre `lock()` mantendría el mutex dentro del bloque.
    let next = queue.lock().unwrap().pop_front();
    if let Some(frame) = next {
        match codec.dequeue_input_buffer(Duration::ZERO) {
            Ok(DequeuedInputBufferResult::Buffer(mut buffer)) => {
                let destination = buffer.buffer_mut();
                let length = frame.data.len().min(destination.len());
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        frame.data.as_ptr(),
                        destination.as_mut_ptr() as *mut u8,
                        length,
                    );
                }
                let pts_us = (frame.pts as u64) * 1_000_000 / FPS;
                match codec.queue_input_buffer(buffer, 0, length, pts_us, 0) {
                    Ok(()) => {
                        if frame.key {
                            println!("[portico] keyframe pts={} ({} bytes)", frame.pts, length);
                        }
                        pending.insert(frame.pts, frame.arrived);
                        sent = 1;
                    }
                    Err(error) => println!("[portico] queue_input_buffer: {:?}", error),
                }
            }
            Ok(DequeuedInputBufferResult::TryAgainLater) => {
                queue.lock().unwrap().push_front(frame);
            }
            Err(error) => {
                println!("[portico] dequeue_input_buffer: {:?}", error);
                queue.lock().unwrap().push_front(frame);
            }
        }
    }

    loop {
        match codec.dequeue_output_buffer(Duration::ZERO) {
            Ok(DequeuedOutputBufferInfoResult::Buffer(buffer)) => {
                let pts = (buffer.info().presentation_time_us().max(0) as u64 * FPS / 1_000_000)
                    as u32;
                if let Some(arrived) = pending.remove(&pts) {
                    let decode_ms = arrived.elapsed().as_millis().min(u16::MAX as u128) as u16;
                    let depth = queue.lock().unwrap().len().min(u8::MAX as usize) as u8;
                    if let Some(socket) = writer.lock().unwrap().as_mut() {
                        let recientes = dropped.swap(0, Ordering::Relaxed);
                        let feedback = Feedback {
                            pts,
                            decode_ms,
                            queue_depth: depth,
                            dropped: recientes.min(u8::MAX as u64) as u8,
                        };
                        let _ = socket.write_all(&encode(&Message::Feedback(feedback)));
                    }
                }
                if codec.release_output_buffer(buffer, true).is_err() {
                    break;
                }
                shown += 1;
            }
            Ok(DequeuedOutputBufferInfoResult::OutputFormatChanged) => {
                println!("[portico] formato de salida: {}", codec.output_format());
            }
            Ok(DequeuedOutputBufferInfoResult::TryAgainLater)
            | Ok(DequeuedOutputBufferInfoResult::OutputBuffersChanged) => break,
            Err(error) => {
                println!("[portico] dequeue_output_buffer: {:?}", error);
                break;
            }
        }
    }

    (sent, shown)
}
