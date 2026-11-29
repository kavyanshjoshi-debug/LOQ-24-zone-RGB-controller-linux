#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

BIN_DIR="$HOME/.local/bin"
ICON_DIR="$HOME/.local/share/icons/hicolor/128x128/apps"
APP_DIR="$HOME/.local/share/applications"

BIN_TARGET="$BIN_DIR/loq-rgb-controller"
ICON_TARGET="$ICON_DIR/loq-rgb-controller.png"
DESKTOP_TARGET="$APP_DIR/loq-rgb-controller.desktop"

WITH_SYSTEM=""
for arg in "$@"; do
    case "$arg" in
        --with-system) WITH_SYSTEM="yes" ;;
        --no-system) WITH_SYSTEM="no" ;;
        -h|--help)
            cat <<EOF
Usage: $(basename "$0") [--with-system | --no-system]

Builds and installs LOQ 24-Zone RGB Controller for the current user:
  - Binary:  ~/.local/bin/loq-rgb-controller
  - Icon:    ~/.local/share/icons/hicolor/128x128/apps/loq-rgb-controller.png
  - Desktop: ~/.local/share/applications/loq-rgb-controller.desktop

Options:
  --with-system   Also install udev rule and loq-keyd systemd service (uses sudo)
  --no-system     Skip system-wide udev/systemd installation
EOF
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 1
            ;;
    esac
done

echo "==> Checking prerequisites..."
missing_build=()
for cmd in node npm cargo; do
    if command -v "$cmd" >/dev/null 2>&1; then
        echo "  [OK] $cmd ($(command -v "$cmd"))"
    else
        echo "  [MISSING] $cmd (required to build)"
        missing_build+=("$cmd")
    fi
done

if [ "${#missing_build[@]}" -gt 0 ]; then
    echo ""
    echo "Error: Missing required build tool(s): ${missing_build[*]}" >&2
    echo "Please install Node.js/npm and Rust (cargo) and re-run this script." >&2
    exit 1
fi

for cmd in pw-record gst-launch-1.0; do
    if command -v "$cmd" >/dev/null 2>&1; then
        echo "  [OK] $cmd ($(command -v "$cmd"))"
    else
        case "$cmd" in
            pw-record)
                echo "  [WARN] pw-record not found (PipeWire CLI — needed for Audio Reactive effect)"
                ;;
            gst-launch-1.0)
                echo "  [WARN] gst-launch-1.0 not found (GStreamer — needed for Screen Ambiance effect)"
                ;;
        esac
    fi
done

echo ""
echo "==> Building frontend (Next.js)..."
cd "$SCRIPT_DIR"
npm install
npm run build

echo ""
echo "==> Building Tauri backend (release, custom-protocol)..."
cd "$SCRIPT_DIR/src-tauri"
cargo build --release --features custom-protocol

echo ""
echo "==> Building loq-keyd (release)..."
cd "$SCRIPT_DIR/linux/loq-keyd"
cargo build --release

echo ""
echo "==> Installing user application files..."
mkdir -p "$BIN_DIR" "$ICON_DIR" "$APP_DIR"

install -m 0755 "$SCRIPT_DIR/src-tauri/target/release/led-controller-driver" "$BIN_TARGET"
install -m 0644 "$SCRIPT_DIR/src-tauri/icons/128x128.png" "$ICON_TARGET"

# Generate .desktop entry dynamically using the current user's $HOME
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

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "  Installed binary:  $BIN_TARGET"
echo "  Installed icon:    $ICON_TARGET"
echo "  Installed desktop: $DESKTOP_TARGET"

if [[ ":$PATH:" != *":$BIN_DIR:"* ]]; then
    echo "  Note: $BIN_DIR is not in your PATH. You can still launch from your app menu,"
    echo "        or add 'export PATH=\"\$HOME/.local/bin:\$PATH\"' to your shell profile."
fi

install_system_components() {
    echo ""
    echo "==> Installing system components (requires sudo)..."
    echo "    This installs:"
    echo "      - /etc/udev/rules.d/70-loq-rgb.rules (USB/HID uaccess for active session)"
    echo "      - /usr/local/bin/loq-keyd (zone-only keyboard event relay)"
    echo "      - /etc/systemd/system/loq-keyd.service (sandboxed DynamicUser service)"
    echo "    Your user account will NOT be added to the 'input' group."

    sudo install -m 0644 "$SCRIPT_DIR/linux/udev/70-loq-rgb.rules" /etc/udev/rules.d/70-loq-rgb.rules
    sudo install -m 0755 "$SCRIPT_DIR/linux/loq-keyd/target/release/loq-keyd" /usr/local/bin/loq-keyd
    sudo install -m 0644 "$SCRIPT_DIR/linux/systemd/loq-keyd.service" /etc/systemd/system/loq-keyd.service

    sudo udevadm control --reload-rules
    sudo udevadm trigger --subsystem-match=hidraw --subsystem-match=usb || true

    sudo systemctl daemon-reload
    sudo systemctl enable --now loq-keyd.service

    echo "  [OK] udev rules reloaded and loq-keyd.service enabled & started."
}

echo ""
if [ "$WITH_SYSTEM" = "yes" ]; then
    install_system_components
elif [ "$WITH_SYSTEM" = "no" ]; then
    echo "==> Skipping system-wide udev/loq-keyd installation (--no-system)."
elif [ -t 0 ]; then
    read -r -p "Install udev rule (for rootless USB HID access) and loq-keyd service (for Key Press Reactive) using sudo? [Y/n] " reply
    case "${reply:-Y}" in
        [Yy]|[Yy][Ee][Ss]|"")
            install_system_components
            ;;
        *)
            echo "==> Skipped system-wide udev/loq-keyd installation."
            echo "    You can install them later with: ./install.sh --with-system"
            ;;
    esac
else
    echo "==> Non-interactive shell detected; skipping sudo system installation."
    echo "    Run './install.sh --with-system' to install udev rules and loq-keyd.service."
fi

echo ""
echo "Installation complete! Launch 'LOQ 24-Zone RGB Controller' from your application menu or run:"
echo "  $BIN_TARGET"
