#!/bin/sh
# Permisos necesarios para F2 y F4. Reversible borrando los dos archivos.
set -eu

sudo tee /etc/udev/rules.d/99-uinput.rules >/dev/null <<'EOF'
KERNEL=="uinput", GROUP="input", MODE="0660"
EOF

sudo tee /etc/udev/rules.d/99-drm-connector-status.rules >/dev/null <<'EOF'
ACTION=="add|change", SUBSYSTEM=="drm", KERNEL=="card[0-9]*-*", RUN+="/bin/sh -c 'chgrp video /sys%p/status && chmod 0664 /sys%p/status'"
EOF

sudo udevadm control --reload
sudo udevadm trigger

echo "--- permisos resultantes ---"
ls -l /dev/uinput /sys/class/drm/card0-HDMI-A-1/status
