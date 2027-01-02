<div align="center">

<img src="assets/branding/vokaledit-banner.png" alt="VokalEdit" width="420">

<img src="docs/assets/ve-256.png" alt="VokalEdit logo" width="96" height="96">

# VokalEdit

© 2027-2028 QuityRolled

**Independent open-source vocal synth editor — Windows and Linux, written in Rust with egui.**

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

VokalEdit is an independent vocal synth editor. It is a free, open-source app for people who tune and render singing voices. You work with lyrics, notes, pitch and expression in one editor window, and the app renders the audio with its own Rust engine. It runs on Windows x64 and Linux x64, works fully offline, and needs no account, cloud or telemetry. The source is open under the MIT licence.

## Features

### Editing

- A piano roll, an arrangement view and track controls in one window, modelled on the workflow of modern singing synthesizers.
- Split notes at the playhead, choose sharp or round note shapes, and adjust corner strength or note borders.
- Separate snap grids for the arrangement and the piano roll, so each view keeps its own timing grid.
- Take notes from audio with the AI note extraction bridge, and drop WAV, MP3, FLAC, OGG or AIFF files onto the arrangement as backing audio.
- Edit pitch, vibrato, growl, tuning, note timing and time stretch directly in the editor.
- Undo history, shortcuts, themes and appearance settings.

### Voices

- Full UTAU voicebank support: start from a bank folder, and VokalEdit detects CV, VCV and CVVC banks.
- Built-in `oto.ini` editor, with VCV and CVVC alias mapping to keep recordings aligned.
- Import and export UTAU sequence files (`.ust`) in UTF-8 or Shift-JIS, including pitch bend data.
- UTAU flags: `g`, `B`, `Y`, `H` and `h` are read and applied.
- Voicebank scan checks a bank for missing files and bad entries, and the diagnostics panel shows the results in plain language.
- Install voicebanks without extra tools: `.svpk`, `.sfpk`, `.sfpks`, `.zip` archives and unpacked voicebank folders.
- Download voicebanks and models from the internet inside the app.
- R1, R2, R3 and Flat banks share one library, with pronunciation dictionaries, manual phonemes, presets and growl controls.
- Turkish phoneme mapping on English and Japanese banks, active only when Turkish is selected.
- Full English and Turkish interface.

### Synthesis

- GPU synthesis through Vulkan and WGSL on Linux and DirectML on Windows, plus a CPU path.
- If a GPU shader is rejected, the engine falls back to its CPU path. You can choose the compute device in settings.
- Parallel rendering uses several voice groups at the same time, and a render cache reuses work that did not change.
- Neural Engine Tuner measures real synthesis stages on the current PC and helps choose a fast backend, thread count and tile profile.
- Background rendering keeps audio and editing responsive while a job runs.
- Set `VOKALEDIT_RENDER_PROFILE=1` to log render stage timings (model load, acoustic inference, vocoder, post-process, file write) to stderr. The log stays silent by default.
- Discord Rich Presence (RPC) integration.

### Projects and tools

- Open Synthesizer V (`.svp`), UTAU (`.ust`), VOCALOID, VoiSona and other common formats. Native Rust converters do the work; no Node.js installation is needed.
- Export active tracks to UTAU `.ust` or USTX.
- Import and export UTS (`.uts`) projects.
- The voicebank installer handles packages, bundles and folders in one place.
- VokalEdit has its own updater. It reads GitHub Releases and the checksum file, and asks before it downloads or installs an update.

## Download

Get builds from [GitHub Releases](https://github.com/QuityRolled/VokalEdit/releases/latest). Each release provides both desktop packages:

| Platform | Package | Start |
| --- | --- | --- |
| Windows x64 (main) | `VokalEdit-win-x64.zip` | Unpack the zip and run `vokaledit.exe`. Keep `std-resources` next to the exe. |
| Linux x64 | `VokalEdit-linux-x64.tar.gz` | Unpack the archive and run `./vokaledit`. Keep `std-resources` next to the app. |

All required files are inside the archive. You do not need to install Rust or Visual Studio. Voicebanks, models and phoneme data are not included.

## First steps

1. Download the archive for your system from Releases and unpack it.
2. Add a voicebank: give the installer a `.svpk`, `.sfpk`, `.sfpks`, `.zip` or an unpacked voicebank folder, point the UTAU bank scanner at an `oto.ini` folder, or add a library folder in settings. Voicebank and model downloads also work inside the app.
3. Open a project (for example a Synthesizer V `.svp` or UTAU `.ust` file), pick a voice, then render or play.

## Contributing and licence

Bug reports, fixes, translations and feature ideas are welcome through issues and pull requests. Keep changes focused and try the build before you open a pull request. Keep English and Turkish text in sync.

VokalEdit is released under the MIT licence; see LICENSE and NOTICE for details. The optional OpenUtau-derived UTAU renderer is based on OpenUtau (MIT), Copyright (c) 2014 StAkira; see NOTICE for the full notice.

VokalEdit is a fork of the original RynthVX project. Many thanks to ItsPoofy and the RynthVX contributors for the foundation. The RynthVX fork notice and the NOTICE file stay part of this repository.

© 2027-2028 QuityRolled
