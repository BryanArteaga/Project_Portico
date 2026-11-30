# Fases y progreso

Regla de avance: no se pasa de fase sin evidencia ejecutable. Cada fase deja un comando que se puede correr y una línea actualizada acá.

## Tablero

### Backlog

- [ ] F6 — Cierre de 1.0 (release)
- [ ] F7 — Perfiles superiores (M5, fuera de 1.0)

### En progreso

Ninguna fase en este momento.

### Completado

- [x] F0 — Decisiones y documentación. Cerrada el 2026-11-27.
- [x] F1 — Reconocimiento y protocolo (M0). Cerrada el 2026-11-28. Evidencia: 12 tests en verde y `tests/devices/AGS-L03.txt`.
- [x] F2 — Output virtual en niri (M1). Cerrada el 2026-11-28. Evidencia: `evidence/F2-salida.txt` muestra `HDMI-A-1` a 800×1280@59.928 en (1366, 0) con el patrón de prueba, y el rollback a un solo output con el conector en `disconnected`.
- [x] F3 — Video por USB (M2). Cerrada el 2026-11-28. Evidencia: `evidence/F3-video.txt` y `evidence/F3-tablet.png`: H.264 a 800×1280@60 por `adb reverse`, 736 frames sin descartes y latencia mediana de 38 ms.
- [x] F4 — Táctil de vuelta (M3). Cerrada el 2026-11-30. Evidencia: `evidence/F4-input.txt`: puntero absoluto vía `/dev/uinput`, clic desde el panel interno enfoca el extendido y el arrastre no se reinicia en la frontera.
- [x] F5 — Robustez y diagnóstico (M4). Cerrada el 2026-11-30. Evidencia: `evidence/F5-robustez.txt` y `evidence/F5-tablet.png`: bitrate adaptativo, keyframe bajo demanda, `adb reverse` reaplicado solo y reconexión USB real sin reiniciar niri.

### Reglas del tablero

- Al empezar una fase se mueve a **En progreso** y se escribe la fecha.
- Solo se mueve a **Completado** cuando su criterio de salida tiene evidencia ejecutable, no cuando "parece que funciona".
- Si una fase se bloquea, vuelve al **Backlog** con el motivo anotado y el riesgo asociado de [RIESGOS.md](RIESGOS.md).
- Este tablero se actualiza en el mismo momento en que cambia el estado, no al final de la sesión.

## Cómo empezamos

F0 ya está cerrada: nombre, ruta, stack, origen del código, alcance y perfil base están escritos en [DECISIONES.md](DECISIONES.md). El primer trabajo real es F1, que no toca el sistema: solo crea el workspace, el script de reconocimiento y los tests del protocolo. Recién en F2 se tocan permisos y el conector DRM.

Orden de entrada:

1. Leer [CONTEXTO.md](CONTEXTO.md) y [DECISIONES.md](DECISIONES.md).
2. Crear el workspace y el crate `portico-wire`.
3. Correr `probe-device.sh` con la tablet conectada y guardar la salida como evidencia de F1.
4. Pasar a F2 con las reglas udev de [OPERACION.md](OPERACION.md).

## F0 — Decisiones y documentación

- **Objetivo:** fijar el rumbo antes de escribir código.
- **Salida:** este set de documentos.
- **Aceptación:** no quedan decisiones abiertas que bloqueen F1.
- **Estado:** completada.

## F1 — Reconocimiento y protocolo

- **Objetivo:** tener el contrato entre host y tablet, y los datos reales del dispositivo base.
- **Entrada:** tablet conectada por `adb`.
- **Tareas:** `scripts/probe-device.sh`, crate `portico-wire` con `Hello`, `HelloAck`, `Frame`, `Input` y `Feedback`, vectores dorados de test.
- **Salida:** tests en verde y un `probe.txt` con la salida del script.
- **Aceptación:** la negociación elige L0 para la AGS-L03 y rechaza un `HELLO` con versión futura sin pánico.
- **Sin tocar:** udev, DRM, APK, GStreamer.

## F2 — Output virtual en niri

