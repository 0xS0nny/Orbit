#!/bin/bash
# One-time setup of a Spark for the Orbit app's care actions (power, cool mode, updates,
# cable addresses). The app runs it with sudo when you ask it to and give your password;
# you can also run it yourself:
#
#     sudo bash ~/.orbit-app/setup/setup.sh
#
# It installs three small things and changes nothing else:
#   /usr/local/sbin/orbit-app-helper                  the fixed list of actions the app may take as root
#   /etc/sudoers.d/orbit-app                          lets your login run that one file without a password
#   /etc/systemd/system/orbit-app-gpu-clock.service   re-applies the GPU clock cap at boot (off until you switch it on)
#
# Undo everything with:  sudo bash ~/.orbit-app/setup/setup.sh --remove
set -euo pipefail
[ "$(id -u)" -eq 0 ] || { echo "Run this with sudo." >&2; exit 1; }
HERE=$(cd "$(dirname "$0")" && pwd)
USER_NAME=${SUDO_USER:-}
[ -n "$USER_NAME" ] && [ "$USER_NAME" != root ] || { echo "Run it with sudo from your own login, not as root directly." >&2; exit 1; }

if [ "${1:-}" = "--remove" ]; then
  systemctl disable --now orbit-app-gpu-clock.service >/dev/null 2>&1 || true
  rm -f /etc/systemd/system/orbit-app-gpu-clock.service /etc/default/orbit-app-gpu-clock /etc/sudoers.d/orbit-app /usr/local/sbin/orbit-app-helper
  systemctl daemon-reload
  echo "Removed. (Cable addresses set through the app stay; remove /etc/netplan/60-orbit-app-ring.yaml to drop them.)"
  exit 0
fi

install -o root -g root -m 0755 "$HERE/orbit-app-helper" /usr/local/sbin/orbit-app-helper

cat > /etc/systemd/system/orbit-app-gpu-clock.service <<'UNIT'
[Unit]
Description=Orbit app: cap the GPU clock to keep the Spark cooler
After=nvidia-persistenced.service
Wants=nvidia-persistenced.service

[Service]
Type=oneshot
RemainAfterExit=yes
EnvironmentFile=/etc/default/orbit-app-gpu-clock
ExecStart=/usr/bin/nvidia-smi -lgc 300,${GPU_MAX_MHZ}
ExecStop=/usr/bin/nvidia-smi -rgc

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload

# Write the rule to a temporary file and let visudo check it before it counts.
RULE=$(mktemp)
printf '%s ALL=(root) NOPASSWD: /usr/local/sbin/orbit-app-helper\n' "$USER_NAME" > "$RULE"
visudo -cf "$RULE" >/dev/null
install -o root -g root -m 0440 "$RULE" /etc/sudoers.d/orbit-app
rm -f "$RULE"

echo "Done on $(hostname)."
sudo -u "$USER_NAME" sudo -n /usr/local/sbin/orbit-app-helper status | sed 's/^/    /'
