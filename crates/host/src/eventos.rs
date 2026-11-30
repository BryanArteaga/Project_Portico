//! F5: registro de eventos compartido por `portico-host` y `portico-video`.
//!
//! Un archivo único y simple: cada línea lleva fecha y hora local. No es un
//! servicio ni un daemon, solo append atómico por línea. `--diagnostico` lo
//! lee para mostrar qué pasó en la última sesión.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Ruta del registro. Se usa `TMPDIR` si está definido; si no, `/tmp`.
pub fn path() -> PathBuf {
    std::env::temp_dir().join("portico-eventos.log")
}

fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Sin dependencias de timezone: epoch UTC en segundos es suficiente para
    // ordenar eventos y comparar con los logs del sistema.
    format!("{}", secs)
}

/// Escribe un evento. Los errores se ignoran: el registro no puede romper la
/// sesión aunque `/tmp` esté lleno o sin permisos.
pub fn log(evento: &str) {
    let line = format!("{} {}\n", stamp(), evento.replace('\n', " "));
    if let Some(parent) = path().parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path())
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Devuelve las últimas `n` líneas, ya sin el salto final.
#[allow(dead_code)]
pub fn tail(n: usize) -> String {
    let Ok(text) = fs::read_to_string(path()) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(n);
    lines[from..]
        .iter()
        .map(|line| format!("  {}\n", line))
        .collect()
}
