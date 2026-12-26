<div align="center">

<img src="assets/branding/vokaledit-banner.svg" alt="VokalEdit" width="420">

# VokalEdit

**A singing-voice editor for Windows and Linux — SynthV-style workflow on a native Rust engine.**

[![Release](https://img.shields.io/github/v/release/QuityRolled/VokalEdit?label=release&color=FF7AB6&style=flat-square)](https://github.com/QuityRolled/VokalEdit/releases)
[![Licence](https://img.shields.io/badge/licence-MIT-1A2033?style=flat-square)](LICENSE)
[![Build](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml/badge.svg)](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20x64%20%7C%20Linux%20x64-FF9F5A?style=flat-square)](#download)
[![Rust](https://img.shields.io/badge/rust-1.99.0-orange?style=flat-square)](rust-toolchain.toml)
[![Türkçe](https://img.shields.io/badge/README-T%C3%BCrk%C3%A7e-FF7AB6?style=flat-square)](README.tr.md)

[Download](#download) · [Features](#features) · [Changelog](CHANGELOG.md)

</div>

## What is VokalEdit?

VokalEdit is a singing-voice editor for vocal synth projects. It edits notes, lyrics, pitch and expression curves on a piano roll, manages voicebanks and resources, and renders vocals on a native Rust synthesis engine. It is a fork of [RynthVX](https://github.com/ItsPoofy/rynthvx) with its own workflow, Turkish language support and rendering improvements.

Runs on **Windows x64** and **Linux x64**. No Dreamtonics Studio, Rust or Visual Studio installation is needed to use the release packages.

## Features

### Editing and workflow

- **Piano roll editing** for notes, lyrics, pitch and expression curves, with an arrangement view for tracks and sections.
- **Separate snap settings** for arrangement edits and the piano roll, so each view snaps on its own grid.
- **Split Note** at the playhead, with a shortcut, to cut a note and its pitch curves without losing properties.
- **Sharp and round note shapes** with adjustable corner sharpness or roundness and optional note borders.
- **Return to Start on Stop** toggle in the transport bar. It is off by default: stop leaves the playhead in place and play resumes from there. Turn it on to return to the start on stop.
- **Extract Notes** from audio with a **Detail** slider (0–100) to control how finely same-pitch syllables are split, plus **TIFA + GAME** transcription in the experimental settings.
- **Drag and drop audio** (WAV, MP3, FLAC, OGG, AIFF) onto the arrangement as an instrumental track.
- **Undo history**, contextual shortcuts, status bar toggles, themes and appearance settings.
- **UTAU `.ust` export** and project import for native projects, SynthV, UTAU, MusicXML, MIDI and other supported formats.

### Voices and languages

- **Turkish phonemization** with real Turkish lyrics, Turkish syllable splitting, the bundled `TurkceTamlar.json` dictionary and context-aware pronunciation rules for schwa, yumuşak ğ, k/g, voicing, ulama and open/closed e.
- **Per-note automatic language selection** for Turkish vocals, so a Turkish lyric can follow the voicebank's supported languages without manual phoneme entry.
- **Install voicebanks without Dreamtonics Studio**: `.svpk`, `.sfpk`, `.sfpks`, `.zip` packages and extracted voicebank folders.
- **Voice library** with folder scan, managed copies, separate NOFS revision identities and shared pitch model discovery.
- **R1, R2 and R3 engines**, including R2 AI Flat banks, Flat singers under library categories and shared phoneme tables.
- **Pronunciation and phoneme editing** with dictionaries, manual phonemes, X-SAMPA overrides, voice presets and tuning controls.
- **Growl controls** and other experimental voice controls, with per-track or inherited settings.

### Synthesis and performance

- **Native Rust synthesis engine** with GPU compute for dense layers, 1D convolution, transposed convolution, GRU cells and attention.
- **Device-resident layer chains** keep intermediate tensors on the GPU. A rejected shader falls back to the CPU path.
- **Compute device selection** in **Settings → General → Compute Device**: Automatic, CPU only, or a specific adapter.
- **Neural Engine Tuner** benchmark with GPU and CPU timings per operator, plus a built-in synthesis benchmark for releases.
- **Noise generation, excitation, filterbanks and postfilter** stay on the CPU as the reference path.

### Interface

- **SynthV Studio-style layout** with a compact transport bar, piano roll, arrangement view and track controls.
- **Translations** through `assets/locales`, with a Turkish interface translation file.
- **About dialog** with the VokalEdit banner, version pill and engine status.

## Download

Get the latest build from **[GitHub Releases](https://github.com/QuityRolled/VokalEdit/releases/latest)**.

| Platform | File | How to run | Requirements |
| --- | --- | --- | --- |
| Windows x64 | `VokalEdit-win-x64.zip` | Unpack the whole zip and run `vokaledit.exe`. Keep `std-resources` next to the exe. | DirectX 12 GPU |
| Linux x64 | `VokalEdit-linux-x64.tar.gz` | Unpack and run `./vokaledit`. Keep `std-resources` next to the binary. | Vulkan or OpenGL, ALSA device, XDG portal backend |

Each release is tagged `v0.1.<run_number>` and is built by CI on every green `master`. There is no bare exe download: everything the app needs is inside the zip or the tar.gz. The packages come from the cloud build, so you do not need Rust or Visual Studio locally.

## You supply the voices

Voicebanks, models and phoneme data are **not bundled** and **are not in this repository**.

Point VokalEdit at them in **Settings → Resources** or in the first-run wizard. You can add folders where resources already are, or copy them into the managed library:

- `Library/Voices` — voicebanks
- `Library/Instruments` — instrument libraries and room packs
- `Library/Phonemes` — phoneme data

Some features also need external model files that are not part of the repo, for example `audio2score.dnni` and `audio2score-b.bin` for audio-to-score. Put them next to the app, or use an installed SynthV Studio that already has them. Automatic detection of other singing apps works on Windows only. On Linux, add the folders by hand.

## Screenshots

Screenshots are coming.

<!-- screenshot: main window -->

<!-- screenshot: settings and resources -->

<!-- screenshot: first-run wizard -->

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

## Architecture

VokalEdit is a Rust workspace.

- The desktop UI uses egui and eframe with wgpu.
- The synthesis engine lives in the internal crates (`rynthvx` lib target, `librnni`, native R1/R2/R3 components).
- `crates/` holds the Windows-only VST3 and ARA2 plugin crates. The default build is the root `vokaledit` package and does not build the plugin crates.

### GPU synthesis

The engine runs dense (affine) layers, 1D convolution, transposed convolution, GRU cells, elementwise activations (relu, leaky relu, sigmoid, silu, tanh), embedding gather, layer norm, RMS norm, channel affine, average pooling, softmax and attention as wgpu compute shaders (`src/synthesis/gpu.rs`, `src/synthesis/gpu/*.wgsl`) on the adapter chosen in **Settings → General → Compute Device** on Windows and Linux:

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

## Changelog and release notes

Every release carries **bilingual notes, English first and then Türkçe**. The same version section is written to [CHANGELOG.md](CHANGELOG.md) and to the GitHub release body by `ci/changelog.rs`, generated from the commits since the previous `v*` tag. Do not edit `CHANGELOG.md` for a release by hand. See [Releases](https://github.com/QuityRolled/VokalEdit/releases) for the published notes.

### Commit messages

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

## Credits and licence

VokalEdit is released under the [MIT licence](LICENSE). See [NOTICE](NOTICE) for the original copyright.

VokalEdit is a fork of [RynthVX](https://github.com/ItsPoofy/rynthvx) (MIT). Thanks to the RynthVX project and its contributors for the synthesis engine, UI foundation and plugin work.
