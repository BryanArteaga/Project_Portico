//! F3: captura el monitor extendido, codifica H.264 y lo sirve por TCP.
//!
//! El output de F2 debe estar activo. Este binario no modifica DRM ni la
//! configuración de niri: sólo abre un ScreenCast, encodea con VA-API y
//! publica access units Annex-B con el protocolo de `portico-wire`.

use std::collections::VecDeque;
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use portico_wire::{
    decode, encode, negotiate, HelloAck, Message, CODEC_H264, FLAG_KEYFRAME, VERSION,
};

static RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn on_signal(_sig: i32) {
    RUNNING.store(false, Ordering::SeqCst);
}

extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
}

const AUD: [u8; 4] = [0x00, 0x00, 0x01, 0x09];

#[derive(Clone)]
struct Options {
    output: String,
    port: u16,
    width: u16,
    height: u16,
    fps: u8,
    bitrate_kbps: u32,
    script: String,
    drm_format: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            output: "HDMI-A-1".into(),
            port: 8787,
            width: 800,
            height: 1280,
            fps: 60,
            bitrate_kbps: 7000,
            script: "scripts/screencast.py".into(),
            drm_format: None,
        }
    }
}

fn parse_args() -> Options {
    let mut opt = Options::default();
    let args: Vec<String> = env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--output" => opt.output = value.unwrap_or(opt.output),
            "--port" => opt.port = value.and_then(|s| s.parse().ok()).unwrap_or(opt.port),
            "--width" => opt.width = value.and_then(|s| s.parse().ok()).unwrap_or(opt.width),
            "--height" => opt.height = value.and_then(|s| s.parse().ok()).unwrap_or(opt.height),
            "--fps" => opt.fps = value.and_then(|s| s.parse().ok()).unwrap_or(opt.fps),
            "--bitrate" => {
                opt.bitrate_kbps = value
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(opt.bitrate_kbps)
            }
            "--script" => opt.script = value.unwrap_or(opt.script),
            "--drm-format" => opt.drm_format = value,
            _ => {}
        }
        i += 2;
    }
    opt
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Mantiene el D-Bus abierto y entrega el id del nodo de PipeWire.
fn start_screencast(opt: &Options) -> Result<(ChildGuard, u32), String> {
    let mut child = Command::new("python3")
        .arg(&opt.script)
        .arg(&opt.output)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("no se pudo lanzar {}: {}", opt.script, e))?;

    let stdout = child.stdout.take().ok_or("sin stdout en ScreenCast")?;
    let mut reader = BufReader::new(stdout);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut node = None;
    let mut line = String::new();
    while Instant::now() < deadline {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                if let Some(value) = line.strip_prefix("node=") {
                    node = value.trim().parse::<u32>().ok();
                    break;
                }
            }
            Err(e) => return Err(format!("leyendo ScreenCast: {}", e)),
        }
    }

    let node = node.ok_or("niri no publicó el nodo de PipeWire")?;
    // El resto del stdout se descarta en un hilo para que el pipe no se llene.
    thread::spawn(move || {
        let mut sink = reader;
        let mut discard = [0u8; 256];
        while RUNNING.load(Ordering::SeqCst) && sink.read(&mut discard).unwrap_or(0) > 0 {}
    });
    Ok((ChildGuard(child), node))
}

/// Extrae el modifier que VA-API sabe importar de los formatos que anuncia
/// el nodo. En esta máquina es `0x0200000000000901`; si no está, se usa el
/// primero. `0` significa linear y GStreamer lo escribe sin sufijo.
fn pick_modifier(node: u32) -> Result<u64, String> {
    let dump = Command::new("pw-dump")
        .output()
        .map_err(|e| format!("pw-dump: {}", e))?;
    let text = String::from_utf8_lossy(&dump.stdout);
    let start = text
        .find(&format!("\"id\": {},", node))
        .ok_or("nodo no encontrado en pw-dump")?;
    let rest = &text[start..];
    let stop = rest.find("\n  },").unwrap_or(rest.len());
    let object = &rest[..stop];
    let mod_start = object
        .find("\"modifier\": {")
        .ok_or("el nodo no anuncia modifiers")?;
    let mod_block = &object[mod_start..];
    let mod_end = mod_block.find('}').unwrap_or(mod_block.len());
    let mod_block = &mod_block[..mod_end];

    let mut values = Vec::new();
    for part in mod_block.split(',') {
        if let Some((_, value)) = part.split_once(':') {
            if let Ok(number) = value.trim().trim_matches('"').parse::<u64>() {
                values.push(number);
            }
        }
    }
    if values.is_empty() {
        return Err("sin valores de modifier".into());
    }
    let preferred = 0x0200_0000_0000_0901u64;
    Ok(if values.contains(&preferred) {
        preferred
    } else {
        values[0]
    })
}

