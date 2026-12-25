# Pórtico — registro de decisiones

Fecha: 2026-11-27. Estado: fases F0–F5 implementadas y verificadas; ver [FASES.md](FASES.md).

## 1. Nombre y ubicación

- Nombre del proyecto: **Pórtico**.
- Slug sugerido para GitHub: `portico` (o `portico-second-screen` si se quiere más descriptivo). Hay repos ajenos llamados `portico`, pero eso no impide usarlo en una cuenta propia.
- Ruta local: el directorio donde se clone el repositorio.
- Nombres derivados: `portico-wire` para el protocolo compartido, `portico-host` para el binario de la PC, `portico-android` para el de la tablet.

## 2. Objetivo

Extender, no duplicar, la pantalla de un host Void Linux con niri + Noctalia usando una tablet Android por USB. El video va de la PC a la tablet y el toque vuelve de la tablet a la PC como si fuera un monitor con touch.

## 3. Línea base medida

Datos sacados de la tablet conectada por `adb`. Es el objetivo mínimo de compatibilidad: si funciona acá, con versiones superiores debería funcionar mejor.

| Dato | Valor |
|---|---|
| Dispositivo | HUAWEI AGS-L03 (MediaPad T3 10), serial `<serial>` |
| Android | 7.0, SDK 24, parche 2019-06-01 |
| SoC | Snapdragon 425, `msm8937`, ~1,8 GB de RAM |
| Panel | 800×1280 @ 60 Hz, 181 dpi |
| ABIs | `arm64-v8a`, `armeabi-v7a`, `armeabi` |
| Codecs | `OMX.qcom.video.decoder.avc` y `.hevc`, H.264 hasta 3840×2160@30 según tabla vendor |
| Enlace | USB 2.0 a 480 Mbit/s (`usb:1-1.4`) |
| Host | `card0-HDMI-A-1` libre (`disconnected`), usuario en `video` e `input`, PipeWire y GStreamer con `vah264enc`, `adb` instalado |

UScreen pide Android 8.1+ y moreland pide Android 10+, así que quedan fuera de la línea base.

## 4. Decisiones cerradas

| Tema | Decisión | Motivo |
|---|---|---|
| Stack del host | Rust | PipeWire, Wayland, GStreamer y async encajan bien; binario liviano y sin GC |
| Stack Android | Rust puro, sin Kotlin y sin Android Studio | `android-activity` genera el glue Java automáticamente; `ndk` expone `AMediaCodec` y `ANativeWindow`; `cargo-apk` empaqueta y instala por `adb` |
| Herramientas Android | SDK command-line tools + NDK + build-tools por `sdkmanager`, más un JDK para `d8` | No hace falta el IDE ni Gradle |
| Origen del código | Proyecto nuevo, clean-room, con Encaje solo como referencia de técnica | Encaje no tiene licencia (`license: null`, endpoint `/license` da 404); no se puede fork-ear legalmente. Además arrastra gtk4, winit/x11, webrtc y otras dependencias pesadas |
| Alcance 1.0 | Solo USB y video→táctil | Mantener el primer hito chico y verificable |
| Entrada | `MotionEvent` en la tablet → coordenadas 0..65535 → `/dev/uinput` en el host como **puntero absoluto** | No requiere root ni UHID en la tablet. Un touchscreen virtual queda asociado a un output concreto y salta en la frontera al reordenarse los monitores; un puntero con coordenadas globales no depende de ese orden |
| Perfil L0 | 800×1280 @ 60 Hz, H.264, ~6–8 Mbit/s | Coincide con el panel medido y pasa holgado por el pixel clock HDMI (~68 MHz) |
| Compatibilidad superior | Negociación de capacidades | Los bits desconocidos se ignoran; lo demás se negocia hacia arriba |
| Transporte | Un TCP sobre `adb reverse`, `TCP_NODELAY`, backpressure por descarte de frames | Sin WiFi y sin WebRTC en v1 |
| Control del encoder (F5) | `scripts/encode.py` con GStreamer desde Python y un socket UNIX de control, en vez de `gst-launch-1.0` | Permite cambiar `bitrate` y enviar `GstForceKeyUnit` sin reiniciar el pipeline; Python y `gi` ya están presentes para el cliente de ScreenCast |
| Reconexión (F5) | `portico-host` vigila `adb devices` y `adb reverse --list` y reaplica el redirect | El cable puede caerse sin que niri se entere; la tablet ya reintentaba la conexión cada 500 ms |

Versiones confirmadas de los crates Android: `android-activity` 0.6.1, `ndk` 0.9.0, `cargo-apk` 0.10.0.

## 5. Arquitectura

```text
Host (Void / niri)                        Tablet (Android 7+)
┌──────────────────────────┐              ┌──────────────────────────┐
│ niri: conector DRM       │              │ android-activity         │
│ posición del output      │              │ MotionEvent → wire       │
│ capture: PipeWire        │              │ ndk::media::codec        │
│ encode: GStreamer VA-API │  H.264 por   │ AMediaCodec → Surface    │
│ portico-wire (Rust)      │◄─adb reverse─► portico-wire (Rust)      │
│ transport: adb reverse   │  TCP         │ negociación de caps      │
│ input: /dev/uinput       │              │ sin root, sin UHID       │
└──────────────────────────┘              └──────────────────────────┘
```

