<div align="center">

<img src="assets/branding/vokaledit-banner.png" alt="VokalEdit" width="420">

# VokalEdit

**Open-source vocal synth project editor — Windows and Linux, written in Rust with egui.**

[![Release](https://img.shields.io/github/v/release/QuityRolled/VokalEdit?label=release&color=FF7AB6&style=flat-square)](https://github.com/QuityRolled/VokalEdit/releases)
[![Licence](https://img.shields.io/badge/licence-MIT-1A2033?style=flat-square)](LICENSE)
[![Build](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml/badge.svg)](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20x64%20%7C%20Linux%20x64-FF9F5A?style=flat-square)](#download)
[![Rust](https://img.shields.io/badge/rust-1.99.0-orange?style=flat-square)](rust-toolchain.toml)
[![Türkçe](https://img.shields.io/badge/README-T%C3%BCrk%C3%A7e-FF7AB6?style=flat-square)](README.tr.md)

[Download](#download) · [Features](#features) · [Changelog](CHANGELOG.md)

**Website:** [quityrolled.github.io/VokalEdit](https://quityrolled.github.io/VokalEdit/) · [Türkçe](https://quityrolled.github.io/VokalEdit/tr/)

</div>

## Overview

VokalEdit is a project editor for vocal synthesis. It gives lyrics, notes, pitch and expression a single editing surface, renders audio with its own Rust engine, and runs on Windows x64 and Linux x64. The source is open under the MIT licence.

## Features

### Editing

- A workspace modelled on Synthesizer V (1, 2 and Flat): piano roll, arrangement, track controls and transport in one window.
- Split notes at the playhead, show them as sharp or round notes, and adjust corner strength or note borders.
- Separate snap grids for the arrangement and the piano roll, so each view follows its own timing grid.
- Take notes from audio with audio2score, and drop WAV, MP3, FLAC, OGG or AIFF files onto the arrangement as backing audio.
- Undo history, shortcuts, themes and appearance settings.

### Voices

- Install voicebanks without Dreamtonics Studio: `.svpk`, `.sfpk`, `.sfpks`, `.zip` archives and unpacked voicebank folders.
- Download voicebanks and models from the internet inside the app.
- R1, R2, R3 and Flat banks share one library, with pronunciation dictionaries, manual phonemes, presets and growl controls.
- Interface translations, including Turkish.

### Synthesis

- GPU synthesis through Vulkan and WGSL, plus CPU synthesis.
- If a GPU shader is rejected, the engine falls back to its CPU path. You can choose the compute device in settings.
- Neural Engine Tuner measures real synthesis stages on the current PC and helps choose a fast backend, thread count and tile profile.
- Background rendering keeps audio and editing responsive while a job runs.
- Set `VOKALEDIT_RENDER_PROFILE=1` to log render stage timings (model load, acoustic inference, vocoder, post-process, file write) to stderr. The log stays silent by default.
- Discord Rich Presence (RPC) integration.

### Projects and tools

- Open Synthesizer V (`.svp`), UTAU (`.ust`), VOCALOID, VoiSona and other common formats. Conversion runs in Rust; no Node.js installation is needed.
- Export active tracks to UTAU `.ust`.
- The voicebank installer handles packages, bundles and folders in one place.

## Download

Get builds from [GitHub Releases](https://github.com/QuityRolled/VokalEdit/releases/latest). Each release provides both desktop packages:

| Platform | Package | Start |
| --- | --- | --- |
| Windows x64 (main) | `VokalEdit-win-x64.zip` | Unpack the zip and run `vokaledit.exe`. Keep `std-resources` next to the exe. |
| Linux x64 | `VokalEdit-linux-x64.tar.gz` | Unpack the archive and run `./vokaledit`. Keep `std-resources` next to the app. |

All required files are inside the archive. You do not need to install Rust or Visual Studio. Voicebanks, models and phoneme data are not included.

## First steps

1. Download the archive for your system from Releases and unpack it.
2. Install a voicebank: give the installer a `.svpk`, `.sfpk`, `.sfpks`, `.zip` or an unpacked voicebank folder, or add a library folder in settings. Voicebank and model downloads also work inside the app.
3. Open a project (for example a Synthesizer V `.svp` file), pick a voice, then render or play.

## Contributing and licence

Bug reports, fixes, translations and feature ideas are welcome through issues and pull requests. Keep changes focused and try the build before you open a pull request.

VokalEdit is released under the MIT licence; see LICENSE and NOTICE for details.

The project is based on the original RynthVX project. Many thanks to ItsPoofy and the RynthVX contributors for the foundation.
