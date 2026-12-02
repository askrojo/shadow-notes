#!/bin/bash
# Installs the APK on a running emulator and checks the basics, with screenshots:
#   1. without folder access, the app shows its "Allow access" screen
#   2. with it, the app opens and makes the Shadow folder in Documents
#   3. text shared from another app lands in a note in Inbox, once
# Usage: android-smoke.sh path/to/app.apk screenshots-dir
set -u
apk="$1"
shots="$2"
pkg=app.shadow.notepad
root=/sdcard/Documents/Shadow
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
alive() { adb shell pidof "$pkg" > /dev/null; }

adb wait-for-device
adb shell settings put global window_animation_scale 0
adb logcat -c
adb install -r "$apk" || { echo "::error::install failed"; exit 1; }

echo "== 1. First start, no folder access yet"
adb shell am start -W -n "$pkg/.AccessActivity"
sleep 6
shot 1-access-screen
adb shell dumpsys activity activities | grep -q "AccessActivity" || fail "the access screen did not show"

echo "== 2. Folder access granted"
adb shell appops set --uid "$pkg" MANAGE_EXTERNAL_STORAGE allow
adb shell am force-stop "$pkg"
adb shell am start -W -n "$pkg/.AccessActivity"
sleep 25
alive || fail "the app is not running after start"
adb shell dumpsys activity activities | grep -q "$pkg/.MainActivity" || fail "MainActivity did not open"
shot 2-app-open
# A blank WebView is one or two flat colours; the app's page has many more.
im=$(command -v magick || command -v convert || true)
if [ -n "$im" ]; then
  colours=$("$im" "$shots/2-app-open.png" -format %k info:)
  echo "colours on screen: $colours"
  [ "$colours" -gt 50 ] || fail "the app's page did not show (blank screen?)"
fi
adb shell ls -la "$root" || fail "no Shadow folder in Documents"
adb shell ls "$root/AGENTS.md" > /dev/null || fail "AGENTS.md was not written"

echo "== 3. Share text from another app"
adb shell "am start -W -n $pkg/.AccessActivity -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT 'Shared from the emulator test https://example.com/page' --es android.intent.extra.SUBJECT 'Example page'"
sleep 10
shot 3-after-share
adb shell ls -laR "$root/Inbox" || true
adb shell "grep -rl 'Shared from the emulator test' $root" || fail "the shared text was not saved to a note"

echo "== 4. Leave and come back: nothing saved twice, still running"
adb shell input keyevent KEYCODE_HOME
sleep 2
adb shell am start -W -n "$pkg/.AccessActivity"
sleep 5
shot 4-back-again
alive || fail "the app is not running after coming back"
n=$(adb shell "grep -rl 'Shared from the emulator test' $root | wc -l" | tr -d '\r ')
[ "$n" = "1" ] || fail "the shared text is in $n notes, expected 1"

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
