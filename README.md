# mykvm

A lightweight, cross-platform software KVM companion for **macOS (Apple Silicon)** and **Windows** that automatically switches monitor video inputs via **DDC/CI** when a configured USB device connects (such as a peripheral behind a hardware USB switcher like a UGREEN USB switch).

## How It Works

Each machine connected to your USB switcher runs `mykvm` independently as a background service:

1. You press the button on your hardware USB switcher.
2. The switched USB peripheral (e.g., speakers, keyboard, mouse, or hub) connects to the active machine.
3. `mykvm` on that machine receives the OS-level USB attach notification for the configured device (matched by VID/PID, with optional product/serial filtering).
4. `mykvm` sends a DDC/CI input-switch command (VCP `0x60`) to your monitor to switch to that machine's video input.

No network communication between machines is required.

## Project Goals (v1)

- **Event-driven USB detection**: Listen for native OS USB attach events on macOS (Apple Silicon) and Windows with minimal CPU/battery overhead.
- **Configurable trigger device**: Match any user-configured USB peripheral (e.g., Logitech speakers connected through a UGREEN USB switch) via a simple TOML config file so hardware changes require only a quick config edit.
- **Debounce & retry handling**: Ignore rapid attach/detach flaps and retry DDC/CI writes if the monitor is waking from sleep or momentarily busy.
- **Native DDC/CI input switching**:
  - **macOS (Apple Silicon)**: Native IOKit / `IOAVService` DDC/CI writes.
  - **Windows**: Native Win32 `dxva2` (`SetVCPFeature`) DDC/CI writes.
- **Helpful CLI for discovery & setup**:
  - List connected USB devices (VID, PID, manufacturer, product name).
  - List connected displays and test/switch DDC/CI inputs manually to discover monitor-specific VCP `0x60` input values.
  - Run in foreground with verbose logs for troubleshooting.
- **Background service integration**: Run automatically at login (`launchd` LaunchAgent on macOS, Startup / Scheduled Task on Windows).

## Non-Goals (v1)

- No GUI, menu bar, or system tray app (may be added later on top of the core daemon).
- No network-based switching or machine-to-machine sync.
- No switch-on-disconnect triggers.
- No Intel macOS or Linux support in v1 (though platform code is isolated behind clean traits for future extensibility).
- No keyboard/mouse input forwarding (handled by the hardware USB switcher).

## Tech Stack

- **Rust**: Single, small, zero-dependency native binary for both macOS (`aarch64-apple-darwin`) and Windows (`x86_64-pc-windows-msvc` / `aarch64-pc-windows-msvc`).

## Quick Start

### Build

```bash
cargo build --release
```

The binary will be at `target/release/mykvm` (macOS) or `target\release\mykvm.exe` (Windows).

### 1. Discover your USB trigger device and display input

```bash
# Find your USB peripheral's VID:PID (e.g. Logitech speakers behind a UGREEN switch)
mykvm list-usb

# Inspect DDC/CI displays and the current input code for this machine
mykvm list-displays

# Test switching inputs manually (e.g. HDMI-2 = 0x12, DisplayPort-1 = 0x0f, USB-C = 0x1b)
mykvm switch --input 0x12
```

### 2. Create and edit your config

```bash
mykvm init
```

Edit the generated `config.toml` with the `vendor_id` / `product_id` from `mykvm list-usb` and the `input_source` for this machine.

### 3. Test in the foreground, then install as a background service

```bash
# Run in foreground with verbose logs while toggling your USB switcher
mykvm watch -v

# Install as a login background service (LaunchAgent on macOS, Scheduled Task on Windows)
mykvm service install
mykvm service status
```
