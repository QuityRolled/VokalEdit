# RynthVX & RinstX

<p align="center">
  <img src="assets/branding/app-icon.png" alt="RynthVX icon" width="96" height="96">
</p>

A singing voice and instrument synthesis engine built with Rust and egui.

## Build and run

Requires Rust 1.99.0, as specified in `rust-toolchain.toml`.

### Windows

Requires MSVC, the Windows SDK, and a graphics card that supports DirectX 12.

```powershell
cargo run --release
```

### Linux

Supports X11 and Wayland, using Vulkan or OpenGL. Example build commands for Ubuntu 24.04:

```sh
sudo apt install build-essential pkg-config libasound2-dev libwayland-dev libxkbcommon-dev \
  fontconfig fonts-noto-cjk libvulkan1 libegl1 libgl1 xdg-desktop-portal xdg-desktop-portal-gtk
cargo build --release --locked --bins
./target/release/rynthvx
```

Requires working graphics drivers, an ALSA audio device, and the XDG portal backend for your desktop environment. On KDE, use `xdg-desktop-portal-kde`.

### macOS

Requires Xcode Command Line Tools and a Mac that supports Metal. Before the first build, install the command line tools:

```sh
xcode-select --install
```

Then build and run from the project directory:

```sh
cargo build --release --locked --bins
./target/release/rynthvx
```

## Resources and configuration

On first use, select your voicebank, instrument, and pronunciation dictionary directories in Settings. Resource paths are not detected automatically. Voicebanks, instrument sound libraries, and dictionaries are not bundled.

| Type | Windows | Linux | macOS |
| --- | --- | --- | --- |
| R1 STD | Supported | Supported | Supported |
| R2 STD | Supported | Supported | Supported |
| R2 AI | Supported | Supported | Supported |
| R2 AI Flat | Supported | Supported | Supported |
| R3 AI | Supported | Supported | Supported |
| R3 AI 2 | Supported | Supported | Supported |
| Inst | Supported | Supported | Supported |

Configuration directory:

- Windows: `%LOCALAPPDATA%/RynthV`
- Linux: `$XDG_CONFIG_HOME/RynthV`, or `$HOME/.config/RynthV` if `XDG_CONFIG_HOME` is not set
- macOS: `~/Library/Application Support/RynthV`

For command line synthesis and diagnostic tool usage, run:

```sh
cargo run --release --locked --bin rynthvx-synth -- --help
```
