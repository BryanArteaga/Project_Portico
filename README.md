# Pórtico

Extender, no duplicar, la pantalla de un host Linux con niri usando una tablet Android por USB. El video va de la PC a la tablet y el toque vuelve a la PC como un monitor táctil más.

**Estado:** prototipo funcional. Las fases F0–F5 están cerradas y verificadas sobre una HUAWEI AGS-L03 (Android 7, 800×1280, USB 2.0); queda pendiente el cierre de la versión 1.0 (F6).

![Pórtico funcionando en la tablet](evidence/F5-tablet.png)

## Componentes

| Ruta | Qué es |
|---|---|
| [`crates/wire`](crates/wire) | Protocolo compartido entre host y tablet (`portico-wire`) |
| [`crates/host`](crates/host) | `portico-host` (conector virtual, modo y táctil vía uinput) y `portico-video` (captura, H.264 y envío por `adb reverse`) |
| [`crates/tablet`](crates/tablet) | App Android nativa que reproduce el video y envía los eventos táctiles |
| [`scripts`](scripts) | Codificación, prueba de dispositivo, reglas udev y arranque |
| [`tests`](tests) y [`evidence`](evidence) | Pruebas del protocolo y evidencia ejecutable de cada fase |

## Documentación

| Documento | Para qué sirve |
|---|---|
| [CONTEXTO.md](docs/CONTEXTO.md) | Por qué existe, qué vamos a hacer, qué no y cómo se ve el producto terminado |
| [DECISIONES.md](docs/DECISIONES.md) | Decisiones técnicas cerradas y el motivo de cada una |
| [FASES.md](docs/FASES.md) | Fases, progreso, cómo empezamos y cómo terminamos |
| [ARQUITECTURA.md](docs/ARQUITECTURA.md) | Componentes, flujos y fronteras entre crates |
| [PROTOCOLO.md](docs/PROTOCOLO.md) | Formato del wire, mensajes y reglas de negociación |
| [COMPATIBILIDAD.md](docs/COMPATIBILIDAD.md) | Dispositivos, perfiles y matriz de pruebas |
| [OPERACION.md](docs/OPERACION.md) | Prechequeo, reglas udev, build, ejecución y rollback |
| [PRUEBAS.md](docs/PRUEBAS.md) | Estrategia de pruebas y criterios de aceptación |
| [RIESGOS.md](docs/RIESGOS.md) | Riesgos, mitigaciones y disparadores |

## Inicio rápido

Requisitos: Linux con niri y PipeWire, GStreamer con VA-API, `adb`, Rust y Android SDK/NDK. Los detalles de instalación y reglas udev están en [OPERACION.md](docs/OPERACION.md).

```sh
# Compilar host y protocolo
cargo build --release

# Compilar e instalar la app de la tablet
cargo apk run --manifest-path crates/tablet/Cargo.toml

# Crear el output virtual y iniciar el video (con la tablet conectada)
./target/release/portico-host --width 800 --height 1280 --fps 60
adb reverse tcp:8787 tcp:8787
./target/release/portico-video --output HDMI-A-1 --width 800 --height 1280 --fps 60 --bitrate 7000
adb shell am start -n com.portico.tablet/android.app.NativeActivity
```

## Línea base

La tablet de referencia es una HUAWEI AGS-L03 con Android 7.0, pantalla 800×1280 a 60 Hz y USB 2.0. Si Pórtico funciona ahí, con versiones superiores debería funcionar mejor.
