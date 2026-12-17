#!/usr/bin/env bash
set -euo pipefail

mkdir -p dist
adb install -r dist/VokalEdit-android-debug.apk
adb logcat -c
adb shell am start -W -n com.quityrolled.vokaledit/android.app.NativeActivity
sleep 20

adb logcat -d > dist/emulator-logcat.txt
adb shell dumpsys activity activities > dist/emulator-activities.txt
adb exec-out screencap -p > dist/emulator-screen.png || true

grep -iE 'VokalEdit|RustStdoutStderr|Fatal signal|FATAL EXCEPTION|AndroidRuntime|panic|DEBUG|wgpu|vulkan|libr1' dist/emulator-logcat.txt | tail -150 || true
echo "=== resumed activity ==="
grep -iE 'mResumedActivity|topResumedActivity' dist/emulator-activities.txt | head -5 || true

if grep -q 'panicked at' dist/emulator-logcat.txt; then
  echo "App panicked"
  exit 1
fi
if ! grep -q 'mResumedActivity.*com.quityrolled.vokaledit' dist/emulator-activities.txt; then
  echo "App is not the resumed activity"
  exit 1
fi
echo "VokalEdit launched and is resumed"