- **Objetivo:** que niri muestre un monitor nuevo antes de que exista la tablet.
- **Entrada:** reglas udev aplicadas y `card0-HDMI-A-1` libre.
- **Tareas:** escribir el `status` del conector, crear el output con el modo 800×1280@60, posicionarlo, patrón de prueba, watchdog que restaura `detect` al salir.
- **Salida:** `niri msg outputs` lista el output nuevo y el patrón se ve en el HDMI.
- **Aceptación:** al matar el proceso el output desaparece y el conector vuelve a `disconnected`.
- **Riesgo:** ver [RIESGOS.md](RIESGOS.md), R1 y R4.

## F3 — Video por USB

- **Objetivo:** mover frames H.264 de la PC a la tablet.
- **Entrada:** F2 funcionando y SDK/NDK instalados por línea de comandos.
- **Tareas:** captura PipeWire con descarte de frames viejos, encode VA-API con `vah264enc`, `adb reverse tcp:8787 tcp:8787`, app `android-activity` con `AMediaCodec` directo a `ANativeWindow`.
- **Salida:** video visible en la tablet y primer número de latencia registrado.
- **Aceptación:** el escritorio extendido se ve continuo, sin frames congelados, y la latencia queda documentada aunque sea alta.
- **Estado:** completada el 2026-11-28. Latencia mediana 38 ms, media 40,7 ms, rango 17–81 ms sobre 327 muestras.

## F4 — Táctil de vuelta

- **Objetivo:** que el dedo en la tablet mueva el cursor en el monitor nuevo.
- **Entrada:** F3 funcionando.
- **Tareas:** `MotionEvent` → coordenadas normalizadas → mensaje `Input` → `/dev/uinput`, mapeo de rotación y resolución.
- **Salida:** clic y arrastre funcionando.
- **Aceptación:** arrastrar una ventana desde el panel interno al extendido no salta en la frontera.
- **Estado:** completada el 2026-11-30. Se usa un puntero absoluto, no un touchscreen, para que libinput no asocie el dispositivo a un output concreto; las coordenadas son globales y suman `pos_x`/`pos_y` del output negociado. Evidencia en `evidence/F4-input.txt`.

## F5 — Robustez y diagnóstico

- **Objetivo:** que sea usable todos los días, no solo en una prueba.
- **Tareas:** bitrate adaptativo por `Feedback`, keyframe bajo demanda, reconexión tras desconectar el cable, CLI con `--diagnostico`, autostart desde la sesión, registro de eventos.
- **Salida:** `portico-host --diagnostico` y una sesión completa de reconexión grabada.
- **Aceptación:** desconectar y reconectar el USB recupera imagen y toque sin reiniciar niri.
- **Estado:** completada el 2026-11-30. El codificador pasa de `gst-launch` a `scripts/encode.py` con un socket de control para cambiar bitrate y forzar IDR sin reiniciar el pipeline. El watchdog vigila `adb devices` y `adb reverse --list` y reaplica el redirect cuando la tablet vuelve. Evidencia en `evidence/F5-robustez.txt`.

## F6 — Cierre de 1.0

- **Objetivo:** publicar un producto terminado, no un experimento.
- **Checklist de salida:**
  - [ ] Todas las fases F1–F5 marcadas como completadas con evidencia.
  - [ ] Matriz de [PRUEBAS.md](PRUEBAS.md) pasada en la tablet base.
  - [ ] Latencia medida y aceptada.
  - [ ] `cargo apk build` probado desde un clone limpio.
  - [ ] `cargo build --release` probado desde un clone limpio.
  - [ ] [OPERACION.md](OPERACION.md) seguido paso a paso sin correcciones manuales.
  - [ ] Rollback probado: desinstalar APK, borrar reglas udev, conector en `detect`.
  - [ ] `CHANGELOG.md` con la versión 1.0.0.
  - [ ] [RIESGOS.md](RIESGOS.md) revisado y sin riesgos abiertos de severidad alta.
- **Salida:** tag `v1.0.0` y binarios publicados.

## F7 — Perfiles superiores

Fuera del 1.0. Habilita L1 y L2, lápiz con presión e inclinación, WiFi opcional y audio. Se agrega como capacidades nuevas del protocolo sin romper L0.

## Cómo terminamos

El producto termina en F6. La señal concreta no es "compila", sino que otra persona puede seguir [OPERACION.md](OPERACION.md), conectar la tablet y tener un monitor extendido con toque, sin saber cómo está hecho. Todo lo que venga después es extensión, no parte del primer producto.
