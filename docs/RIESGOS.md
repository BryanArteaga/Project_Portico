# Riesgos

Se revisa al empezar cada fase y antes de cada tag. Un riesgo con severidad alta abierta bloquea F6.

| ID | Riesgo | Prob. | Impacto | Mitigación | Disparador para revisar |
|---|---|---|---|---|---|
| R1 | El backend de niri es experimental y puede no crear el output en este kernel | Media | Alto | Probar F2 antes de escribir el stream; usar la técnica documentada como referencia, no como promesa | `niri msg outputs` no muestra el output nuevo |
| R2 | Encaje no tiene licencia y no se puede reutilizar su código | Alta | Alto | Clean-room desde el primer día; guardar solo notas de técnica, nunca fragmentos | Cualquier copia de código del repo ajeno |
| R3 | `/dev/uinput` solo lo puede usar root | Alta | Medio | Regla udev al grupo `input` y verificación antes de F4 | `Permission denied` al crear el dispositivo |
| R4 | El conector HDMI rechaza el modo por pixel clock | Baja | Medio | L0 usa 800×1280@60, unos 68 MHz, holgado frente al límite típico | El output se crea pero no muestra imagen |
| R5 | La latencia en la AGS-L03 sea demasiado alta para usarla | Media | Alto | Medir en F3, no estimar; bajar bitrate y descartar frames viejos antes de subir resolución | Percentil 95 por encima del umbral acordado |
| R6 | `MediaCodec` en Android 7 sea exigente con Annex-B o keyframes | Media | Medio | Forzar keyframe al conectar y tras reconexión; vectores dorados en F1 | Pantalla negra o frames corruptos |
| R7 | `adb reverse` se caiga al desconectar el cable | Alta | Medio | Reconexión automática en F5 y `Goodbye` ordenado | Desaparece el dispositivo en `adb devices` |
| R8 | La suspensión de Noctalia corte pruebas largas | Media | Bajo | Tweak temporal y restauración inmediata, con los valores de [OPERACION.md](OPERACION.md) | La sesión se suspende en medio de una prueba |
| R9 | Crecer el alcance antes del 1.0 | Media | Alto | Lápiz, WiFi y audio quedan en F7 por decisión escrita | Aparece un requisito nuevo en F3 o F4 |
| R10 | El Glue de `android-activity` o `cargo-apk` cambie de versión | Baja | Medio | Fijar versiones en el lockfile y validar `cargo apk build` en un clone limpio | El build falla después de una actualización |

## Cómo usar esta tabla

- **Prob.** es probabilidad e **Impacto** es consecuencia para el producto, no para el código.
- Al cerrar un riesgo, se anota la evidencia en [PRUEBAS.md](PRUEBAS.md) y se cambia el disparador por "cerrado".
- Si aparece un riesgo nuevo, se agrega con ID nuevo. No se reutilizan los IDs.