fn drm_name(modifier: u64) -> String {
    // BGRx en DRM es XR24 (misos bytes, orden de canales invertido).
    if modifier == 0 {
        "XR24".to_string()
    } else {
        format!("XR24:0x{:016x}", modifier)
    }
}

struct FrameQueue {
    items: Mutex<VecDeque<Vec<u8>>>,
    ready: Condvar,
    dropped: AtomicU64,
}

impl FrameQueue {
    fn new() -> Self {
        Self {
            items: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
            dropped: AtomicU64::new(0),
        }
    }

    /// Como máximo dos frames esperando: se descarta el más viejo.
    fn push(&self, frame: Vec<u8>) {
        let mut q = self.items.lock().unwrap();
        while q.len() >= 2 {
            q.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        q.push_back(frame);
        self.ready.notify_one();
    }

    fn pop(&self) -> Option<Vec<u8>> {
        let mut q = self.items.lock().unwrap();
        while q.is_empty() && RUNNING.load(Ordering::SeqCst) {
            q = self.ready.wait_timeout(q, Duration::from_millis(250)).unwrap().0;
        }
        q.pop_front()
    }
}

type Connection = Arc<Mutex<Option<TcpStream>>>;

fn serve(listener: TcpListener, queue: Arc<FrameQueue>, ack: Arc<Mutex<Option<HelloAck>>>) {
    let connection: Connection = Arc::new(Mutex::new(None));

    // Escritor: un mensaje completo por write_all para no mezclar frames.
    let writer_conn = Arc::clone(&connection);
    let writer_queue = Arc::clone(&queue);
    thread::spawn(move || {
        while RUNNING.load(Ordering::SeqCst) {
            let Some(frame) = writer_queue.pop() else { break };
            let mut guard = writer_conn.lock().unwrap();
            let Some(stream) = guard.as_mut() else { continue };
            if let Err(e) = stream.write_all(&frame) {
                eprintln!("escribiendo frame: {}", e);
                *guard = None;
            }
        }
    });

    // Lectores: handshake y mensajes de vuelta (Feedback, Input, Ping...).
    thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let _ = stream.set_nodelay(true);
            let mut hello_buf = [0u8; 14 + 21];
            if stream.read_exact(&mut hello_buf).is_err() {
                continue;
            }
            let hello = match decode(&hello_buf) {
                Ok(Message::Hello(h)) => h,
                _ => {
                    let _ = stream.write_all(&encode(&Message::Goodbye(3)));
                    continue;
                }
            };
            let negotiated = match negotiate(VERSION, CODEC_H264, &hello) {
                Ok(a) => a,
                Err(_) => {
                    let _ = stream.write_all(&encode(&Message::Goodbye(2)));
                    continue;
                }
            };
            let ack_bytes = encode(&Message::HelloAck(negotiated));
            if stream.write_all(&ack_bytes).is_err() {
                continue;
            }
            println!(
                "tablet conectada: {}x{} @ {} fps, codec {}",
                negotiated.width, negotiated.height, negotiated.fps, negotiated.codec
            );
            *ack.lock().unwrap() = Some(negotiated);
            let reader = match stream.try_clone() {
                Ok(r) => r,
                Err(_) => continue,
            };
            *connection.lock().unwrap() = Some(stream);
            read_messages(reader, Arc::clone(&queue));
            *connection.lock().unwrap() = None;
            ack.lock().unwrap().take();
        }
    });
}

fn read_messages(mut reader: TcpStream, queue: Arc<FrameQueue>) {
    let mut header = [0u8; 14];
    loop {
        if reader.read_exact(&mut header).is_err() {
            return;
        }
        let len = u32::from_le_bytes([header[10], header[11], header[12], header[13]]) as usize;
        if len > 4 * 1024 * 1024 {
            return;
        }
        let mut payload = vec![0u8; len];
        if reader.read_exact(&mut payload).is_err() {
            return;
        }
        let mut buf = header.to_vec();
        buf.extend_from_slice(&payload);
        match decode(&buf) {
            Ok(Message::Feedback(f)) => {
                println!(
                    "Feedback pts={} latencia={}ms cola={} descartados={}",
                    f.pts, f.decode_ms, f.queue_depth, f.dropped
                );
            }
            Ok(Message::Ping) => {
                // La respuesta se escribe por el hilo escritor para no
                // competir con los frames.
                queue.push(encode(&Message::Pong));
            }
            Ok(Message::Goodbye(reason)) => {
                println!("tablet despidió con razón {}", reason);
                return;
            }
            Ok(Message::Hello(_)) => {
                let _ = reader.write_all(&encode(&Message::Goodbye(3)));
                return;
            }
            Err(e) => {
                println!("mensaje inválido de la tablet: {:?}", e);
                return;
            }
            _ => {}
        }
    }
}

