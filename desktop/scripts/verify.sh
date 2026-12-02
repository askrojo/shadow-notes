#!/bin/bash
# Runs a milestone's "Done when" checks from the Android build plan.
#
#   scripts/verify.sh M0
#
# Each check prints PASS, FAIL or SKIP (SKIP: a tool or device it needs isn't here,
# so it did not run, which is not a pass). Logs, results.md and screenshots go to
# out/<M>/ at the repository root. Exits 0 only when every check passed.
#
# Needs: Rust and Node for the host checks; ANDROID_HOME (build-tools 35+,
# cmdline-tools) and NDK_HOME for the Android build; a device or emulator on adb
# for the device checks. In CI, .github/workflows/verify.yml provides all of it.
set -u
M="${1:?usage: verify.sh <milestone>, for example M0}"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
desk="$repo/desktop"
out="$repo/out/$M"
rm -rf "$out" && mkdir -p "$out"
pkg=app.shadow.notepad
# The release key in project files android-signing/ (its certificate, public).
release_cert="6E790CB0F4C04D6D3374585A4E495FCEDAA9CA5A86ECC9A708E11C6FEAAF63D4"
# The test build Rohit installed (v1.2.0) had versionCode 1002000.
test_build_version_code=1002000

results="$out/results.md"
echo "# $M checks ($(date -u +%Y-%m-%dT%H:%MZ), $(git -C "$repo" rev-parse --short HEAD 2>/dev/null))" > "$results"
echo >> "$results"
passed=0; failed=0; skipped=0
pass() { echo "PASS  $1"; echo "- PASS: $1" >> "$results"; passed=$((passed+1)); }
fail() { echo "FAIL  $1${2:+: $2}"; echo "- FAIL: $1${2:+ ($2)}" >> "$results"; failed=$((failed+1)); }
skip() { echo "SKIP  $1: $2"; echo "- SKIP: $1 ($2)" >> "$results"; skipped=$((skipped+1)); }
# run <name> <command...>: runs it, keeps its output in out/<M>/<name>.log.
run() { local n="$1"; shift; echo "== $n: $*"; "$@" > "$out/$n.log" 2>&1; local s=$?; tail -n 15 "$out/$n.log"; return $s; }

bt=""; [ -n "${ANDROID_HOME:-}" ] && bt=$(ls -d "$ANDROID_HOME"/build-tools/* 2>/dev/null | sort -V | tail -n 1)
apkanalyzer=$(ls -d "${ANDROID_HOME:-/nonexistent}"/cmdline-tools/*/bin/apkanalyzer 2>/dev/null | sort -V | tail -n 1)
device() { command -v adb > /dev/null && [ "$(adb get-state 2>/dev/null)" = "device" ]; }

