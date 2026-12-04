#!/bin/bash
# Installs the APK on a running emulator and checks the basics, with screenshots:
#   1. without folder access, the app shows its "Allow access" screen, and doesn't crash
# The checks that the app writes to the notes folder and saves shares come back with
# the folder picker (plan milestones M2, M3 and M7): since M0 the app no longer asks
# for "All files access", so it can't reach Documents/Shadow until then.
# Usage: android-smoke.sh path/to/app.apk screenshots-dir
set -u
apk="$1"
shots="$2"
pkg=app.shadow.notepad
mkdir -p "$shots"
failed=0

shot() {
  adb exec-out screencap -p > "$shots/$1.png"
  # What is on screen, as text (the WebView's page is in it too), for the log.
  # (It can't while something on screen is animating; then the list is empty.)
  adb shell rm -f /sdcard/ui.xml
  timeout 20 adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 && adb exec-out cat /sdcard/ui.xml > "$shots/$1.xml"
  echo "-- on screen ($1):"
  grep -oE '(text|content-desc)="[^"]+"' "$shots/$1.xml" 2>/dev/null | sed -E 's/^[a-z-]+="(.*)"$/   \1/' | head -n 40
}
fail() { echo "::error::$1"; failed=1; }

adb wait-for-device
adb shell settings put global window_animation_scale 0
adb logcat -c
adb install -r "$apk" || { echo "::error::install failed"; exit 1; }

echo "== 1. First start, no folder access yet"
adb shell am start -W -n "$pkg/.AccessActivity"
sleep 6
shot 1-access-screen
adb shell dumpsys activity activities | grep -q "OnboardActivity" || fail "the access screen did not show"

adb logcat -d > "$shots/logcat.txt"
if grep -E "FATAL EXCEPTION|UnsatisfiedLinkError" -A20 "$shots/logcat.txt" | grep -q "$pkg"; then
  grep -E "FATAL EXCEPTION|UnsatisfiedLinkError" -A20 "$shots/logcat.txt"
  fail "the app crashed (see logcat.txt)"
fi
grep -iE "shadow|tauri|RustStdoutStderr" "$shots/logcat.txt" | tail -n 80

# Small copies of the screenshots in the log, for reading them without downloading.
if command -v convert > /dev/null || command -v magick > /dev/null; then
  im=$(command -v magick || command -v convert)
  for f in "$shots"/*.png; do
    echo "-- screenshot $(basename "$f") (jpeg, base64):"
    "$im" "$f" -resize 270x -quality 60 jpg:- | base64 -w 0; echo
  done
fi

exit $failed