fn is_keyframe(unit: &[u8]) -> bool {
    let mut i = 0;
    while let Some(rel) = unit[i..].windows(3).position(|w| w == [0, 0, 1]) {
        let at = i + rel + 3;
        if at < unit.len() {
            let nal = unit[at] & 0x1f;
            if nal == 5 {
                return true;
            }
            i = at;
        } else {
            break;
        }
    }
    false
}

fn main() -> Result<(), String> {
    unsafe {
        signal(2, on_signal as *const () as usize);
        signal(15, on_signal as *const () as usize);
    }
    let opt = parse_args();

    let (_cast, node) = start_screencast(&opt)?;
    println!("ScreenCast node={}", node);

    let modifier = match &opt.drm_format {
        Some(value) => value.clone(),
        None => drm_name(pick_modifier(node)?),
    };
    println!("drm-format={}", modifier);

    let caps = format!(
        "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format={},width={},height={}",
        modifier, opt.width, opt.height
    );
    let bitrate = format!("bitrate={}", opt.bitrate_kbps);
    let key_int_max = format!("key-int-max={}", opt.fps);
    println!(
        "cadena: pipewiresrc path={} ! {} ! vapostproc ! VAMemory/NV12 ! vah264enc {} {} aud=true ! h264parse",
        node, caps, bitrate, key_int_max
    );

    let mut encoder_child = Command::new("gst-launch-1.0")
        .args([
            "-q",
            "pipewiresrc",
            &format!("path={}", node),
            "!",
            &caps,
            "!",
            "vapostproc",
            "!",
            "video/x-raw(memory:VAMemory),format=NV12",
            "!",
            "vah264enc",
            &bitrate,
            &key_int_max,
            "aud=true",
            "!",
            "h264parse",
            "config-interval=-1",
            "!",
            "fdsink",
            "fd=1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("gst-launch: {}", e))?;
    let mut encoded = encoder_child.stdout.take().ok_or("sin stdout del encoder")?;

    let queue = Arc::new(FrameQueue::new());
    let ack: Arc<Mutex<Option<HelloAck>>> = Arc::new(Mutex::new(None));
    let listener = TcpListener::bind(("127.0.0.1", opt.port))
        .map_err(|e| format!("escucha en {}: {}", opt.port, e))?;
    serve(listener, Arc::clone(&queue), Arc::clone(&ack));
    println!("esperando tablet en 127.0.0.1:{}", opt.port);

    let start = Instant::now();
    let mut pending = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    let mut pts = 0u32;
    while RUNNING.load(Ordering::SeqCst) {
        let n = match encoded.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => return Err(format!("leyendo encoder: {}", e)),
        };
        pending.extend_from_slice(&chunk[..n]);

        loop {
            let Some(rel) = pending.windows(4).position(|w| w == AUD) else { break };
            let mut boundary = rel;
            if boundary > 0 && pending[boundary - 1] == 0 {
                boundary -= 1; // start code de 4 bytes
            }
            if boundary > 0 {
                let unit: Vec<u8> = pending.drain(..boundary).collect();
                if !unit.is_empty() {
                    let flags = if is_keyframe(&unit) {
                        FLAG_KEYFRAME
                    } else {
                        0
                    };
                    let message = encode(&Message::Frame {
                        pts,
                        flags,
                        payload: &unit,
                    });
                    queue.push(message);
                    pts = pts.wrapping_add(1);
                }
            } else {
                pending.drain(..1);
            }
        }
        if pending.len() > 2 * 1024 * 1024 {
            pending.drain(..pending.len() - 1024 * 1024);
            eprintln!("descartando bytes sin AUD (stream desincronizado)");
        }
    }

    let _ = encoder_child.kill();
    let _ = encoder_child.wait();
    println!(
        "F3 terminado: {} frames, {} descartados, {} ms",
        pts,
        queue.dropped.load(Ordering::Relaxed),
        start.elapsed().as_millis()
    );
    Ok(())
}
