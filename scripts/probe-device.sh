#!/bin/sh
# Reconocimiento de la tablet de línea base. Solo lectura.
set -eu

echo "# Pórtico probe — $(date -u +%Y-%m-%dT%H:%M:%SZ)"

echo
echo "## adb devices"
adb devices -l

echo
echo "## identidad"
for prop in \
    ro.product.manufacturer \
    ro.product.model \
    ro.product.device \
    ro.build.version.release \
    ro.build.version.sdk \
    ro.build.version.security_patch \
    ro.product.cpu.abi \
    ro.product.cpu.abilist
do
    printf '%s=' "$prop"
    adb shell getprop "$prop" | tr -d '\r'
done

echo
echo "## pantalla"
adb shell wm size
adb shell wm density
adb shell dumpsys display | grep -i -m1 'supportedModes\|mBaseDisplayInfo' || true

echo
echo "## codecs de video"
adb shell grep -iE 'MediaCodec name=' /vendor/etc/media_codecs_8956.xml 2>/dev/null \
    | grep -iE 'h264|avc|hevc' || true

echo
echo "## enlace USB del host"
for speed in /sys/bus/usb/devices/*/speed; do
    dir=$(dirname "$speed")
    manufacturer=$(cat "$dir/manufacturer" 2>/dev/null || true)
    case "$manufacturer" in
        *HUAWEI*) printf '%s %s %s\n' "$(basename "$dir")" "$(cat "$speed")" "$manufacturer" ;;
    esac
done
