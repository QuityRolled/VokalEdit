<div align="center">

# VokalEdit

Cross-platform singing-voice editor — SynthV-like workflow, built in Rust with egui.

[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Windows](https://img.shields.io/badge/platform-Windows-0078D6.svg)](#download)
[![Linux](https://img.shields.io/badge/platform-Linux-FCC624.svg)](#download)
[![Rust](https://img.shields.io/badge/rust-1.99.0-orange.svg)](rust-toolchain.toml)
[![Build](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml/badge.svg)](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml)

[Download](https://github.com/QuityRolled/VokalEdit/releases) · [Changelog](CHANGELOG.md) · [Build from source](#build-from-source) · [Based on RynthVX](https://github.com/ItsPoofy/rynthvx)

</div>

## What it is

VokalEdit is a singing-voice editor. It edits the notes, lyrics and pitch of vocal synth projects. It runs on Windows and Linux. It is built on RynthVX's Rust synthesis engine (MIT).

## Download

The app comes from GitHub Releases only: [github.com/QuityRolled/VokalEdit/releases](https://github.com/QuityRolled/VokalEdit/releases). Changes for each version are in [CHANGELOG.md](CHANGELOG.md).

Each release is tagged `v0.1.<run_number>` and is built by CI on every green `master`. A release has two files:

| Platform | File | Notes |
| --- | --- | --- |
| Windows x64 | `VokalEdit-win-x64.zip` | Unpack the whole zip and run `vokaledit.exe`. Keep `std-resources` next to the exe. Needs a DirectX 12 GPU. |
| Linux x64 | `VokalEdit-linux-x64.tar.gz` | Unpack and run `./vokaledit`. Keep `std-resources` next to the binary. Needs Vulkan or OpenGL, an ALSA device and an XDG portal backend. |

There is no bare exe download. Everything the app needs is inside the zip or the tar.gz. The packages come from the cloud build, so you do not need Rust or Visual Studio to run VokalEdit.

## You supply the voices

Voice banks, models and phoneme data are **not bundled** and are **not in this repository**.

You point VokalEdit at them in **Settings → Resources** (or in the first-run wizard). You can keep resources where they already are and add those folders, or copy them into the managed library. The managed library lives in the resource folder:

- `Library/Voices` — voice banks
- `Library/Instruments` — instrument libraries and room packs
- `Library/Phonemes` — phoneme data

Some features also need external model files that are not part of the repo, for example `audio2score.dnni` and `audio2score-b.bin` for audio-to-score. Put them next to the app, or use an installed SynthV Studio that already has them. Automatic detection of other singing apps works on Windows only. On Linux, add the folders by hand.

## Features

- Note, lyric and pitch editing on a piano roll, with expression curves.
- Voice bank library, with folder scan and managed copies.
- Resource and model management in Settings.
- Themes and appearance settings.
- GPU compute for the synthesis engine: dense (affine) layers, 1D convolution, transposed convolution and GRU cells, with CPU fallback.
- VST3 and ARA plugin crates from upstream, for Windows only. They are not part of the release packages.
- Translations through `assets/locales`.

## Architecture

VokalEdit is a Rust workspace.

- The desktop UI uses egui and eframe (with wgpu).
- The synthesis engine lives in the internal crates (`rynthvx` lib target, `librnni`, native R1/R2/R3 components).
- `crates/` holds the Windows-only VST3 and ARA2 plugin crates.

The default build is the root `vokaledit` package. It does not build the plugin crates.

### GPU synthesis

The synthesis engine runs dense (affine) layers, 1D convolution, transposed convolution, GRU cells, elementwise activations (relu, leaky relu, sigmoid, silu, tanh), embedding gather, layer norm, RMS norm, channel affine, average pooling, softmax and attention as wgpu compute shaders (`src/synthesis/gpu.rs`, `src/synthesis/gpu/*.wgsl`) on the adapter chosen in **Settings → General → Compute Device** on Windows and Linux:

- **Automatic** — the best available GPU adapter, else the CPU.
- **CPU only** — the CPU path only.
- **A specific adapter** — that adapter, with fallback to the CPU path if it cannot be opened.

The GEMM shader uses tiled shared memory. Buffers and packed weights are cached and reused across a render. A whole GRU sequence runs in one GPU dispatch and reads its hidden state and output back with one sync.

Runs of stateless layers inside a model (affine, elementwise, embedding, normalization, channel affine) execute as a **device-resident chain**: the input goes to VRAM once, every intermediate tensor stays on the GPU, and only the final tensor is read back. Stateful or dynamic layers (GRU, convolution, composites, attention) split the chain and use the regular per-layer path. A shader the GPU rejects is skipped and the CPU path runs instead.

Small layers stay on the CPU. Noise generation, excitation, filterbanks and postfilter still run on the CPU. The CPU path is the reference and the fallback. Settings and About show the backend the engine is actually using.

To print GPU/CPU op counts and stage timings to stderr, set `VOKALEDIT_SYNTH_LOG=1` before starting the app. The log is not shown in the UI.

To measure speed across releases, run the built-in benchmark (it needs no voice model):

```sh
cargo run --release --locked --bin rynthvx-synth -- bench --runs 3
```

It prints JSON with a fixed short synthesis graph in three modes (`cpu`, `hybrid_gpu`, `device_chain`), plus standalone timings for attention, embedding, pooling and softmax, with GPU and CPU milliseconds per operator. CI runs this benchmark on Linux in every build.

## Build from source

You need Rust 1.99.0, as set in `rust-toolchain.toml`.

**Windows** — needs the MSVC build tools, the Windows SDK and a DirectX 12 GPU:

```powershell
cargo build --release --locked
target\release\vokaledit.exe
```

**Linux** — install the same system packages CI installs, plus the runtime libraries:

```sh
sudo apt install build-essential pkg-config libasound2-dev libwayland-dev libxkbcommon-dev \
  libvulkan1 libegl1 libgl1 xdg-desktop-portal xdg-desktop-portal-gtk \
  fontconfig fonts-noto-cjk
cargo build --release --locked
./target/release/vokaledit
```

The build also produces `std-resources`. Keep it next to the binary when you copy the app.

To run the tests:

```sh
cargo test --release --locked
```

Everything is verified in GitHub Actions (`.github/workflows/build.yml`) on Windows and Linux. You do not need a local Rust toolchain to get a build: take the zip or tar.gz from Releases.

## Screenshots

Screenshots are coming.

<!-- screenshot: main window -->

<!-- screenshot: settings and resources -->

<!-- screenshot: first-run wizard -->

## Commit messages and changelog

Release sections are generated by `ci/changelog.rs` from the commits since the previous `v*` tag. The release job writes the same text to `CHANGELOG.md` and to the GitHub release body. Do not edit `CHANGELOG.md` for a release by hand.

- Keep the commit subject in English. Use a conventional prefix: `feat:` (Added), `fix:` (Fixed), `perf:` (Performance), and `chore:`, `docs:`, `refactor:`, `test:`, `ci:` or `build:` (Changed). Subjects without a prefix go under Other.
- Add the Turkish one-liner as a `TR:` trailer in the commit body:

  ```text
  feat(transport): add Return to Start on Stop toggle

  TR: Durdururken başa dön anahtarı eklendi
  ```

- If a commit has no `TR:` trailer, the generator puts the English line in the Turkish part and prints a warning with the commit list.
- Merges and the CI release commits (`Update CHANGELOG for ...`) are skipped.
- A `[no-release]` push does not run the release job and does not change `CHANGELOG.md`.
- Dry run on your machine: `rustc --edition 2021 -O ci/changelog.rs -o /tmp/vokaledit-changelog && /tmp/vokaledit-changelog --tag v0.1.78 --dry-run --repo .`

## Licence

VokalEdit is released under the MIT license. See [LICENSE](LICENSE).

VokalEdit is a fork of RynthVX (https://github.com/ItsPoofy/rynthvx). See [NOTICE](NOTICE) for the original copyright.
