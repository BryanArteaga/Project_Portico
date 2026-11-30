//! F3: captura el monitor extendido, codifica H.264 y lo sirve por TCP.
//!
//! El output de F2 debe estar activo. Este binario no modifica DRM ni la
//! configuración de niri: sólo abre un ScreenCast, encodea con VA-API y
//! publica access units Annex-B con el protocolo de `portico-wire`.

use std::collections::VecDeque;
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use portico_wire::{
    decode, encode, negotiate, HelloAck, Input, Message, CODEC_H264, FLAG_KEYFRAME,
    SOURCE_PEN, SOURCE_TOUCH, VERSION,
};

#[path = "../bitrate.rs"]
mod bitrate;
#[path = "../eventos.rs"]
mod eventos;
#[path = "../uinput.rs"]
mod uinput;

use bitrate::{Action, BitrateController};
use uinput::{to_output, Desktop, Touch, VirtualTouch};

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
    encoder_script: String,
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
            encoder_script: "scripts/encode.py".into(),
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
            "--encoder-script" => opt.encoder_script = value.unwrap_or(opt.encoder_script),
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

/// Canal de control hacia `scripts/encode.py`. Se reconecta en cada comando:
/// así un reinicio del codificador no deja el host con un socket cerrado.
struct EncoderControl {
    path: PathBuf,
    stream: Mutex<Option<UnixStream>>,
}

impl EncoderControl {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            stream: Mutex::new(None),
        }
    }

    fn send(&self, command: &str) -> Result<(), String> {
        let mut guard = self.stream.lock().unwrap();
        let linea = format!("{}\n", command);
        let mut ultimo = String::new();
        // El servidor Python cierra el cliente después de cada comando. Si el
        // socket guardado ya está cerrado, se abre uno nuevo y se repite una vez.
        for intento in 0..2 {
            if guard.is_none() {
                let mut conexion = None;
                for _ in 0..10 {
                    match UnixStream::connect(&self.path) {
                        Ok(stream) => {
                            conexion = Some(stream);
                            break;
                        }
                        Err(_) => thread::sleep(Duration::from_millis(50)),
                    }
                }
                *guard = Some(
                    conexion.ok_or("el codificador no abrió el socket de control")?,
                );
            }
            match guard.as_mut().unwrap().write_all(linea.as_bytes()) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    ultimo = format!("control del codificador: {}", e);
                    *guard = None;
                    if intento == 0 {
                        continue;
                    }
                }
            }
        }
        Err(ultimo)
    }
}

/// Posición lógica actual del output extendido en niri. F2 la coloca a la
/// derecha del panel interno; si el usuario la mueve, el puntero la sigue.
fn output_position(output: &str) -> Result<(i32, i32), String> {
    let name = output
        .strip_prefix("card")
        .and_then(|rest| rest.split_once('-').map(|(_, tail)| tail))
        .unwrap_or(output);
    let text = Command::new("niri")
        .args(["msg", "outputs"])
        .output()
        .map_err(|e| format!("niri msg outputs: {}", e))?
        .stdout;
    let text = String::from_utf8_lossy(&text);
    let mut found = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("Output ") && line.ends_with(&format!("({})", name)) {
            found = true;
        } else if found {
            if let Some(rest) = line.strip_prefix("Logical position: ") {
                let mut parts = rest.split(',');
                let x = parts.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                let y = parts.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                return Ok((x, y));
            }
        }
    }
    Err(format!("{} no tiene posición lógica", name))
}

