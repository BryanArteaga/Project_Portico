# Contexto del proyecto

## El problema

niri no crea outputs virtuales por su cuenta. Casi todas las soluciones para usar una tablet como segunda pantalla espejan el escritorio o dependen de KDE y systemd, y las más pulidas piden Android 8.1 o 10. Lo que buscamos acá es un monitor extendido real, por USB, en un host Void Linux con niri + Noctalia y runit/elogind.

## La línea base

La tablet conectada es una HUAWEI AGS-L03 con Android 7.0, pantalla 800×1280 a 60 Hz y USB 2.0 a 480 Mbit/s. Es un objetivo de diseño incómodo a propósito: vieja, poca RAM y un solo refresco. Si funciona ahí, hacia arriba solo mejora. Los datos medidos y la matriz de compatibilidad están en [COMPATIBILIDAD.md](COMPATIBILIDAD.md).

## Lo que decidimos hacer

- El host va en Rust, porque captura PipeWire, protocolos Wayland, GStreamer y async para el stream encajan en un binario liviano y sin recolector de basura.
- Android también va en Rust puro. `android-activity` genera el glue Java en el build, `ndk` da acceso a `AMediaCodec` y `ANativeWindow`, y `cargo-apk` empaqueta e instala sin IDE. No escribimos Kotlin ni usamos Android Studio.
- El código es propio. Encaje se usa solo como referencia de técnica porque no tiene licencia, así que fork-earlo no es una opción.
- La versión 1.0 hace una sola cosa bien: USB y video→táctil.
- El perfil L0 queda fijo en 800×1280 a 60 Hz con H.264. Todo lo demás se negocia hacia arriba según el dispositivo.
- El transporte es un único TCP sobre `adb reverse`, sin WiFi ni WebRTC en esta versión.
- El toque se reporta con eventos normales de Android y se inyecta en el host con `/dev/uinput`. No hace falta root ni UHID en la tablet.

El detalle con motivos está en [DECISIONES.md](DECISIONES.md).

## Lo que no hacemos en 1.0

- Espejar la pantalla.
- WiFi, WebRTC, lápiz, audio ni ajustes de color.
- Kotlin, Android Studio ni Gradle.
- Fork de Encaje ni dependencias de systemd en el host.
- Root en la tablet.

## Cómo se ve el producto terminado

Pórtico 1.0 está terminado cuando se cumplen todas estas condiciones:

1. `portico-host` levanta un output nuevo en niri sobre `card0-HDMI-A-1`, lo posiciona a la derecha del panel interno y la tablet muestra ese escritorio extendido. No es un clon.
2. Se puede mover una ventana al monitor nuevo con el teclado y arrastrarla con el dedo en la tablet. El mapeo de coordenadas respeta la rotación del panel.
3. La latencia está medida y registrada en [PRUEBAS.md](PRUEBAS.md), no estimada a ojo. Si pasa el umbral acordado, se baja bitrate o resolución antes de publicar.
4. Desconectar y reconectar el cable se recupera solo, sin reiniciar niri.
5. Arranca desde la sesión de niri y se detiene limpio: el conector DRM vuelve a `detect`, el proceso termina y no quedan reglas colgadas.
6. La APK se compila con `cargo apk` desde línea de comandos, siguiendo solo [OPERACION.md](OPERACION.md).
7. El diagnóstico dice qué falta cuando falla: `adb`, permisos de `uinput`, conector libre o codec ausente.
8. Un clone fresco compila y pasa las pruebas sin conocimientos previos del proyecto.

## Después del 1.0

Los perfiles L1 y L2, la presión e inclinación de lápiz, el WiFi opcional y el audio son extensiones. Se agregan como capacidades nuevas del protocolo, sin tocar el comportamiento de L0. La puerta de entrada está en [FASES.md](FASES.md), fase F7.
