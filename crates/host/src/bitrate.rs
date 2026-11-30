//! F5: controlador de bitrate con histéresis, alimentado por `Feedback`.
//!
//! Es puro (sin E/S) para poder probarlo sin hardware: decide cuándo subir o
//! bajar el bitrate del encoder a partir de latencia de decode, profundidad de
//! cola y frames descartados en la tablet.

use std::time::{Duration, Instant};

pub const MIN_KBPS: u32 = 2_500;
pub const MAX_KBPS: u32 = 7_000;

/// Cuántas muestras seguidas hacen falta para mover el bitrate.
const MUESTRAS_ALTAS: u32 = 5;
const MUESTRAS_BAJAS: u32 = 45;
const ENFRIAMIENTO: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Set(u32),
}

#[derive(Debug)]
pub struct BitrateController {
    actual: u32,
    techo: u32,
    altas: u32,
    bajas: u32,
    ultimo_cambio: Option<Instant>,
}

impl BitrateController {
    pub fn new(inicial: u32) -> Self {
        let inicial = inicial.clamp(MIN_KBPS, MAX_KBPS);
        Self {
            actual: inicial,
            techo: inicial,
            altas: 0,
            bajas: 0,
            ultimo_cambio: None,
        }
    }

    pub fn actual(&self) -> u32 {
        self.actual
    }

    pub fn techo(&self) -> u32 {
        self.techo
    }

    /// Procesa una muestra de `Feedback`. `ahora` se pasa como parámetro para
    /// que el enfriamiento se pueda probar sin dormir en los tests.
    pub fn sample(
        &mut self,
        decode_ms: u16,
        queue_depth: u8,
        dropped: u8,
        ahora: Instant,
    ) -> Action {
        if let Some(last) = self.ultimo_cambio {
            if ahora.duration_since(last) < ENFRIAMIENTO {
                return Action::None;
            }
        }

        // En L0 sobre USB 2.0, 38 ms es la latencia mediana normal de ida y
        // vuelta (F3). El umbral alto tiene que estar por encima de eso para no
        // quedarse siempre en el piso: solo bajamos si hay señal real de congestión.
        let saturada = decode_ms > 60 || queue_depth >= 2 || dropped > 0;
        let holgada = decode_ms <= 35 && queue_depth == 0 && dropped == 0;

        if saturada {
            self.altas += 1;
            self.bajas = 0;
        } else if holgada {
            self.bajas += 1;
            self.altas = 0;
        } else {
            self.altas = 0;
            self.bajas = 0;
        }

        if self.altas >= MUESTRAS_ALTAS && self.actual > MIN_KBPS {
            let nuevo = (self.actual * 8 / 10).max(MIN_KBPS);
            if nuevo != self.actual {
                self.actual = nuevo;
                self.ultimo_cambio = Some(ahora);
                self.altas = 0;
                return Action::Set(nuevo);
            }
        }

        if self.bajas >= MUESTRAS_BAJAS && self.actual < self.techo {
            let nuevo = (self.actual + self.actual / 8).min(self.techo);
            if nuevo != self.actual {
                self.actual = nuevo;
                self.ultimo_cambio = Some(ahora);
                self.bajas = 0;
                return Action::Set(nuevo);
            }
        }

        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baja_cuando_la_cola_crece() {
        let t = Instant::now();
        let mut c = BitrateController::new(7000);
        let mut cambio = Action::None;
        for _ in 0..MUESTRAS_ALTAS {
            cambio = c.sample(30, 2, 0, t);
        }
        assert_eq!(cambio, Action::Set(5600));
        assert_eq!(c.actual(), 5600);
    }

    #[test]
    fn baja_por_frames_descartados() {
        let t = Instant::now();
        let mut c = BitrateController::new(7000);
        let mut cambio = Action::None;
        for _ in 0..MUESTRAS_ALTAS {
            cambio = c.sample(8, 0, 1, t);
        }
        assert_eq!(cambio, Action::Set(5600));
    }

    #[test]
    fn no_baja_por_una_muestra_aislada() {
        let t = Instant::now();
        let mut c = BitrateController::new(7000);
        assert_eq!(c.sample(40, 3, 2, t), Action::None);
        for _ in 0..MUESTRAS_ALTAS - 1 {
            c.sample(8, 0, 0, t);
        }
        assert_eq!(c.actual(), 7000);
    }

    #[test]
    fn sube_despues_de_muchas_muestras_sanas() {
        let t = Instant::now();
        let mut c = BitrateController::new(7000);
        // Primero se baja por sobrecarga y se espera el enfriamiento.
        for _ in 0..MUESTRAS_ALTAS {
            c.sample(30, 2, 0, t);
        }
        assert_eq!(c.actual(), 5600);
        let despues = t + ENFRIAMIENTO;
        let mut cambio = Action::None;
        for _ in 0..MUESTRAS_BAJAS {
            cambio = c.sample(8, 0, 0, despues);
        }
        assert_eq!(cambio, Action::Set(6300));
        assert_eq!(c.actual(), 6300);
    }

    #[test]
    fn nunca_sube_del_techo() {
        let t = Instant::now();
        let mut c = BitrateController::new(7000);
        for _ in 0..MUESTRAS_BAJAS * 3 {
            c.sample(5, 0, 0, t);
        }
        assert_eq!(c.actual(), 7000);
    }

    #[test]
    fn nunca_baja_del_piso_y_respeta_enfriamiento() {
        let t = Instant::now();
        let mut c = BitrateController::new(2600);
        let mut cambio = Action::None;
        for _ in 0..MUESTRAS_ALTAS {
            cambio = c.sample(50, 3, 1, t);
        }
        assert_eq!(cambio, Action::Set(MIN_KBPS));

        // Justo después del cambio, aunque haya sobrecarga, no se mueve.
        assert_eq!(c.sample(50, 3, 1, t), Action::None);
        // Después del enfriamiento, ya no puede bajar.
        let despues = t + ENFRIAMIENTO;
        assert_eq!(c.sample(50, 3, 1, despues), Action::None);
    }
}
