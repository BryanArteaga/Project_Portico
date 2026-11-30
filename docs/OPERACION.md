# Operación

Las verificaciones de entorno se pueden correr ya. Desde F2 existe `portico-host`, que crea el monitor extendido en niri y lo retira al salir.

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

### Evento udev para que niri vea el conector

Escribir `on` en `status` cambia el conector en el kernel, pero **no genera ningún evento udev**. niri solo reescanea los conectores cuando recibe un `change` del dispositivo DRM. Después de forzar el conector hay que disparar ese evento una vez (requiere contraseña):

```fish
printf 'on' > /sys/class/drm/card0-HDMI-A-1/status
sudo udevadm trigger --action=change --sysname-match=card0
```

Sin ese paso, `niri msg outputs` sigue mostrando solo `eDP-1`. Con el output ya visible, `portico-host` puede recrearlo sin volver a pedir `sudo`.

## Android SDK sin IDE

Instalar command-line tools, platform, build-tools y NDK con `sdkmanager`, y un JDK para las herramientas de build. No instalar Android Studio.

```sh
export ANDROID_HOME=$HOME/Android/Sdk
export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/25.2.9519653
export ANDROID_NDK_HOME=$ANDROID_NDK_ROOT
export JAVA_HOME=/usr/lib/jvm/default-jdk
sdkmanager --sdk_root=$ANDROID_HOME 'platforms;android-33' 'build-tools;33.0.2'
```

NDK r25c solo acepta platforms hasta la 33, aunque `targetSdk` sea 34: tener solo la platform 34 instalada hace que `cargo apk build` falle con «Android SDK has no platforms installed». `minSdk` es 24 y `targetSdk` 34. El manifiesto lo genera `cargo-apk` desde `[package.metadata.android]`; no escribir uno a mano. El build target configurado es `aarch64-linux-android` (`arm64-v8a`).

## Build e instalación

```sh
export PATH="$HOME/.cargo/bin:$JAVA_HOME/bin:$PATH"
cargo build --offline --release
cargo apk build --manifest-path crates/tablet/Cargo.toml
adb install -r target/debug/apk/portico-tablet.apk
```

`cargo apk` no tiene `--version`; `cargo apk build` es el comando correcto. Para compilar e instalar en un paso con la tablet conectada:

```sh
cargo apk run --manifest-path crates/tablet/Cargo.toml
```

## Ejecución

Primero dejar el output de F2 activo (`portico-host` es el watchdog que mantiene el conector y el modo). Después levantar el servidor de video y abrir la app en la tablet:

```sh
./target/debug/portico-host --width 800 --height 1280 --fps 60
adb reverse tcp:8787 tcp:8787
./target/debug/portico-video --output HDMI-A-1 --width 800 --height 1280 --fps 60 --bitrate 7000
adb shell am start -n com.portico.tablet/android.app.NativeActivity
```

`portico-video` lanza solo el cliente persistente de ScreenCast (`scripts/screencast.py`) y elige de `pw-dump` el modifier `XR24:0x0200000000000901`, que es el que VA-API sabe importar. Si el nodo anuncia otro, se puede forzar con `--drm-format`. El output nuevo debe aparecer en `niri msg outputs` como `HDMI-A-1`. `portico-host` ya aplica el modo y la posición. Para hacerlo a mano:

```sh
niri msg output HDMI-A-1 custom-mode 800x1280@60
niri msg output HDMI-A-1 position set 1366 0
```

Hay que usar `custom-mode`, no `mode`: sin EDID el conector forzado solo anuncia 640×480 y `mode` termina volviendo a ese tamaño. `custom-mode` fija los 800×1280 reales.

El autostart, cuando exista, se hace con `spawn-sh-at-startup` en `~/.config/niri/config.kdl`, dentro de la sesión de niri. Nada de servicios systemd: el host usa runit con elogind.

## Entrada táctil (F4)

`portico-video` crea un **puntero absoluto** en `/dev/uinput` al recibir el primer `Input` de la tablet. No hace falta iniciar nada más ni ejecutar comandos como root: la regla `99-uinput.rules` ya dio acceso al grupo `input`.

Verificación rápida, con la app abierta y un dedo en la tablet:

```sh
libinput list-devices | grep -A12 'Portico Pointer'
adb shell input tap 120 90
niri msg focused-output
```

El dispositivo debe aparecer con `Capabilities: pointer` y `Size` igual al escritorio completo (por ejemplo `2165x1279` para `eDP-1` de 1366 px más el extendido de 800 px). El tap debe enfocar `HDMI-A-1` aunque antes estuviera enfocado `eDP-1`. El recorrido se mide en coordenadas globales, así que al cruzar de un output a otro no hay reinicio ni salto.

Si el output se mueve con `niri msg output HDMI-A-1 position set ...` mientras la app está abierta, hay que reconectar la tablet: `portico-video` toma la posición del `HelloAck` al negociar.

## Robustez y diagnóstico (F5)

`portico-video` ya no usa `gst-launch-1.0`: corre `scripts/encode.py`, el mismo pipeline con un socket UNIX de control. Eso permite dos cosas sin reiniciar el codificador:

- **Bitrate adaptativo.** Cada `Feedback` alimenta un controlador con histéresis: 5 muestras seguidas por encima de 60 ms, cola ≥ 2 o descartes bajan el bitrate un 20 % hasta 2500 kbps; 45 muestras sanas lo suben hasta el valor configurado. Hay 3 s de enfriamiento entre cambios.
- **Keyframe bajo demanda.** El host fuerza un IDR al conectar y cuando llega `KeyframeReq` de la tablet, que lo envía en cada handshake. Se ve como `F5: keyframe solicitado` en el log del host y `[encode] keyframe forzado` en el del codificador.

El redirect USB se repara solo: `portico-host` revisa cada segundo `adb devices` y `adb reverse --list`. Si la tablet vuelve o el redirect desapareció, reaplica `adb reverse tcp:8787 tcp:8787`. Desconectar y reconectar el cable recupera imagen y toque sin tocar niri. Para correr solo F2 sin este vigilante: `portico-host --no-reverse`.

### Diagnóstico

```sh
./target/debug/portico-host --diagnostico
```

Muestra el estado del conector y de `/dev/uinput`, los outputs de niri, `adb devices`, `adb reverse --list`, quién escucha en 8787, el dispositivo `Portico Pointer` y los últimos 20 eventos. El registro vivo está en `/tmp/portico-eventos.log` (o `$TMPDIR/portico-eventos.log`).

### Arranque desde la sesión

No se instala nada por defecto. Si quieres que arranque al iniciar niri, agrega a `~/.config/niri/config.kdl`:

```kdl
spawn-sh-at-startup "/home/brste/Project/Project_Portico/scripts/iniciar.sh"
```

`scripts/iniciar.sh` levanta `portico-host` y `portico-video` en segundo plano dentro de la sesión; la app de la tablet se abre igual que siempre. Para no dejarlo activo, quita esa línea. Nada de servicios systemd.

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

Al salir, `portico-host` devuelve el conector a `detect` y verifica con `cat /sys/class/drm/card0-HDMI-A-1/status`. Escribir `detect` tampoco emite un evento udev: niri conserva el output en su lista hasta que recibe otro `change` (o se reinicia la sesión). Para retirarlo en el momento:

```fish
sudo udevadm trigger --action=change --sysname-match=card0
```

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
| El toque no mueve el cursor | Falta `uinput` o la posición del output cambió | Verificar permisos, `libinput list-devices` y reconectar la tablet |