fn serve(
    listener: TcpListener,
    queue: Arc<FrameQueue>,
    ack: Arc<Mutex<Option<HelloAck>>>,
    pos: (i32, i32),
    control: Arc<EncoderControl>,
    bitrate_inicial: u32,
) {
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
            let mut negotiated = match negotiate(VERSION, CODEC_H264, &hello) {
                Ok(a) => a,
                Err(_) => {
                    let _ = stream.write_all(&encode(&Message::Goodbye(2)));
                    continue;
                }
            };
            negotiated.pos_x = pos.0 as i16;
            negotiated.pos_y = pos.1 as i16;
            println!(
                "output en ({}, {}), tamaño {}x{}",
                negotiated.pos_x, negotiated.pos_y, negotiated.width, negotiated.height
            );
            let ack_bytes = encode(&Message::HelloAck(negotiated));
            if stream.write_all(&ack_bytes).is_err() {
                continue;
            }
            println!(
                "tablet conectada: {}x{} @ {} fps, codec {}",
                negotiated.width, negotiated.height, negotiated.fps, negotiated.codec
            );
            eventos::log(&format!(
                "tablet conectada {}x{} en ({}, {})",
                negotiated.width, negotiated.height, pos.0, pos.1
            ));
            // R6: toda conexión nueva empieza con un IDR. La tablet también lo
            // pide por el wire; repetirlo aquí cubre clientes que no lo hacen.
            if let Err(e) = control.send("KEYFRAME") {
                eprintln!("pidiendo keyframe inicial: {}", e);
            }
            *ack.lock().unwrap() = Some(negotiated);
            let reader = match stream.try_clone() {
                Ok(r) => r,
                Err(_) => continue,
            };
            *connection.lock().unwrap() = Some(stream);
            read_messages(
                reader,
                Arc::clone(&queue),
                Arc::clone(&ack),
                Arc::clone(&control),
                bitrate_inicial,
            );
            *connection.lock().unwrap() = None;
            ack.lock().unwrap().take();
            eventos::log("tablet desconectada, esperando otra conexión");
        }
    });
}

/// Extensión lógica del escritorio. Se consulta una vez, al primer evento,
/// para que el rango del eje absoluto cubra todos los outputs de niri.
fn desktop_bounds() -> Result<Desktop, String> {
    let out = Command::new("niri")
        .args(["msg", "outputs"])
        .output()
        .map_err(|e| format!("niri msg outputs: {}", e))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut pos = (0i32, 0i32);
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Logical position: ") {
            let mut parts = rest.split(',');
            let x = parts.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            let y = parts.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            pos = (x, y);
        } else if let Some(rest) = line.strip_prefix("Logical size: ") {
            let mut parts = rest.split('x');
            let w = parts.next().and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(0);
            let h = parts.next().and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(0);
            min_x = min_x.min(pos.0);
            min_y = min_y.min(pos.1);
            max_x = max_x.max(pos.0 + w - 1);
            max_y = max_y.max(pos.1 + h - 1);
        }
    }
    if min_x == i32::MAX || min_y == i32::MAX {
        return Err("niri no informó de outputs".into());
    }
    Ok(Desktop {
        min_x,
        min_y,
        max_x,
        max_y,
    })
}

/// Convierte `Input` del wire a un evento global del puntero virtual. Se suma
/// la posición lógica del output para que el movimiento sea continuo al cruzar
/// la frontera entre pantallas, sin depender de la asociación de libinput.
fn inject_input(
    input: Input,
    ack: &Arc<Mutex<Option<HelloAck>>>,
    device: &mut Option<VirtualTouch>,
    desktop: &mut Option<Desktop>,
) -> Result<(), String> {
    if input.source != SOURCE_TOUCH && input.source != SOURCE_PEN {
        return Ok(());
    }
    let negotiated = *ack.lock().unwrap();
    let Some(a) = negotiated else { return Ok(()) };
    if device.is_none() {
        let bounds = match *desktop {
            Some(d) => d,
            None => {
                let d = desktop_bounds()?;
                println!(
                    "F4: escritorio ({}, {}) a ({}, {})",
                    d.min_x, d.min_y, d.max_x, d.max_y
                );
                *desktop = Some(d);
                d
            }
        };
        *device = Some(
            VirtualTouch::open(Path::new("/dev/uinput"), bounds)
                .map_err(|e| format!("abriendo /dev/uinput: {}", e))?,
        );
        println!("F4: puntero absoluto virtual creado");
    }
    let touch = Touch {
        x: a.pos_x as i32 + to_output(input.x, a.width),
        y: a.pos_y as i32 + to_output(input.y, a.height),
        pressure: input.pressure,
        down: input.pressure > 0,
    };
    device
        .as_mut()
        .unwrap()
        .send(touch)
        .map_err(|e| format!("escribiendo evento: {}", e))
}