## 6. Estructura prevista

```text
Project_Portico/
├── Cargo.toml              # workspace
├── crates/
│   ├── wire/               # protocolo y capacidades, compartido
│   ├── host/
│   │   ├── niri/           # conector DRM y `niri msg output`
│   │   ├── capture/        # PipeWire / Mutter ScreenCast
│   │   ├── encode/         # GStreamer VA-API, fallback CPU
│   │   ├── transport/      # adb reverse y reconexión
│   │   └── input/          # uinput y mapeo de coordenadas
│   ├── android-core/       # mismo wire compilado para Android
│   └── cli/                # binario y diagnóstico
├── android/app/            # cargo-apk, android_main en Rust
├── scripts/                # probe-device.sh, reglas udev, build
├── docs/                   # este archivo, PROTOCOL.md, COMPATIBILITY.md
└── tests/                  # unitarios, integración, on-device
```

## 7. Protocolo

Little-endian, cabecera fija, sin serialización en el camino caliente. El detalle de mensajes, campos y reglas de negociación está en `PROTOCOLO.md`.

## 8. Perfiles derivados

| Perfil | Dispositivo | Características |
|---|---|---|
| L0 | Tablet base, Android 7 | H.264 HW, 800×1280@60, táctil, solo USB |
| L1 | Android 8–10, 1080–1440p | HEVC opcional, 90 Hz, presión de lápiz |
| L2 | Android 11+, 90/120 Hz | 2K/4K, tilt y goma, WiFi opcional |

L1 y L2 quedan para después del 1.0.

## 9. Hitos

- **M0** — `probe-device.sh` y crate `wire` con tests de negociación.
- **M1** — niri crea el output en `card0-HDMI-A-1`, lo posiciona y muestra un patrón de prueba, sin tablet.
- **M2** — video unidireccional a la tablet base por USB, H.264, con latencia medida.
- **M3** — táctil de vuelta por uinput: arrastrar una ventana funciona.
- **M4** — bitrate adaptativo, reconexión y diagnóstico CLI.
- **M5** — validación de perfiles L1/L2 con otro dispositivo o emulador.

## 10. Restricciones y riesgos

- Backend de niri experimental; el soporte de Encaje sirve como referencia, no como garantía.
- v1 sin audio y limitada a 60 Hz.
- Hoy `/dev/uinput` es solo de root: hace falta una regla udev que lo ponga en el grupo `input` y el reinicio de `udevadm`.
- El techo de latencia lo ponen `MediaCodec` y el scanout del panel, no el lenguaje elegido.
- Si se activa un perfil superior, hay que revisar el límite de pixel clock del conector HDMI antes de subir resolución.

## 11. Siguiente paso

Escribir el esqueleto del workspace y el crate `wire`. Todavía no se descargó nada, no se crearon reglas udev ni se instaló la APK.

## 12. Ajustes surgidos al implementar F3

- El cliente de ScreenCast debe llamar a `RecordMonitor` antes de `Start()` y mantenerse vivo mientras dure la corriente; si el proceso muere, niri cierra el PipeWireStream. Por eso `scripts/screencast.py` queda corriendo como hijo del host.
- `pipewiresrc` acepta `path=<node_id>` aunque la documentación recomiende `target-object=<object.serial>`. En esta sesión el nodo se obtiene del stdout del cliente D-Bus, sin depender de `jq` ni de `pw-dump` para el id.
- El nodo HDMI de niri 26.04 expone el buffer como `video/x-raw(memory:DMABuf),format=BGRx`. Ese caps directo lo rechazan `videoconvert`, `glupload` y `vapostproc`. La ruta que funciona es anunciarlo como `video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=XR24:0x0200000000000901`: `vapostproc` importa ese modifier vía VA-API, lo convierte a `VAMemory/NV12` y `vah264enc` codifica sin copias al sistema. El modifier se elige leyendo `pw-dump`.
- `vah264enc aud=true` y `h264parse config-interval=-1` insertan AUD y SPS/PPS en cada IDR, lo que permite partir el stream en access units por el delimitador `00 00 01 09`. El flag `FLAG_KEYFRAME` se detecta buscando un NAL de tipo 5 dentro de la unidad.
- En el cliente Android se alimentan las access units completas con SPS/PPS in-band y se marcan las salidas con `release_output_buffer(..., true)` para que `OMX.qcom.video.decoder.avc` renderice directo en la `ANativeWindow`. No hicieron falta `csd-0`/`csd-1`.
- El `Feedback` se calcula desde que llega el access unit hasta que el decoder devuelve el buffer, no desde el instante de captura: mide decode + cola, no el retardo completo de extremo a extremo.
- Con NDK r25c hace falta una platform Android ≤ 33 instalada aunque `targetSdk` sea 34 (ver `OPERACION.md`).
