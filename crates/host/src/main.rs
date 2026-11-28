//! F2: crear un output real en niri sobre un conector DRM libre.
//! Sin dependencias externas; solo std y comandos del sistema.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn on_signal(_sig: i32) {
    RUNNING.store(false, Ordering::SeqCst);
}

extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
}

fn install_signal_handlers() {
    unsafe {
        signal(2, on_signal as *const () as usize);
        signal(15, on_signal as *const () as usize);
    }
}

#[derive(Clone)]
struct Connector {
    /// Nombre que niri usa para el output, por ejemplo HDMI-A-1.
    suffix: String,
    status: PathBuf,
}

impl Connector {
    fn new(output: &str) -> Self {
        let suffix = output
            .strip_prefix("card")
            .and_then(|rest| rest.split_once('-').map(|(_, tail)| tail))
            .unwrap_or(output)
            .to_string();
        let status = PathBuf::from(format!("/sys/class/drm/{}/status", output));
        Self { suffix, status }
    }

    fn read(&self) -> String {
        fs::read_to_string(&self.status)
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "<no legible>".to_string())
    }

    /// Un solo write: sysfs rechaza un segundo write con solo "\n" (EINVAL).
    fn write(&self, value: &str) -> Result<(), String> {
        fs::write(&self.status, format!("{}\n", value))
            .map_err(|e| format!("{}: {}", self.status.display(), e))
    }
}

struct ConnectorGuard {
    connector: Connector,
}

impl Drop for ConnectorGuard {
    fn drop(&mut self) {
        match self.connector.write("detect") {
            Ok(()) => println!("conector restaurado a detect"),
            Err(e) => eprintln!("no se pudo restaurar el conector: {}", e),
        }
    }
}

fn niri(args: &[&str]) -> Result<String, String> {
    let out = Command::new("niri")
        .arg("msg")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn find_niri_output(suffix: &str) -> Option<String> {
    let text = niri(&["outputs"]).ok()?;
    for line in text.lines() {
        if let (Some(open), Some(close)) = (line.rfind('('), line.rfind(')')) {
            if close > open {
                let name = &line[open + 1..close];
                if name == suffix {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

fn wait_for_output(suffix: &str, seconds: u64) -> Result<String, String> {
    let start = Instant::now();
    while start.elapsed().as_secs() < seconds {
        if let Some(name) = find_niri_output(suffix) {
            return Ok(name);
        }
        thread::sleep(Duration::from_millis(250));
    }
    Err(format!("niri no expuso {} en {} s", suffix, seconds))
}

fn internal_width() -> i32 {
    if let Ok(text) = niri(&["outputs"]) {
        for line in text.lines() {
            if let Some(rest) = line.trim().strip_prefix("Logical size: ") {
                if let Some(width) = rest.split('x').next() {
                    if let Ok(value) = width.trim().parse() {
                        return value;
                    }
                }
            }
        }
    }
    1366
}

/// `mode` solo elige entre modos ya anunciados; con un conector forzado no
/// hay EDID y niri termina volviendo a 640x480. `custom-mode` es el que fija
/// el tamaño real del monitor extendido.
fn set_mode(name: &str, width: u16, height: u16, fps: u8) {
    let mode = format!("{}x{}@{}", width, height, fps);
    match niri(&["output", name, "custom-mode", &mode]) {
        Ok(_) => println!("modo aplicado: {}", mode),
        Err(e) => {
            eprintln!("custom-mode falló ({}), probando mode", e);
            if let Err(e2) = niri(&["output", name, "mode", &mode]) {
                eprintln!("mode también falló: {}", e2);
            }
        }
    }
}

fn position(name: &str, x: i32, y: i32) -> Result<(), String> {
    niri(&[
        "output",
        name,
        "position",
        "set",
        &x.to_string(),
        &y.to_string(),
    ])
    .map(|_| ())
}

fn spawn_pattern(name: &str, width: u16, height: u16, fps: u8) -> Result<Child, String> {
    let caps = format!("video/x-raw,width={},height={},framerate={}/1", width, height, fps);
    let output = format!("fullscreen-output={}", name);
    Command::new("gst-launch-1.0")
        .args([
            "-q",
            "videotestsrc",
            "!",
            &caps,
            "!",
            "waylandsink",
            "fullscreen=true",
            &output,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())
}

fn diagnostico(output: &str) {
    let connector = Connector::new(output);
    println!("output DRM solicitado: {}", output);
    println!("sufixo en niri: {}", connector.suffix);
    println!("estado del conector: {}", connector.read());
    match fs::metadata("/dev/uinput") {
        Ok(meta) => println!("uinput: {:?}", meta.permissions()),
        Err(e) => println!("uinput no disponible: {}", e),
    }
    match niri(&["outputs"]) {
        Ok(text) => println!("niri outputs:\n{}", text),
        Err(e) => println!("niri no responde: {}", e),
    }
}

fn main() -> Result<(), String> {
    install_signal_handlers();

    let args: Vec<String> = env::args().skip(1).collect();
    let mut output = "card0-HDMI-A-1".to_string();
    let mut width: u16 = 800;
    let mut height: u16 = 1280;
    let mut fps: u8 = 60;
    let mut x: Option<i32> = None;
    let mut y: i32 = 0;
    let mut pattern = true;
    let mut diag = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--output" => {
                i += 1;
                if let Some(value) = args.get(i) {
                    output = value.clone();
                }
            }
            "--width" => {
                i += 1;
                if let Some(value) = args.get(i).and_then(|s| s.parse().ok()) {
                    width = value;
                }
            }
            "--height" => {
                i += 1;
                if let Some(value) = args.get(i).and_then(|s| s.parse().ok()) {
                    height = value;
                }
            }
            "--fps" => {
                i += 1;
                if let Some(value) = args.get(i).and_then(|s| s.parse().ok()) {
                    fps = value;
                }
            }
            "--x" => {
                i += 1;
                if let Some(value) = args.get(i).and_then(|s| s.parse().ok()) {
                    x = Some(value);
                }
            }
            "--y" => {
                i += 1;
                if let Some(value) = args.get(i).and_then(|s| s.parse().ok()) {
                    y = value;
                }
            }
            "--no-pattern" => pattern = false,
            "--diagnostico" => diag = true,
            _ => {}
        }
        i += 1;
    }

    if diag {
        diagnostico(&output);
        return Ok(());
    }

    let connector = Connector::new(&output);
    println!("estado inicial: {}", connector.read());
    let guard = ConnectorGuard {
        connector: connector.clone(),
    };

    connector.write("on")?;
    println!("conector forzado a on");

    let name = wait_for_output(&connector.suffix, 10)?;
    println!("niri expuso el output: {}", name);

    set_mode(&name, width, height, fps);
    let pos_x = x.unwrap_or_else(internal_width);
    position(&name, pos_x, y)?;
    println!("output posicionado en ({}, {})", pos_x, y);

    let mut pattern_child: Option<Child> = None;
    if pattern {
        match spawn_pattern(&name, width, height, fps) {
            Ok(child) => {
                println!("patrón de prueba lanzado en {}", name);
                pattern_child = Some(child);
            }
            Err(e) => eprintln!("no se pudo lanzar el patrón: {}", e),
        }
    }

    println!("F2 listo. Ctrl-C para restaurar el conector.");
    while RUNNING.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(200));
    }

    if let Some(mut child) = pattern_child {
        let _ = child.kill();
    }
    drop(guard);
    Ok(())
}
