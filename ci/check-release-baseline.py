#!/usr/bin/env python3
"""Guards release builds against a static AVX2-only ONNX Runtime.

v0.1.86 enabled `ort` with its prebuilt `download-binaries`, which statically
linked pyke.io's x86-64-v3 ONNX Runtime into vokaledit.exe. MSVC CRT initializers
ran AVX2/FMA/BMI2 instructions before main(), so Windows on Ivy Bridge crashed
with 0xc000001d at launch.

This check fails if Cargo.toml asks for the static prebuilt again, if the built
executable contains the statically linked C++ ONNX Runtime symbols, or if the
separately loaded shared library is missing from dist/ort.
"""

from __future__ import annotations

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent

# Mangled C++ symbols and source paths from the static ONNX Runtime archive.
# The dynamic Rust loader only knows the C API, so these must not be in the app.
STATIC_ORT_MARKERS = (b"onnxruntime@@", b"ort-artifacts")


def fail(message: str) -> None:
    print(f"release baseline check failed: {message}", file=sys.stderr)
    raise SystemExit(1)


def check_manifest() -> None:
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    ort_line = next(
        (line for line in manifest.splitlines() if line.strip().startswith("ort = ")),
        None,
    )
    if ort_line is None:
        fail("Cargo.toml has no ort dependency line")
    if "load-dynamic" not in ort_line:
        fail("ort must enable load-dynamic so the library is loaded only by the GAME engine")
    if "download-binaries" in ort_line or "copy-dylibs" in ort_line:
        fail("ort must not enable download-binaries/copy-dylibs (static AVX2 ONNX Runtime)")


def main() -> None:
    check_manifest()
    target = ROOT / "target" / "release"
    windows = (target / "vokaledit.exe").is_file() or sys.platform == "win32"
    if windows:
        executable = target / "vokaledit.exe"
        runtime = ROOT / "dist" / "ort" / "onnxruntime.dll"
        runtime_min_bytes = 5_000_000
    else:
        executable = target / "vokaledit"
        runtime = ROOT / "dist" / "ort" / "libonnxruntime.so.1.31.0"
        runtime_min_bytes = 5_000_000

    if not executable.is_file():
        fail(f"built executable is missing: {executable}")
    data = executable.read_bytes()
    for marker in STATIC_ORT_MARKERS:
        count = data.count(marker)
        if count:
            fail(
                f"{executable.name} contains {count} static ONNX Runtime marker(s) "
                f"{marker!r}; the binary would run AVX2 code before main()"
            )
    if not runtime.is_file():
        fail(f"ONNX Runtime shared library is missing: {runtime}")
    size = runtime.stat().st_size
    if size < runtime_min_bytes:
        fail(f"ONNX Runtime shared library looks incomplete: {runtime} ({size} bytes)")
    print(
        f"release baseline check passed: {executable.name} has no static ONNX Runtime; "
        f"{runtime.name} is shipped separately ({size} bytes)"
    )


if __name__ == "__main__":
    main()
