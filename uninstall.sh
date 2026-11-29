#!/usr/bin/env bash
set -euo pipefail

BIN_TARGET="$HOME/.local/bin/loq-rgb-controller"
ICON_TARGET="$HOME/.local/share/icons/hicolor/128x128/apps/loq-rgb-controller.png"
DESKTOP_TARGET="$HOME/.local/share/applications/loq-rgb-controller.desktop"
CONFIG_BASE="${XDG_CONFIG_HOME:-$HOME/.config}"
AUTOSTART_TARGET="$CONFIG_BASE/autostart/loq-rgb-controller.desktop"
SETTINGS_DIR="$CONFIG_BASE/loq-rgb-controller"

REMOVE_SYSTEM=""
for arg in "$@"; do
    case "$arg" in
        --with-system) REMOVE_SYSTEM="yes" ;;
        --no-system) REMOVE_SYSTEM="no" ;;
        -h|--help)
            cat <<EOF
Usage: $(basename "$0") [--with-system | --no-system]

Removes user-level LOQ 24-Zone RGB Controller files:
  - ~/.local/bin/loq-rgb-controller
  - ~/.local/share/icons/hicolor/128x128/apps/loq-rgb-controller.png
  - ~/.local/share/applications/loq-rgb-controller.desktop
  - \$XDG_CONFIG_HOME/autostart/loq-rgb-controller.desktop (if present)

Options:
  --with-system   Also remove loq-keyd, loq-keyd.service, and 70-loq-rgb.rules (uses sudo)
  --no-system     Skip removing system-wide udev/systemd files
EOF
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 1
            ;;
    esac
done

echo "==> Removing user application files..."
for f in "$BIN_TARGET" "$ICON_TARGET" "$DESKTOP_TARGET" "$AUTOSTART_TARGET"; do
    if [ -e "$f" ] || [ -L "$f" ]; then
        rm -f "$f"
        echo "  Removed: $f"
    fi
done

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
fi

if [ -d "$SETTINGS_DIR" ]; then
    echo "  Note: Saved settings remain in $SETTINGS_DIR (remove manually if desired)."
fi

remove_system_components() {
    echo ""
    echo "==> Removing system components (requires sudo)..."
    if systemctl list-unit-files loq-keyd.service >/dev/null 2>&1; then
        sudo systemctl disable --now loq-keyd.service >/dev/null 2>&1 || true
    fi
    sudo rm -f /etc/systemd/system/loq-keyd.service
    sudo rm -f /usr/local/bin/loq-keyd
    sudo rm -f /etc/udev/rules.d/70-loq-rgb.rules

    sudo systemctl daemon-reload || true
    sudo udevadm control --reload-rules || true
    sudo udevadm trigger --subsystem-match=hidraw --subsystem-match=usb || true
    echo "  [OK] Removed loq-keyd, loq-keyd.service, and 70-loq-rgb.rules."
}

has_system_files=false
if [ -e /etc/systemd/system/loq-keyd.service ] || [ -e /usr/local/bin/loq-keyd ] || [ -e /etc/udev/rules.d/70-loq-rgb.rules ]; then
    has_system_files=true
fi

if [ "$has_system_files" = true ]; then
    echo ""
    if [ "$REMOVE_SYSTEM" = "yes" ]; then
        remove_system_components
    elif [ "$REMOVE_SYSTEM" = "no" ]; then
        echo "==> Keeping system-wide udev/loq-keyd files (--no-system)."
    elif [ -t 0 ]; then
        read -r -p "Remove system-wide loq-keyd, loq-keyd.service, and 70-loq-rgb.rules using sudo? [y/N] " reply
        case "${reply:-N}" in
            [Yy]|[Yy][Ee][Ss])
                remove_system_components
                ;;
            *)
                echo "==> Kept system-wide udev/loq-keyd files."
                ;;
        esac
    else
        echo "==> Non-interactive shell detected; keeping system-wide udev/loq-keyd files."
        echo "    Run './uninstall.sh --with-system' to remove them."
    fi
fi

echo ""
echo "Uninstall complete."
