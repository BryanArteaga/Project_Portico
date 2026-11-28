# Arquitectura

## Vista general

```text
Host (Void / niri)                        Tablet (Android 7+)
┌──────────────────────────┐              ┌──────────────────────────┐
│ portico-host             │              │ portico-android          │
│  ├─ niri: DRM + posición │              │  ├─ android-activity      │
│  ├─ capture: PipeWire    │              │  │  └─ MotionEvent        │
│  ├─ encode: VA-API       │  H.264 por   │  ├─ ndk::media::codec     │
│  ├─ transport: adb       │◄─adb reverse─►│  │  └─ ANativeWindow      │
│  └─ input: uinput        │  TCP :8787   │  └─ portico-wire          │
│ portico-wire (Rust)      │              │                          │
└──────────────────────────┘              └──────────────────────────┘
```

El host crea un output real en niri. La tablet es un visor nativo, no un navegador ni una app de escritorio remoto.

## Componentes

| Módulo | Responsabilidad | No hace |
|---|---|---|
| `portico-wire` | Framing, mensajes, capacidades, versionado, tests | Abrir sockets ni leer hardware |
| `host/niri` | Forzar el conector DRM, crear el modo, posicionar el output, restaurar al salir | Capturar ni codificar |
| `host/capture` | Tomar frames de PipeWire y quedarse con el más reciente | Decidir la resolución del panel |
| `host/encode` | H.264 VA-API con fallback de CPU | Negociar con la tablet |
| `host/transport` | `adb reverse`, TCP con `TCP_NODELAY`, reconexión | Interpretar frames |
| `host/input` | Convertir coordenadas normalizadas a eventos `uinput` | Leer eventos de Android directamente |
| `cli` | `--diagnostico`, `--stats`, arranque y parada | Lógica de stream |
| `android-core` | Compila el mismo `wire` para `arm64-v8a` | Conocer DRM ni niri |
| `android/app` | `android_main`, MediaCodec, Surface, toque | Codificar ni transportar |

## Flujo de un frame

1. `host/capture` recibe un frame de PipeWire. Si hay otro encolado, descarta el más viejo.
2. `host/encode` produce H.264 Annex-B con `tune=zerolatency` y sin B-frames.
3. `portico-wire` agrega la cabecera con `pts` y `len`.
4. `host/transport` escribe en el único TCP sobre `adb reverse`.
5. `android/app` lee el frame y lo entrega a `AMediaCodec`.
6. El decoder escribe directo en `ANativeWindow`, sin copias intermedias.
7. La tablet devuelve `Feedback` con `decode_ms` y profundidad de cola.

## Flujo de un toque

1. `android-activity` entrega un `MotionEvent` al hilo nativo.
2. `android/app` normaliza x e y a 0..65535 y arma un mensaje `Input`.
3. `host/transport` lo recibe y `portico-wire` lo valida.
4. `host/input` aplica rotación y desplazamiento del output extendido.
5. Se emite el evento en `/dev/uinput`, que niri ve como un dispositivo de entrada más.
6. El cursor y el arrastre ocurren dentro del monitor nuevo.

## Fronteras de diseño

- `portico-wire` no tiene IO. Eso permite testear la negociación sin tablet.
- El host no sabe nada de la versión de Android; solo ve capacidades.
- El lado Android no sabe nada de DRM ni de niri; solo ve ancho, alto, fps y codec.
- Las coordenadas viajan normalizadas para que un cambio de resolución o densidad no rompa el mapeo.
- Los bits de capacidad desconocidos se ignoran, para que un dispositivo nuevo no fuerce un cambio de protocolo.

## Estructura

```text
Project_Portico/
├── Cargo.toml
├── crates/
│   ├── wire/
│   ├── host/{niri,capture,encode,transport,input}/
│   ├── android-core/
│   └── cli/
├── android/app/
├── scripts/
├── docs/
└── tests/
```

## Puntos de extensión

- **Codecs:** nuevo bit en `codecs` y una rama en `encode`. L0 queda intacto.
- **Refresco alto:** `Hello` ya reporta `refresh_hz`; el host decide el fps del output.
- **Lápiz:** `input_caps` ya reserva bits para presión e inclinación.
- **WiFi:** se cambia el transporte, no el wire ni el decoder.
- **Audio:** sería un nuevo tipo de mensaje, no un parche sobre `Frame`.
