#!/bin/bash
# Runs a milestone's "Done when" checks from the Android build plan.
#
#   scripts/verify.sh M0          one milestone
#   scripts/verify.sh M0 M1       several, each into its own out/<M>/
#
# Each check prints PASS, FAIL or SKIP (SKIP: a tool or device it needs isn't here,
# so it did not run, which is not a pass). Logs, results.md and screenshots go to
# out/<M>/ at the repository root. Exits 0 only when every check passed.
#
# Needs: Rust and Node for the host checks; ANDROID_HOME (build-tools 35+,
# cmdline-tools) and NDK_HOME for the Android build; a device or emulator on adb
# for the device checks. In CI, .github/workflows/verify.yml provides all of it.
set -u
[ $# -ge 1 ] || { echo "usage: verify.sh <milestone>..., for example M0 M1"; exit 2; }
repo="$(cd "$(dirname "$0")/../.." && pwd)"
desk="$repo/desktop"
pkg=app.shadow.notepad
# The release key in project files android-signing/ (its certificate, public).
release_cert="6E790CB0F4C04D6D3374585A4E495FCEDAA9CA5A86ECC9A708E11C6FEAAF63D4"
# The test build Rohit installed (v1.2.0) had versionCode 1002000.
test_build_version_code=1002000

begin() {
  M="$1"; out="$repo/out/$M"
  rm -rf "$out" && mkdir -p "$out"
  results="$out/results.md"
  echo "# $M checks ($(date -u +%Y-%m-%dT%H:%MZ), $(git -C "$repo" rev-parse --short HEAD 2>/dev/null))" > "$results"
  echo >> "$results"
  passed=0; failed=0; skipped=0
  echo "######## $M"
}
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

m1() {
  local core="$desk/src-tauri"
  # The contract suite: interrupted writes, (2) names, reserved names, case-insensitive
  # collisions, folder delete to Trash, 30-day purge (and the rest of the suite).
  if run cargo-test-storage bash -c "cd '$core' && cargo test -p shadow-core storage::"; then
    n=$(grep -cE '^test storage::.* ok$' "$out/cargo-test-storage.log")
    pass "cargo test -p shadow-core storage:: ($n tests)"
    for t in interrupted_write_recovers_at_every_step interrupted_recovery_recovers_too duplicate_title_gets_2 \
             reserved_names_are_rejected case_insensitive_collisions_are_caught \
             folder_delete_moves_its_notes_to_trash purge_removes_items_older_than_30_days; do
      if grep -qE "^test storage::tests::$t \.\.\. ok$" "$out/cargo-test-storage.log"; then pass "  contract: $t"
      else fail "  contract: $t" "did not run or did not pass"; fi
    done
  else
    fail "cargo test -p shadow-core storage::" "see cargo-test-storage.log"
  fi
  # Invariant 1: no std::fs in shadow-core outside storage/fs.rs.
  (cd "$core" && grep -rn "std::fs" shadow-core/src --include=*.rs | grep -v storage/fs.rs) > "$out/invariant-1.log"
  if [ -s "$out/invariant-1.log" ]; then cat "$out/invariant-1.log"; fail "invariant 1: std::fs only in storage/fs.rs" "see invariant-1.log"
  else pass "invariant 1: grep std::fs outside storage/fs.rs returns nothing"; fi
  # Extra: everything else still passes, and the core builds for the phone.
  if run cargo-test-workspace bash -c "cd '$core' && cargo test --workspace"; then pass "cargo test --workspace (regression)"
  else fail "cargo test --workspace (regression)" "see cargo-test-workspace.log"; fi
  if rustup target list --installed 2>/dev/null | grep -q aarch64-linux-android; then
    if run cargo-check-android bash -c "cd '$core' && cargo check -p shadow-core --target aarch64-linux-android"; then pass "shadow-core builds for aarch64-linux-android"
    else fail "shadow-core builds for aarch64-linux-android" "see cargo-check-android.log"; fi
  fi
}

m2() {
  local android="$desk/src-tauri/gen/android"
  local label="${VERIFY_DEVICE:-phone}"
  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M2 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  local abi; abi=$(adb shell getprop ro.product.cpu.abi | tr -d '\r')
  local target=x86_64; [ "$abi" = "arm64-v8a" ] && target=aarch64
  adb shell getprop ro.build.version.sdk | tr -d '\r' | sed 's/^/API level: /'

  # The debug build for this device: Tauri's CLI builds the Rust library (with the
  # page inside) and generates the Gradle glue. Gradle reuses that library below
  # (-x rustBuild…: run alone, Gradle can't start Tauri's CLI build of it).
  if run android-debug-build bash -c "cd '$desk' && npm run tauri android build -- --debug --apk --target $target"; then
    pass "debug build for the $abi emulator (npm run tauri android build -- --debug --apk --target $target)"
  else
    fail "debug build for the emulator" "see android-debug-build.log"; return
  fi

  # 1. Lint, the release variant.
  if run lint-release bash -c "cd '$android' && ./gradlew :app:lintRelease -x rustBuildUniversalRelease"; then
    pass "./gradlew :app:lintRelease"
  else
    fail "./gradlew :app:lintRelease" "see lint-release.log"
  fi
  cp -r "$android/app/build/reports/lint-results"* "$out/" 2>/dev/null

  # 2. The instrumented tests: the picker (UiAutomator), the contract suite through
  # JNI on the granted folder, and the insets with screenshots.
  # A fresh install (M0 leaves the release-signed app, which the debug one can't replace).
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1
  adb logcat -c
  if run connected-test bash -c "cd '$android' && ./gradlew :app:connectedDebugAndroidTest -x rustBuildUniversalDebug -Pandroid.testInstrumentationRunnerArguments.device=$label"; then
    pass "./gradlew :app:connectedDebugAndroidTest"
  else
    fail "./gradlew :app:connectedDebugAndroidTest" "see connected-test.log and test-results/"
  fi
  mkdir -p "$out/test-results"
  find "$android/app/build/outputs/androidTest-results" -name '*.xml' -exec cp {} "$out/test-results/" \; 2>/dev/null
  adb logcat -d > "$out/logcat.txt"
  # Why a test failed, readable in the job log: JUnit's messages, crashes, Rust panics.
  for x in "$out"/test-results/*.xml; do
    [ -f "$x" ] && grep -A12 "<failure" "$x" | head -n 60
  done
  grep -E "Console|Uncaught" "$out/logcat.txt" | head -n 30
  grep -E "FATAL EXCEPTION|AndroidRuntime|panicked|RustStdoutStderr|UnsatisfiedLink|Fatal signal|TestRunner: failed" -A3 "$out/logcat.txt" | head -n 80
  grep -E " (shadow-m2|shadow-shell)" "$out/logcat.txt" | sed -E 's/^.*(shadow-m2|shadow-shell)[^:]*: /  /' | tee "$out/device-test.log"
  # The test's own lines, as checks.
  if grep -q "PASS picker" "$out/device-test.log"; then pass "  UiAutomator: Choose folder, create Shadow, Use this folder, Allow: lasting read+write grant"
  else fail "  UiAutomator picker test" "see connected-test.log"; fi
  local cases; cases=$(grep -c "PASS contract" "$out/device-test.log")
  if [ "$cases" -gt 0 ] && ! grep -q "FAIL contract" "$out/device-test.log"; then
    pass "  storage contract suite through JNI on the granted folder ($cases cases)"
    grep "PASS contract" "$out/device-test.log" | sed -E 's/^ *PASS contract /    /' >> "$results"
  else
    grep "FAIL contract" "$out/device-test.log"
    fail "  storage contract suite through JNI" "$cases passed; see device-test.log"
  fi

  # 3. The files are really in Documents/Shadow.
  adb shell ls /sdcard/Documents/Shadow > "$out/ls-shadow.log" 2>&1
  adb shell ls -R /sdcard/Documents/Shadow > "$out/ls-shadow-R.log" 2>&1
  cat "$out/ls-shadow.log"
  if grep -q "contract" "$out/ls-shadow.log" && [ "$(adb shell ls -R /sdcard/Documents/Shadow/contract | grep -c '\.md')" -gt 0 ]; then
    pass "adb shell ls /sdcard/Documents/Shadow shows the test files"
  else
    fail "adb shell ls /sdcard/Documents/Shadow shows the test files" "see ls-shadow-R.log"
  fi

  # 4. Inset screenshots: portrait, landscape (user_rotation 1) and dark mode
  # (cmd uimode night yes) on this device, plus the picker on the way.
  adb pull /data/local/tmp/shadow-m2/. "$out/" > /dev/null 2>&1
  for shot in portrait landscape dark; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "inset screenshot: $label $shot ($(basename "$f"))"
    else fail "inset screenshot: $label $shot" "not captured"; fi
  done
}

finish() {
  echo >> "$results"
  echo "$M: $passed passed, $failed failed, $skipped skipped" | tee -a "$results"
  [ "$failed" = 0 ] && [ "$skipped" = 0 ]
}

status=0
for M in "$@"; do
  case "$M" in
    M0) begin M0; m0 ;;
    M1) begin M1; m1 ;;
    M2) begin M2; m2 ;;
    *) echo "No checks written for $M yet."; exit 2 ;;
  esac
  finish || status=1
done
exit $status
