# Lenovo LOQ 24-Zone RGB Controller

A lightweight, high-performance Tauri desktop controller (Rust + Next.js) for managing 24 independent keyboard RGB zones on Lenovo LOQ laptops, supporting both **Linux** and **Windows**.

> **Note:** This Linux port was vibecoded with **Antigravity** on **Gemini 4 Hydrogen** — built by a 12th-grade student.

## Features

- **24 independent RGB zones** with direct USB HID control (`VID 0x048d`, `PID 0xc693`)
- **Low-latency animations** up to 60 FPS driven by a Rust backend
- **Sidebar preset selector & per-preset persistence** — switch effects via the scrollable left-side preset button list, with each preset's parameters saved locally across switches and restarts, plus a **Reset to Default** button per preset
- **System tray & XDG/Windows autostart** support
- **23+ lighting effects**, including:
  - Static Color, Still Gradient, Color Wheel, Chromatic Breath, Color Breath, Rainbow Breath, Rainbow Cycle, Rainbow Wave, Pulse Center, Horse Color, Horse Cycle, Ferrari RPM, Color Sweep, Aurora, Heat Wave, Color Scan, Sparkle, Ocean Wave, Horizon, Nebula, Silk
  - **Screen Ambiance** (DXGI on Windows; XDG Desktop Portal + GStreamer `gst-launch-1.0` on Linux/Wayland)
  - **Audio Reactive** (CPAL on Windows; PipeWire `pw-record` on Linux)
  - **Key Press Reactive** (global hook on Windows; sandboxed `loq-keyd` zone relay on Linux)
  - **CPU / Memory / GPU Status** (via `sysinfo` and `nvml-wrapper`)

### Preset & Parameter Controls

- **Sidebar Preset Selector**: Select effects directly from the scrollable left-side preset button panel (replacing the dropdown), with the active preset clearly highlighted and its parameter controls displayed on the right.
- **Per-Preset Parameter Persistence**: Custom parameter values (speeds, colors, sliders, etc.) are saved locally per preset across preset switches and app restarts, and automatically restored when you switch back or reopen the app.
- **Reset to Default**: Each preset's parameter panel includes a **Reset to Default** button that restores all parameters of the active preset to their default values and applies them immediately.

---

## Linux: One-Step Install & Launch

### Prerequisites

- **Build tools**: `node` (18+), `npm`, `cargo` (Rust toolchain), and standard Tauri/GTK system libraries (`webkit2gtk`, `libudev`, `pkg-config`, etc.)
- **Optional runtime tools**:
  - `pw-record` (PipeWire) — for Audio Reactive effects
  - `gst-launch-1.0` (GStreamer + `pipewiresrc`) — for Screen Ambiance on Wayland/Linux

### Install

From the repository root:

```bash
./install.sh
```

What `install.sh` does:
1. Checks build and runtime prerequisites (`node`, `npm`, `cargo`, `pw-record`, `gst-launch-1.0`).
2. Builds the Next.js frontend (`npm install && npm run build`).
3. Builds the Tauri backend (`cargo build --release --features custom-protocol`) and `linux/loq-keyd` (`cargo build --release`).
4. Installs the app binary to `~/.local/bin/loq-rgb-controller`, icon to `~/.local/share/icons/hicolor/128x128/apps/loq-rgb-controller.png`, and generates `~/.local/share/applications/loq-rgb-controller.desktop`.
5. Prompts (with `sudo`) to optionally install:
   - `/etc/udev/rules.d/70-loq-rgb.rules` — grants rootless USB HID access to the active desktop session via `uaccess` (no `input` group membership needed)
   - `/usr/local/bin/loq-keyd` & `/etc/systemd/system/loq-keyd.service` — sandboxed `DynamicUser=yes` daemon that relays only keyboard zone IDs over `/run/loq-rgb-keyd/zones.sock` for Key Press Reactive mode

> You can also pass `--with-system` or `--no-system` to `install.sh` for non-interactive setups.

### Launch

- **Application Menu**: Search for **LOQ 24-Zone RGB Controller** and click to launch.
- **Terminal**:
  ```bash
  ~/.local/bin/loq-rgb-controller
  ```

### Uninstall

```bash
./uninstall.sh
```

Pass `--with-system` to also remove `/usr/local/bin/loq-keyd`, `loq-keyd.service`, and `70-loq-rgb.rules`.

---

## Windows: Development & Packaging

### Prerequisites

- Node.js 18+ and `npm`
- Rust + `cargo` (`rustup`, MSVC toolchain)
- Visual Studio Build Tools ("Desktop development with C++" workload)

### Run in Development

```bash
npm install
npm run tauri -- dev
```

### Build Installer

```bash
npm run build
npm run tauri -- build
```

Installers (`.msi` / NSIS `.exe`) are generated under `src-tauri/target/release/bundle/`.

> **Windows Troubleshooting**:
> - If hardware isn't detected, try running as Administrator or check Device Manager for USB/HID permissions.
> - If effects don't apply, check **Windows Dynamic Lighting** and click **Take Control Now** in app settings. Lenovo Vantage / Legion software may occasionally reclaim control.

---

## Project Structure

```text
LOQ-24-zone-RGB-controller/
├── install.sh                  # Linux one-step build & user/system installer
├── uninstall.sh                # Linux uninstaller
├── src/                        # Next.js + React frontend (UI, components, previews)
├── src-tauri/                  # Tauri + Rust backend
│   ├── src/
│   │   ├── main.rs             # Tauri app entry, commands, tray, startup
│   │   ├── led_driver.rs       # USB HID protocol driver for 24-zone keyboard
│   │   ├── effect_runner.rs    # Real-time 60fps effect loop
│   │   ├── settings.rs         # Cross-platform settings (XDG on Linux, APPDATA on Windows)
│   │   ├── installer.rs        # Autostart integration (XDG .desktop on Linux, Task Scheduler on Windows)
│   │   └── presets/            # Lighting effect implementations
│   └── icons/                  # Application icons
└── linux/                      # Linux system integration assets
    ├── loq-keyd/               # Sandboxed keyboard zone-event relay daemon (Rust)
    ├── systemd/
    │   └── loq-keyd.service    # Systemd unit (DynamicUser=yes, SupplementaryGroups=input)
    └── udev/
        └── 70-loq-rgb.rules    # udev uaccess rules for 048d:c693 and 048d:89db
```

---

## Developer Quick Reference

- Frontend dev server only: `npm run dev`
- Lint frontend: `npm run lint`
- Build frontend static export (`out/`): `npm run build`
- Check Rust backend: `cd src-tauri && cargo fmt && cargo clippy`
- Build `loq-keyd`: `cd linux/loq-keyd && cargo build --release`

## License

See [LICENSE](LICENSE) for details.
