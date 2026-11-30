# Protocolo v1

Todo en little-endian. Un único TCP sobre `adb reverse`, sin cifrado en esta versión porque el enlace es loopback. `TCP_NODELAY` activado. Tamaño máximo de frame: 4 MiB.

## Cabecera

14 bytes fijos, antes de cada payload.

| Offset | Tipo | Campo | Valor |
|---|---|---|---|
| 0 | u16 | `magic` | `0x5054` ("PT") |
| 2 | u8 | `version` | 1 |
| 3 | u8 | `type` | ver tabla |
| 4 | u8 | `flags` | ver cada mensaje |
| 5 | u8 | `reserved` | 0 |
| 6 | u32 | `pts` | marca de tiempo del host |
| 10 | u32 | `len` | bytes de payload |

## Tipos de mensaje

| Valor | Nombre | Dirección | Payload |
|---|---|---|---|
| 1 | `Hello` | tablet → host | 21 bytes |
| 2 | `HelloAck` | host → tablet | 16 bytes |
| 3 | `Frame` | host → tablet | H.264 Annex-B |
| 4 | `Input` | tablet → host | 14 bytes por evento |
| 5 | `Feedback` | tablet → host | 8 bytes |
| 6 | `KeyframeReq` | tablet → host | vacío |
| 7 | `Ping` | cualquiera | vacío |
| 8 | `Pong` | cualquiera | vacío |
| 9 | `Goodbye` | cualquiera | 1 byte, razón |

## Hello

| Campo | Tipo | Significado |
|---|---|---|
| `panel_w`, `panel_h` | u16 | Resolución física del panel |
| `refresh_hz` | u16 | Refresco máximo |
| `density_dpi` | u16 | Densidad informativa |
| `codecs` | u32 | Bits: 1 = H264, 2 = HEVC, 4 = AV1 |
| `input_caps` | u32 | Bits: 1 = touch, 2 = pen, 4 = pressure, 8 = tilt |
| `max_decode_w`, `max_decode_h` | u16 | Tamaño máximo que acepta el decoder |
| `reserved` | u8 | 0 |

## HelloAck

| Campo | Tipo | Significado |
|---|---|---|
| `version` | u8 | `min(host, tablet)` |
| `width`, `height` | u16 | Modo elegido para el output |
| `fps` | u8 | Refresco elegido |
| `codec` | u8 | Valor del bit elegido: 1 H.264, 2 HEVC, 4 AV1 |
| `bitrate_bps` | u32 | Bitrate inicial |
| `profile` | u8 | 0 = L0, 1 = L1, 2 = L2 |
| `pos_x`, `pos_y` | i16 | Posición lógica del output en niri |

## Frame

Payload H.264 en formato Annex-B. `flags` tiene el bit 0 en 1 cuando es keyframe. `pts` corresponde al `pts` del frame capturado en el host.

## Input

| Campo | Tipo | Significado |
|---|---|---|
| `source` | u8 | 0 = touch, 1 = pen |
| `id` | u16 | Identificador del dedo o lápiz |
| `x`, `y` | u16 | 0..65535 sobre el output lógico |
| `pressure` | u16 | 0..65535, 0 si no aplica |
| `buttons` | u8 | Máscara de botones |
| `ts_us` | u32 | Timestamp en microsegundos |

Un levantamiento de dedo se reporta con `pressure = 0` y el mismo `id`.

El host convierte `x`/`y` a píxeles del output con `pos_x`/`pos_y` del `HelloAck`, de modo que el evento inyectado tenga coordenadas globales. Así el arrastre no salta al cruzar la frontera entre outputs.

## Feedback

| Campo | Tipo | Significado |
|---|---|---|
| `pts` | u32 | Frame al que corresponde |
| `decode_ms` | u16 | Tiempo de decode medido |
| `queue_depth` | u8 | Frames encolados |
| `dropped` | u8 | Frames descartados desde el último feedback |

## Reglas de negociación

1. La tablet abre la conexión y manda `Hello`. El host responde `HelloAck`.
2. La versión elegida es la menor entre host y tablet.
3. El host elige el codec de la intersección. Si no hay uno común, envía `Goodbye` con razón 2.
4. El primer frame después de conectar, y el primero tras una reconexión, debe ser keyframe. La tablet envía `KeyframeReq` al recibir `HelloAck` y el host fuerza un IDR también por su cuenta, para cubrir clientes que no lo pidan. El host puede responder al mismo mensaje en cualquier momento (por ejemplo al cambiar de conexión).
5. Si la cola supera dos frames, se descarta el más viejo y se informa en `Feedback` como `dropped`. El host usa ese valor, junto con `decode_ms` y `queue_depth`, para mover el bitrate con histéresis.
6. Ante un tipo desconocido, se responde `Goodbye` con razón 3 y se cierra. No se asume que el otro habla una versión futura.
7. Los bits de capacidad que ninguno de los dos conoce se ignoran.

## Razones de Goodbye

| Valor | Motivo |
|---|---|
| 1 | Versión no soportada |
| 2 | Sin codec en común |
| 3 | Mensaje inválido o desconocido |
| 4 | Apagado normal |

## Versionado futuro

Los mensajes nuevos pueden agregar campos **después** de los campos fijos. El receptor usa `len` para ignorar lo que no conoce. Cambiar el orden o el tamaño de los campos existentes rompe v1 y requiere subir `version`.
