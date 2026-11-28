# Pruebas

## Niveles

| Nivel | Qué cubre | Dónde corre |
|---|---|---|
| Unitarias | Framing, negociación, vectores dorados | `cargo test`, sin hardware |
| Integración | Host + tablet con frames sintéticos | Banco de pruebas, sin escritorio real |
| On-device | Decode, Surface, toque | AGS-L03 por USB |
| Aceptación | Producto terminado, criterios de [CONTEXTO.md](CONTEXTO.md) | Sesión completa de niri |

## Cómo medir latencia

El host guarda el `pts` de cada frame. La tablet devuelve `pts`, `decode_ms` y profundidad de cola en `Feedback`. Con eso se calcula el recorrido completo sin cronómetro a ojo. `portico-host --stats` debe mostrar media y percentil 95.

La medición se hace en L0, con la tablet base, y se anota acá antes de publicar.

| Métrica | Valor medido | Fecha | Condición |
|---|---|---|---|
| Latencia media | — | — | 800×1280@60, H.264, USB 2.0 |
| Percentil 95 | — | — | Igual |
| Frames descartados | — | — | Igual |
| `decode_ms` medio | — | — | `OMX.qcom.video.decoder.avc` |

## Criterios por fase

| Fase | Prueba de salida | Criterio |
|---|---|---|
| F1 | `cargo test -p portico-wire` | Todos los tests en verde; versión futura rechazada sin pánico |
| F2 | `niri msg outputs` y patrón de prueba | Output nuevo visible; al salir vuelve a `disconnected` |
| F3 | Video en la tablet | Imagen continua; latencia medida y registrada arriba |
| F4 | Clic y arrastre | El cursor cruza la frontera entre paneles sin salto |
| F5 | Desconectar y reconectar USB | Imagen y toque se recuperan sin reiniciar niri |
| F6 | Matriz completa en la tablet base | Todos los criterios de [CONTEXTO.md](CONTEXTO.md) cumplidos |

## Regresión mínima antes de cada tag

- [ ] `cargo test --workspace`
- [ ] `cargo build --release`
- [ ] `cargo apk build`
- [ ] `portico-host --diagnostico` con la tablet desconectada
- [ ] `portico-host --diagnostico` con la tablet conectada
- [ ] Patrón de prueba en el output nuevo
- [ ] Clic, arrastre y reconexión
- [ ] Rollback según [OPERACION.md](OPERACION.md)

## Registro de dispositivos

Cada dispositivo probado deja una entrada en `tests/devices/<modelo>.txt` con la salida de `probe-device.sh` y una fila nueva en la matriz de [COMPATIBILIDAD.md](COMPATIBILIDAD.md). Sin esa evidencia, el dispositivo no se marca como compatible.