fn read_messages(
    mut reader: TcpStream,
    queue: Arc<FrameQueue>,
    ack: Arc<Mutex<Option<HelloAck>>>,
    control: Arc<EncoderControl>,
    bitrate_inicial: u32,
) {
    let mut device: Option<VirtualTouch> = None;
    let mut desktop: Option<Desktop> = None;
    let mut inputs = 0u64;
    let mut regulator = BitrateController::new(bitrate_inicial);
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
                    "Feedback pts={} latencia={}ms cola={} descartados={} bitrate={}",
                    f.pts,
                    f.decode_ms,
                    f.queue_depth,
                    f.dropped,
                    regulator.actual()
                );
                if let Action::Set(kbps) =
                    regulator.sample(f.decode_ms, f.queue_depth, f.dropped, Instant::now())
                {
                    let motivo = format!(
                        "latencia={}ms cola={} descartados={}",
                        f.decode_ms, f.queue_depth, f.dropped
                    );
                    if let Err(e) = control.send(&format!("BITRATE {}", kbps)) {
                        eprintln!("ajustando bitrate: {}", e);
                        continue;
                    }
                    println!(
                        "F5: bitrate {} kbps (techo {}, {})",
                        kbps,
                        regulator.techo(),
                        motivo
                    );
                    eventos::log(&format!("bitrate {} kbps ({})", kbps, motivo));
                }
            }
            Ok(Message::KeyframeReq) => {
                println!("F5: keyframe solicitado por la tablet");
                if let Err(e) = control.send("KEYFRAME") {
                    eprintln!("keyframe bajo demanda: {}", e);
                } else {
                    eventos::log("keyframe forzado a petición de la tablet");
                }
            }
            Ok(Message::Ping) => {
                // La respuesta se escribe por el hilo escritor para no
                // competir con los frames.
                queue.push(encode(&Message::Pong));
            }
            Ok(Message::Input(input)) => {
                if let Err(e) = inject_input(input, &ack, &mut device, &mut desktop) {
                    eprintln!("inyectando input: {}", e);
                } else {
                    inputs += 1;
                    if inputs == 1 || inputs % 60 == 0 {
                        println!("F4: input #{} x={} y={} p={}", inputs, input.x, input.y, input.pressure);
                    }
                }
            }
            Ok(Message::Goodbye(reason)) => {
                println!("tablet despidió con razón {}", reason);
                eventos::log(&format!("tablet despidió con razón {}", reason));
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

    let control_path = std::env::temp_dir().join(format!(
        "portico-encode-{}.sock",
        std::process::id()
    ));
    println!(
        "codificador: {} node={} {}x{}@{} bitrate={} kbps",
        opt.encoder_script, node, opt.width, opt.height, opt.fps, opt.bitrate_kbps
    );

    let mut encoder_child = Command::new("python3")
        .args([
            &opt.encoder_script,
            "--node",
            &node.to_string(),
            "--width",
            &opt.width.to_string(),
            "--height",
            &opt.height.to_string(),
            "--fps",
            &opt.fps.to_string(),
            "--bitrate",
            &opt.bitrate_kbps.to_string(),
            "--modifier",
            &modifier,
            "--control",
            &control_path.to_string_lossy(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("codificador: {}", e))?;
    let mut encoded = encoder_child.stdout.take().ok_or("sin stdout del encoder")?;

    let queue = Arc::new(FrameQueue::new());
    let ack: Arc<Mutex<Option<HelloAck>>> = Arc::new(Mutex::new(None));
    let pos = output_position(&opt.output).unwrap_or_else(|e| {
        eprintln!("no se pudo leer la posición del output: {}", e);
        (0, 0)
    });
    let listener = TcpListener::bind(("127.0.0.1", opt.port))
        .map_err(|e| format!("escucha en {}: {}", opt.port, e))?;
    let control = Arc::new(EncoderControl::new(control_path.clone()));
    serve(
        listener,
        Arc::clone(&queue),
        Arc::clone(&ack),
        pos,
        Arc::clone(&control),
        opt.bitrate_kbps,
    );
    println!("esperando tablet en 127.0.0.1:{}", opt.port);
    eventos::log(&format!(
        "portico-video iniciado: {}x{}@{} bitrate={} kbps",
        opt.width, opt.height, opt.fps, opt.bitrate_kbps
    ));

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
