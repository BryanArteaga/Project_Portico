# Operación

Las verificaciones de entorno se pueden correr ya. Los comandos `portico-*` están planeados y empezarán a existir cuando avance F2.

## Prechequeo, sin cambios

```sh
adb devices -l
niri msg outputs
cat /sys/class/drm/card0-HDMI-A-1/status
gst-inspect-1.0 vah264enc
id
```

Esperado: el serial `D8TNU20520400209` en `adb devices`, el HDMI en `disconnected`, `vah264enc` disponible y el usuario en los grupos `video` e `input`.

## Reglas udev

Son los dos únicos cambios en el sistema y se pueden deshacer.

`/etc/udev/rules.d/99-uinput.rules`

```text
KERNEL=="uinput", GROUP="input", MODE="0660"
```

`/etc/udev/rules.d/99-drm-connector-status.rules`

```text
ACTION=="add|change", SUBSYSTEM=="drm", KERNEL=="card[0-9]*-*", RUN+="/bin/sh -c 'chgrp video /sys%p/status && chmod 0664 /sys%p/status'"
```

Aplicar y verificar:

```sh
sudo udevadm control --reload
sudo udevadm trigger
ls -l /dev/uinput
cat /sys/class/drm/card0-HDMI-A-1/status
```

Si el `status` sigue sin ser escribible, reiniciar la sesión suele ser suficiente. No tocar otros conectores.

## Android SDK sin IDE

Instalar command-line tools, platform, build-tools y NDK con `sdkmanager`, y un JDK para las herramientas de build. No instalar Android Studio.

```sh
export ANDROID_HOME=/ruta/al/sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/<versión>
sdkmanager --install "platforms;android-34" "build-tools;34.0.0" "ndk;<versión>"
```

`minSdk` es 24. Compilar `arm64-v8a` y `armeabi-v7a`.

## Build e instalación

```sh
cargo build --release
cargo apk build
adb install -r android/app/target/...apk
```

O directo con la tablet conectada:

```sh
cargo apk run
```

## Ejecución

```sh
adb reverse tcp:8787 tcp:8787
portico-host --diagnostico
portico-host --output card0-HDMI-A-1 --width 800 --height 1280 --fps 60
```

Después abrir Pórtico en la tablet. El output nuevo debe aparecer en `niri msg outputs`. Para ubicarlo:

```sh
niri msg output card0-HDMI-A-1 position 1280 0
```

El autostart, cuando exista, se hace con `spawn-sh-at-startup` en `~/.config/niri/config.kdl`, dentro de la sesión de niri. Nada de servicios systemd: el host usa runit con elogind.

## Detener y deshacer

```sh
pkill -f portico-host
adb reverse --remove tcp:8787
adb uninstall <paquete>
sudo rm /etc/udev/rules.d/99-uinput.rules
sudo rm /etc/udev/rules.d/99-drm-connector-status.rules
sudo udevadm control --reload
sudo udevadm trigger
```

Al salir, el watchdog debe devolver el conector a `detect`. Verificar con `cat /sys/class/drm/card0-HDMI-A-1/status`.

## Pruebas largas

Si una sesión prolongada se corta por suspensión, se puede desactivar temporalmente `lock-and-suspend` en Noctalia y volver a dejarlo como estaba al terminar. Valores originales: `lock-and-suspend.enabled = true`, `timeout = 900.0`, `screen-off.enabled = false`, `timeout = 660.0` en `~/.local/state/noctalia/settings.toml`. No dejar el cambio aplicado.

## Problemas comunes

| Síntoma | Causa probable | Acción |
|---|---|---|
| `adb devices` no lista nada | Cable de carga o depuración USB apagada | Cambiar cable y activar depuración |
| `Permission denied` en `/dev/uinput` | Falta la regla udev | Aplicar `99-uinput.rules` y reiniciar la sesión |
| No aparece el output | Conector ocupado o `status` no escribible | Verificar `card0-HDMI-A-1` y la regla DRM |
| Pantalla negra en la tablet | `adb reverse` caído o primer frame no keyframe | Rehacer `adb reverse` y reconectar |
| Imagen congelada | Cola llena y frames descartados | Bajar bitrate o resolución; mirar `Feedback` |
| Latencia alta | Decode software o panel lento | Confirmar `OMX.qcom.video.decoder.avc` y medir de nuevo |
| El toque no mueve el cursor | Falta `uinput` o la rotación está mal | Verificar permisos y el mapeo en `host/input` |
