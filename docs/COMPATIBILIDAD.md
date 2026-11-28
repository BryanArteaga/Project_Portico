# Compatibilidad

## Línea base medida

Datos tomados de la tablet conectada por `adb`. Es el mínimo que debe soportar el 1.0.

| Dato | Valor |
|---|---|
| Dispositivo | HUAWEI AGS-L03 (MediaPad T3 10) |
| Serial | `D8TNU20520400209` |
| Android | 7.0, SDK 24, parche 2019-06-01 |
| SoC | Snapdragon 425 (`msm8937`), ~1,8 GB |
| Panel | 800×1280 @ 60 Hz, 181 dpi |
| ABIs | `arm64-v8a`, `armeabi-v7a`, `armeabi` |
| Decoders | `OMX.qcom.video.decoder.avc`, `.hevc`, H264/HEVC hasta 3840×2160@30 según tabla vendor |
| Enlace | USB 2.0, 480 Mbit/s |

UScreen pide Android 8.1+ y moreland Android 10+, por eso no son la base.

## Requisitos mínimos

- Android 7.0 / SDK 24 o superior.
- ABI `arm64-v8a`. Se compila también `armeabi-v7a` porque sale casi gratis.
- Decoder H.264 por `MediaCodec`, vía `AMediaCodec`.
- Depuración USB activada y cable de datos.
- Host con un conector DRM libre y usuario en los grupos `video` e `input`.
- `adb` en el host y GStreamer con `vah264enc` o fallback de CPU.

## Perfiles

| Perfil | Condición | Modo | Codec | Entrada |
|---|---|---|---|---|
| L0 | Línea base | 800×1280@60 | H.264, 6–8 Mbit/s | Touch |
| L1 | Android 8–10, panel 1080–1440p | hasta 1440p@90 | HEVC opcional | Touch + presión |
| L2 | Android 11+, 90/120 Hz | 2K/4K | H.264 o HEVC | Touch + lápiz completo |

El perfil lo elige el host a partir de `Hello`. Un dispositivo nuevo nunca necesita un código especial: entra por L0 y sube si sus capacidades lo permiten.

## Matriz de pruebas

| Dispositivo | Android | Resolución | Enlace | Perfil esperado | Estado |
|---|---|---|---|---|---|
| AGS-L03 | 7.0 | 800×1280@60 | USB 2.0 | L0 | ⬜ Por probar |
| Emulador | Variable | 1080×1920 | `adb` | L0 con decoder software | ⬜ Opcional |
| Tablet intermedia | 8–10 | 1080–1440p | USB 2.0/3.0 | L1 | ⬜ Fuera de 1.0 |
| Tablet reciente | 11+ | 2K/4K@120 | USB 3.0 | L2 | ⬜ Fuera de 1.0 |

## Cómo agregar un dispositivo

1. Conectar por USB y correr `scripts/probe-device.sh`.
2. Guardar la salida en `tests/devices/<modelo>.txt`.
3. Comparar `codecs`, `input_caps`, `max_decode_*` y refresco con lo esperado.
4. Ejecutar la matriz de [PRUEBAS.md](PRUEBAS.md) para el perfil que corresponda.
5. Si el dispositivo cae en un perfil inferior al esperado, revisar la negociación antes de tocar el decoder.

## Límites conocidos

- Sin audio en 1.0.
- Sin lápiz, presión ni inclinación en 1.0.
- Sin WiFi en 1.0.
- El refresco queda en 60 Hz en L0 aunque el panel permita más.
- Un cable que solo carga no sirve: `adb devices` debe listar el dispositivo.
- La latencia depende del panel y de `MediaCodec`, no del lenguaje usado.
