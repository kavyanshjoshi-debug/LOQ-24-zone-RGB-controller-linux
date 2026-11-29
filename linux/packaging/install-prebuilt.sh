#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

BIN_DIR="$HOME/.local/bin"
ICON_DIR="$HOME/.local/share/icons/hicolor/128x128/apps"
APP_DIR="$HOME/.local/share/applications"

BIN_TARGET="$BIN_DIR/loq-rgb-controller"
ICON_TARGET="$ICON_DIR/loq-rgb-controller.png"
DESKTOP_TARGET="$APP_DIR/loq-rgb-controller.desktop"

mkdir -p "$BIN_DIR" "$ICON_DIR" "$APP_DIR"
install -m 0755 "$SCRIPT_DIR/bin/loq-rgb-controller" "$BIN_TARGET"
install -m 0644 "$SCRIPT_DIR/share/loq-rgb-controller.png" "$ICON_TARGET"

EXEC_QUOTED="$BIN_TARGET"
if [[ "$BIN_TARGET" == *" "* ]]; then
  EXEC_QUOTED="\"$BIN_TARGET\""
fi

cat > "$DESKTOP_TARGET" <<EOF
[Desktop Entry]
Type=Application
Name=LOQ 24-Zone RGB Controller
Comment=Control Lenovo LOQ 24-Zone RGB Keyboard lighting and effects
Exec=$EXEC_QUOTED
Icon=$ICON_TARGET
Terminal=false
Categories=Utility;Settings;
StartupNotify=true
EOF
chmod 0644 "$DESKTOP_TARGET"

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true

echo "Installed user launcher: $DESKTOP_TARGET"
echo ""
echo "Installing udev rule (uaccess) and loq-keyd systemd service (requires sudo)..."
sudo install -m 0755 "$SCRIPT_DIR/bin/loq-keyd" /usr/local/bin/loq-keyd
sudo install -m 0644 "$SCRIPT_DIR/systemd/loq-keyd.service" /etc/systemd/system/loq-keyd.service
sudo install -m 0644 "$SCRIPT_DIR/udev/70-loq-rgb.rules" /etc/udev/rules.d/70-loq-rgb.rules
sudo systemctl daemon-reload
sudo systemctl enable --now loq-keyd.service
sudo udevadm control --reload-rules
sudo udevadm trigger

echo "Done! Launch 'LOQ 24-Zone RGB Controller' from your application menu."
