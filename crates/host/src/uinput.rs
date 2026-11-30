//! F4: puntero absoluto virtual vía `/dev/uinput`.
//!
//! Se usa un puntero, no un touchscreen: así libinput no lo asocia a un output
//! concreto y las coordenadas son globales. Eso evita el salto al cruzar la
//! frontera entre el panel interno y el monitor extendido, incluso si niri
//! reordena los outputs.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::mem;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::thread;
use std::time::Duration;

// _IOW('U', nr, int) y _IOW('U', nr, struct)
const UI_SET_EVBIT: u64 = 0x4004_5564; // nr 100
const UI_SET_KEYBIT: u64 = 0x4004_5565; // nr 101
const UI_SET_ABSBIT: u64 = 0x4004_5567; // nr 103
const UI_DEV_SETUP: u64 = 0x405c_5503; // nr 3, struct uinput_setup = 92 bytes
const UI_ABS_SETUP: u64 = 0x401c_5504; // nr 4, struct uinput_abs_setup = 28 bytes
const UI_DEV_CREATE: u64 = 0x5501; // _IO('U', 1)
const UI_DEV_DESTROY: u64 = 0x5502; // _IO('U', 2)

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0;
const BTN_LEFT: u16 = 0x110;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;

const INPUT_EVENT_LEN: usize = 24;
const ABS_INFO_LEN: usize = 24;
const USER_DEV_NAME: &[u8] = b"Portico Pointer\0";

#[repr(C)]
#[derive(Clone, Copy)]
struct input_event {
    tv_sec: i64,
    tv_usec: i64,
    type_: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct input_absinfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct input_id {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct uinput_setup {
    id: input_id,
    name: [u8; 80],
    ff_effects_max: u32,
}

/// Extensión lógica completa del escritorio, leída de `niri msg outputs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Desktop {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
}

/// Posición global en píxeles de un evento del panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Touch {
    pub x: i32,
    pub y: i32,
    pub pressure: u16,
    pub down: bool,
}

/// Traduce coordenadas normalizadas 0..65535 a píxeles dentro del output.
/// El host suma después `pos_x`/`pos_y` para obtener la posición global.
pub fn to_output(norm: u16, size: u16) -> i32 {
    let pixel = (norm as u32 * size as u32 / 65535) as i32;
    pixel.clamp(0, size.saturating_sub(1) as i32)
}

/// Secuencia de `input_event` para un evento: primero el movimiento, con su
/// `SYN_REPORT`, y después el botón, con otro `SYN_REPORT`. niri actualiza el
/// foco con el movimiento; enviar botón y movimiento en el mismo paquete no
/// mueve el foco de forma fiable.
pub fn events(touch: Touch, desktop: Desktop) -> Vec<[u8; INPUT_EVENT_LEN]> {
    let x = touch.x.clamp(desktop.min_x, desktop.max_x);
    let y = touch.y.clamp(desktop.min_y, desktop.max_y);
    let buttons = if touch.down { 1 } else { 0 };
    vec![
        event(EV_ABS, ABS_X, x),
        event(EV_ABS, ABS_Y, y),
        event(EV_SYN, SYN_REPORT, 0),
        event(EV_KEY, BTN_LEFT, buttons),
        event(EV_SYN, SYN_REPORT, 0),
    ]
}

fn event(type_: u16, code: u16, value: i32) -> [u8; INPUT_EVENT_LEN] {
    let ev = input_event {
        tv_sec: 0,
        tv_usec: 0,
        type_,
        code,
        value,
    };
    let mut bytes = [0u8; INPUT_EVENT_LEN];
    unsafe {
        std::ptr::copy_nonoverlapping(
            &ev as *const input_event as *const u8,
            bytes.as_mut_ptr(),
            mem::size_of::<input_event>(),
        );
    }
    bytes
}

fn abs_setup(code: u16, min: i32, max: i32) -> [u8; 4 + ABS_INFO_LEN] {
    let info = input_absinfo {
        value: min,
        minimum: min,
        maximum: max,
        fuzz: 0,
        flat: 0,
        resolution: 1,
    };
    let mut bytes = [0u8; 4 + ABS_INFO_LEN];
    bytes[..2].copy_from_slice(&code.to_le_bytes());
    unsafe {
        std::ptr::copy_nonoverlapping(
            &info as *const input_absinfo as *const u8,
            bytes[4..].as_mut_ptr(),
            mem::size_of::<input_absinfo>(),
        );
    }
    bytes
}

struct DeviceGuard(File);

impl Drop for DeviceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = ioctl(self.0.as_raw_fd(), UI_DEV_DESTROY, 0);
        }
    }
}

/// Puntero absoluto virtual. Se crea en el hilo lector y no se comparte.
pub struct VirtualTouch {
    file: File,
    _guard: DeviceGuard,
    desktop: Desktop,
    last_down: Option<bool>,
}