m0() {
  # 1. Host tests.
  if run cargo-test bash -c "cd '$desk/src-tauri' && cargo test --workspace"; then pass "cargo test --workspace"; else fail "cargo test --workspace" "see cargo-test.log"; fi
  if run npm-test bash -c "cd '$desk' && npm test"; then pass "npm test"; else fail "npm test" "see npm-test.log"; fi

  # 2. The Android build, exactly as the plan states it.
  local apk=""
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ]; then
    skip "npm run tauri android build -- --apk --target aarch64" "no Android SDK/NDK here"
  else
    local mark="$out/.build-start"; touch "$mark"
    if run android-build bash -c "cd '$desk' && npm run tauri android build -- --apk --target aarch64"; then
      apk=$(find "$desk/src-tauri/gen/android/app/build/outputs/apk" -name '*.apk' -newer "$mark" | head -n 1)
      if [ -n "$apk" ]; then pass "npm run tauri android build -- --apk --target aarch64 ($(basename "$apk"), $(du -h "$apk" | cut -f1))"; cp "$apk" "$out/shadow-notes-aarch64.apk"
      else fail "npm run tauri android build -- --apk --target aarch64" "build said OK but no APK was written"; fi
    else
      fail "npm run tauri android build -- --apk --target aarch64" "see android-build.log"
    fi
  fi

  # 3. Signed with the kept release key.
  if [ -z "$apk" ] || [ -z "$bt" ]; then skip "apksigner certificate = release key" "no APK or build-tools"
  else
    "$bt/apksigner" verify --print-certs "$apk" > "$out/apksigner.log" 2>&1
    cat "$out/apksigner.log"
    got=$(grep -m1 -oE 'SHA-256 digest: [0-9a-fA-F]+' "$out/apksigner.log" | awk '{print toupper($3)}')
    if [ "$got" = "$release_cert" ]; then pass "apksigner certificate = release key (6E:79…63:D4)"
    else fail "apksigner certificate = release key" "got ${got:-no signature}; CI signs with the release key only when the 4 ANDROID_* secrets are set"; fi
  fi

  # 4. 16 KB page alignment.
  if [ -z "$apk" ] || [ -z "$bt" ]; then skip "zipalign -c -P 16 -v 4" "no APK or build-tools"
  elif "$bt/zipalign" -c -P 16 -v 4 "$apk" > "$out/zipalign.log" 2>&1; then tail -n 2 "$out/zipalign.log"; pass "zipalign -c -P 16 -v 4"
  else tail -n 20 "$out/zipalign.log"; fail "zipalign -c -P 16 -v 4" "see zipalign.log"; fi

  # 5. No "All files access" permission.
  if [ -z "$apk" ] || [ -z "$apkanalyzer" ]; then skip "no MANAGE_EXTERNAL_STORAGE" "no APK or apkanalyzer"
  else
    "$apkanalyzer" manifest permissions "$apk" > "$out/permissions.log" 2>&1; cat "$out/permissions.log"
    n=$(grep -c MANAGE_EXTERNAL_STORAGE "$out/permissions.log")
    if [ "$n" = "0" ]; then pass "apkanalyzer: MANAGE_EXTERNAL_STORAGE count is 0"; else fail "apkanalyzer: MANAGE_EXTERNAL_STORAGE" "count is $n"; fi
    # Not in the plan's list, but M0 asks for it: a versionCode above the test build's.
    vc=$("$apkanalyzer" manifest version-code "$apk" 2>/dev/null)
    if [ -n "$vc" ] && [ "$vc" -gt "$test_build_version_code" ]; then pass "versionCode $vc is above the test build's $test_build_version_code"
    else fail "versionCode above $test_build_version_code" "got ${vc:-nothing}"; fi
  fi

  # 6. On a device: minSdk 30, targetSdk 36. Plus a screenshot of the first start.
  if [ -z "$apk" ] || ! device; then skip "dumpsys package: minSdk=30, targetSdk=36" "no APK or no device on adb"
  else
    adb uninstall "$pkg" > /dev/null 2>&1
    if ! run install adb install "$apk"; then fail "adb install" "see install.log"
    else
      adb shell dumpsys package "$pkg" > "$out/dumpsys-package.log"
      grep -m1 -E "versionCode=" "$out/dumpsys-package.log"
      if grep -q "minSdk=30" "$out/dumpsys-package.log" && grep -q "targetSdk=36" "$out/dumpsys-package.log"; then pass "dumpsys package: minSdk=30, targetSdk=36"
      else fail "dumpsys package: minSdk=30, targetSdk=36" "$(grep -m1 -oE 'minSdk=[0-9]+ targetSdk=[0-9]+' "$out/dumpsys-package.log")"; fi
      adb logcat -c
      adb shell monkey -p "$pkg" -c android.intent.category.LAUNCHER 1 > /dev/null 2>&1
      sleep 8
      adb exec-out screencap -p > "$out/first-start.png"
      adb logcat -d > "$out/logcat.txt"
      if grep -E "FATAL EXCEPTION" -A5 "$out/logcat.txt" | grep -q "$pkg"; then fail "app starts without crashing" "see logcat.txt"
      else pass "app starts without crashing (screenshot first-start.png)"; fi
    fi
  fi
}

case "$M" in
  M0) m0 ;;
  *) echo "No checks written for $M yet."; exit 2 ;;
esac

echo >> "$results"
echo "$passed passed, $failed failed, $skipped skipped" | tee -a "$results"
[ "$failed" = 0 ] && [ "$skipped" = 0 ]
