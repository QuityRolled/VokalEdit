# VokalEdit

<p align="center">
  <img src="assets/branding/vokaledit-icon.png" alt="VokalEdit icon" width="96" height="96">
</p>

VokalEdit is a cross-platform singing-voice editor in the style of Synthesizer V Studio. It edits notes and lyrics on a piano roll, draws pitch and expression curves, and renders singing with your own voice banks. It is written in Rust with egui and builds on Windows and Linux.

VokalEdit is a fork of [RynthVX](https://github.com/ItsPoofy/rynthvx), which is MIT licensed. See [NOTICE](NOTICE) and [LICENSE](LICENSE).

[Releases](https://github.com/QuityRolled/VokalEdit/releases) · [Setup guide](#resources-and-configuration) · [Build guide](#build-and-run) · [中文指南](README.zh-CN.md) (upstream RynthVX text) · [Report an issue](https://github.com/QuityRolled/VokalEdit/issues)

## Get the app

Download the latest release from the [Releases page](https://github.com/QuityRolled/VokalEdit/releases). Releases are tagged `v0.1.<run_number>`, where the number is the GitHub Actions run that built them.

- **Windows x64:** `VokalEdit-win-x64.zip`. Unpack the zip and run `vokaledit.exe` from the folder. Keep `std-resources` next to the exe.
- **Linux x64:** `VokalEdit-linux-x64.tar.gz`. Unpack it and run `./vokaledit`. Keep `std-resources` next to the binary.

There is no installer and no separate exe download. Everything the app needs is in the zip or the tar.gz. Both packages come from the cloud build, so you do not need Rust or Visual Studio to run VokalEdit.

## Resources and configuration

**You must supply the resource files yourself.** Voice banks, instrument libraries, models, phoneme data and optional components are not bundled, and this repository never ships them.

On first start, a setup wizard helps you point VokalEdit at the software and resources already on your computer. You can also skip the wizard and configure resources later in **Settings → Resources**.

- **Use resources where they are:** keep your existing folders and add those locations to VokalEdit.
- **Copy into VokalEdit:** copy resources into the managed library so they stay available if you remove the original installation.
- **Add voices and instruments:** choose **+ Add Folder** under **Voices** or **Instruments**. Use **Rescan** after you change folder contents outside the app.
- **Install copies:** choose **Open Product Manager ↗** and drag bank packages or bank folders into it. For modern voice and instrument banks, drop the complete ID folder and keep the `<id>/<revision>/*.dnni` structure with its metadata.
- **Phoneme data:** under **Settings → Resources → Phoneme Data**, add the data folder or its installation folder. Different voice generations may need different phoneme data.
- **Room effects:** select your `.drirpack` file under **Settings → Resources → Instruments → Room Pack**.

Installation detection that scans for other singing apps is Windows-only. On Linux, add your resource folders manually in Settings.

### Supported resources

| Type | Windows | Linux | macOS |
| --- | --- | --- | --- |
| R1 STD | Supported | Supported | Supported |
| R2 STD | Supported | Supported | Supported |
| R2 AI | Supported | Supported | Supported |
| R2 AI Flat | Supported | Supported | Supported |
| R3 AI | Supported | Supported | Supported |
| R3 AI 2 | Supported | Supported | Supported |
| Inst | Supported | Supported | Supported |

### Configuration and library locations

Settings and resources use separate directories. Upstream folder names are kept so existing resource folders keep working:

| Platform | Settings | Resources and cache |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%/RynthVX` | `%LOCALAPPDATA%/RynthV` |
| Linux | `$XDG_CONFIG_HOME/RynthVX` | `$XDG_CONFIG_HOME/RynthV` |
| macOS | `~/Library/Application Support/RynthVX` | `~/Library/Application Support/RynthV` |

The managed library lives in `Library/Voices`, `Library/Instruments` and `Library/Phonemes` inside the resource directory.

## Build and run

You can build VokalEdit from source with Rust 1.99.0, as set in `rust-toolchain.toml`. Releases are built in GitHub Actions on Windows and Linux, so normal use needs no local toolchain.

### Windows

Needs the MSVC build tools, the Windows SDK and a GPU that supports DirectX 12.

```powershell
cargo build --release
target\release\vokaledit.exe
```

The build also produces `target\release\std-resources\r1\r1_llsm2.dll`. Keep the `std-resources` folder next to `vokaledit.exe` when you copy the app.

### Linux

Needs X11 or Wayland with Vulkan or OpenGL, an ALSA audio device and an XDG portal backend (for example `xdg-desktop-portal-gtk` on GNOME or `xdg-desktop-portal-kde` on KDE). On Ubuntu 24.04:

```sh
sudo apt install build-essential pkg-config libasound2-dev libwayland-dev libxkbcommon-dev \
  libvulkan1 libegl1 libgl1 xdg-desktop-portal xdg-desktop-portal-gtk \
  fontconfig fonts-noto-cjk
cargo build --release --locked
./target/release/vokaledit
```

Keep `target/release/std-resources` next to the `vokaledit` binary when you copy the app.

### Tests

```sh
cargo test --release --locked
```

### VST3 and ARA plugins

The upstream VST3 and ARA2 plugin crates are still in `crates/` and are Windows-only. They are not part of the default build or of the VokalEdit release packages. On Linux, `cargo build --workspace` stops at `rynthv_vst3_common`/`rynthv_plugin_vst3`/`rynthv_ara_vst3`; build the app with `cargo build --release --locked` (the default package) instead.

## Credits

VokalEdit is a fork of [RynthVX](https://github.com/ItsPoofy/rynthvx) by ItsPoofy, distributed under the MIT License. The upstream code builds on [rynthv](https://github.com/aosumi-rena/rynthv) by aoSumi and [rynthv](https://github.com/cubeww/rynthv) by cubeww. See [NOTICE](NOTICE) for the original copyright.
