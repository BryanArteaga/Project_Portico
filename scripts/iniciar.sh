#!/bin/sh
# F5: arranque opcional desde la sesión de niri.
# No instala servicios: solo levanta los dos binarios si no están corriendo.

set -e

DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$DIR"

if ! pgrep -f 'target/debug/portico-host' >/dev/null 2>&1; then
    nohup ./target/debug/portico-host --width 800 --height 1280 --fps 60 \
        --no-pattern > /tmp/portico-host.log 2>&1 &
fi

if ! pgrep -f 'target/debug/portico-video' >/dev/null 2>&1; then
    nohup ./target/debug/portico-video --output HDMI-A-1 \
        --width 800 --height 1280 --fps 60 --bitrate 7000 \
        > /tmp/portico-video.log 2>&1 &
fi