impl VirtualTouch {
    pub fn open(path: &Path, desktop: Desktop) -> io::Result<Self> {
        let file = OpenOptions::new().write(true).open(path)?;
        let fd = file.as_raw_fd();
        unsafe {
            ioctl(fd, UI_SET_EVBIT, EV_KEY as u64)?;
            ioctl(fd, UI_SET_EVBIT, EV_ABS as u64)?;
            ioctl(fd, UI_SET_EVBIT, EV_SYN as u64)?;
            ioctl(fd, UI_SET_KEYBIT, BTN_LEFT as u64)?;
            ioctl(fd, UI_SET_ABSBIT, ABS_X as u64)?;
            ioctl(fd, UI_SET_ABSBIT, ABS_Y as u64)?;
            ioctl_ptr(
                fd,
                UI_ABS_SETUP,
                abs_setup(ABS_X, desktop.min_x, desktop.max_x).as_ptr(),
            )?;
            ioctl_ptr(
                fd,
                UI_ABS_SETUP,
                abs_setup(ABS_Y, desktop.min_y, desktop.max_y).as_ptr(),
            )?;

            let mut setup = [0u8; mem::size_of::<uinput_setup>()];
            let id = input_id {
                bustype: 0x03, // BUS_USB
                vendor: 0x5041, // "PA"
                product: 0x5444, // "PD"
                version: 1,
            };
            std::ptr::copy_nonoverlapping(
                &id as *const input_id as *const u8,
                setup.as_mut_ptr(),
                mem::size_of::<input_id>(),
            );
            setup[8..8 + USER_DEV_NAME.len()].copy_from_slice(USER_DEV_NAME);
            ioctl_ptr(fd, UI_DEV_SETUP, setup.as_ptr())?;
            ioctl(fd, UI_DEV_CREATE, 0)?;
        }
        // libinput descubre el nodo de forma asíncrona. Sin esta pausa, el
        // primer toque tras crear el dispositivo (justo después de una
        // reconexión) puede llegar antes de que niri conozca el puntero.
        thread::sleep(Duration::from_millis(100));
        let guard = DeviceGuard(file.try_clone()?);
        Ok(Self {
            file,
            _guard: guard,
            desktop,
            last_down: None,
        })
    }

    pub fn send(&mut self, touch: Touch) -> io::Result<()> {
        let evs = events(touch, self.desktop);
        // Movimiento en su propio paquete: así el foco sigue al puntero.
        for ev in &evs[..3] {
            self.file.write_all(ev)?;
        }
        // El botón sólo cambia al bajar o soltar, no en cada movimiento.
        if self.last_down != Some(touch.down) {
            // niri actualiza el foco con el movimiento; darle un instante
            // evita que el botón se procese antes y lo deje en el output viejo.
            thread::sleep(Duration::from_millis(10));
            for ev in &evs[3..] {
                self.file.write_all(ev)?;
            }
            self.last_down = Some(touch.down);
        }
        Ok(())
    }
}

unsafe fn ioctl(fd: i32, request: u64, arg: u64) -> io::Result<i32> {
    extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }
    let rc = ioctl(fd, request, arg);
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc)
    }
}

unsafe fn ioctl_ptr(fd: i32, request: u64, ptr: *const u8) -> io::Result<i32> {
    extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }
    let rc = ioctl(fd, request, ptr);
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop() -> Desktop {
        Desktop {
            min_x: 0,
            min_y: 0,
            max_x: 2165,
            max_y: 1279,
        }
    }

    #[test]
    fn mapeo_normalizado_a_pixeles() {
        assert_eq!(to_output(0, 800), 0);
        assert_eq!(to_output(65535, 800), 799);
        assert_eq!(to_output(32768, 800), 400);
        assert_eq!(to_output(65535, 1280), 1279);
    }

    #[test]
    fn evento_global_y_sincronizacion() {
        let evs = events(
            Touch {
                x: 1366 + 120,
                y: 90,
                pressure: 0,
                down: true,
            },
            desktop(),
        );
        assert_eq!(evs.len(), 5);
        assert_eq!(&evs[0][16..18], &EV_ABS.to_le_bytes());
        assert_eq!(i32::from_le_bytes(evs[0][20..24].try_into().unwrap()), 1486);
        assert_eq!(i32::from_le_bytes(evs[1][20..24].try_into().unwrap()), 90);
        assert_eq!(&evs[2][16..18], &EV_SYN.to_le_bytes());
        assert_eq!(i32::from_le_bytes(evs[3][20..24].try_into().unwrap()), 1);
        assert_eq!(&evs[4][16..18], &EV_SYN.to_le_bytes());
    }

    #[test]
    fn coordenadas_fuera_del_escritorio_se_limitan() {
        let evs = events(
            Touch {
                x: 9999,
                y: -50,
                pressure: 0,
                down: false,
            },
            desktop(),
        );
        assert_eq!(i32::from_le_bytes(evs[0][20..24].try_into().unwrap()), 2165);
        assert_eq!(i32::from_le_bytes(evs[1][20..24].try_into().unwrap()), 0);
        assert_eq!(i32::from_le_bytes(evs[3][20..24].try_into().unwrap()), 0);
    }
}
