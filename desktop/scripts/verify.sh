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
# The certificate the builds must carry: the release key's, or with VERIFY_TEST_KEY=1
# (verify.yml, which never gets the release key) the throwaway key's it was given.
want_cert="$release_cert"; want_name="release key (6E:79…63:D4)"
if [ "${VERIFY_TEST_KEY:-}" = 1 ] && [ -n "${ANDROID_KEYSTORE_FILE:-}" ]; then
  want_cert=$(keytool -list -v -keystore "$ANDROID_KEYSTORE_FILE" -storepass "$ANDROID_KEYSTORE_PASSWORD" -alias "$ANDROID_KEY_ALIAS" 2>/dev/null \
    | grep -m1 -E 'SHA256:' | sed -E 's/.*SHA256: *//; s/://g' | tr 'a-f' 'A-F')
  want_name="the job's throwaway test key; android.yml checks the release key"
fi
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
    if [ -n "$want_cert" ] && [ "$got" = "$want_cert" ]; then pass "apksigner certificate = $want_name"
    else fail "apksigner certificate = $want_name" "got ${got:-no signature}"; fi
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

android="$desk/src-tauri/gen/android"
label="${VERIFY_DEVICE:-phone}"
built=""

# The debug build for the device on adb, once per run (M2 and M3 share it): Tauri's
# CLI builds the Rust library (with the page inside) and generates the Gradle glue.
# Gradle reuses that library afterwards (-x rustBuild…: run alone, Gradle can't
# start Tauri's CLI build of it).
debug_build() {
  local abi; abi=$(adb shell getprop ro.product.cpu.abi | tr -d '\r')
  local target=x86_64; [ "$abi" = "arm64-v8a" ] && target=aarch64
  adb shell getprop ro.build.version.sdk | tr -d '\r' | sed 's/^/API level: /'
  if [ -n "$built" ]; then
    pass "debug build for the $abi emulator (built earlier in this run, for $built)"
    return 0
  fi
  if run android-debug-build bash -c "cd '$desk' && npm run tauri android build -- --debug --apk --target $target"; then
    built="$M"
    pass "debug build for the $abi emulator (npm run tauri android build -- --debug --apk --target $target)"
  else
    fail "debug build for the emulator" "see android-debug-build.log"; return 1
  fi
}

# connected_test <test class> <log tag>: a fresh install of the app and its tests,
# then that test class through ./gradlew :app:connectedDebugAndroidTest, with the
# device's name for the screenshots. Leaves test-results/, logcat.txt and
# device-test.log (the lines the test logged under <tag>) in out/<M>/.
connected_test() {
  local class="$1" tag="$2" ok=0
  # A fresh install (M0 leaves the release-signed app, which the debug one can't replace).
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1
  adb logcat -c
  if run connected-test bash -c "cd '$android' && ./gradlew :app:connectedDebugAndroidTest -x rustBuildUniversalDebug -Pandroid.testInstrumentationRunnerArguments.device=$label -Pandroid.testInstrumentationRunnerArguments.class=$pkg.$class ${GRADLE_EXTRA:-}"; then
    pass "./gradlew :app:connectedDebugAndroidTest ($class)"
  else
    fail "./gradlew :app:connectedDebugAndroidTest ($class)" "see connected-test.log and test-results/"; ok=1
  fi
  rm -rf "$out/test-results"; mkdir -p "$out/test-results"
  find "$android/app/build/outputs/androidTest-results" -name '*.xml' -exec cp {} "$out/test-results/" \; 2>/dev/null
  adb logcat -d > "$out/logcat.txt"
  # Why a test failed, readable in the job log: JUnit's messages, crashes, Rust panics.
  for x in "$out"/test-results/*.xml; do
    [ -f "$x" ] && grep -A12 "<failure" "$x" | head -n 60
  done
  grep -E "Console|Uncaught" "$out/logcat.txt" | head -n 30
  grep -E "FATAL EXCEPTION|AndroidRuntime|panicked|RustStdoutStderr|UnsatisfiedLink|Fatal signal|TestRunner: failed" -A3 "$out/logcat.txt" | head -n 80
  grep -E " ($tag|shadow-shell|shadow-onboard|shadow-home|shadow-share)" "$out/logcat.txt" | grep -v "shadow-home.*: ui " | sed -E "s/^.*($tag|shadow-shell|shadow-onboard|shadow-home|shadow-share)[^:]*: /  /" | tee "$out/device-test.log"
  return $ok
}

m2() {
  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M2 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  # 1. Lint, the release variant.
  if run lint-release bash -c "cd '$android' && ./gradlew :app:lintRelease -x rustBuildUniversalRelease"; then
    pass "./gradlew :app:lintRelease"
  else
    fail "./gradlew :app:lintRelease" "see lint-release.log"
  fi
  cp -r "$android/app/build/reports/lint-results"* "$out/" 2>/dev/null

  # 2. The instrumented tests: the picker (UiAutomator), the contract suite through
  # JNI on the granted folder, and the insets with screenshots.
  connected_test M2DeviceTest shadow-m2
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

m3() {
  # The starter note's rule, on the computer: only an empty folder gets one.
  if run cargo-test-starter bash -c "cd '$desk/src-tauri' && cargo test -p shadow-core starter::"; then
    pass "cargo test -p shadow-core starter:: (an empty folder gets the starter note; a folder with notes, or a second pick, gets nothing)"
  else
    fail "cargo test -p shadow-core starter::" "see cargo-test-starter.log"
  fi

  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M3 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  # The folders the test expects: no Documents/Shadow (so the picker makes an empty
  # one), and Documents/Existing holding one note.
  adb shell "rm -rf /sdcard/Documents/Shadow /sdcard/Documents/Existing && mkdir -p /sdcard/Documents/Existing && echo '# Groceries' > /sdcard/Documents/Existing/Groceries.md"
  connected_test M3OnboardingTest shadow-m3

  # The test's own lines, as checks.
  check() { if grep -q "PASS $1" "$out/device-test.log"; then pass "  $2"; else fail "  $2" "see device-test.log and test-results/"; fi; }
  check "fresh install" "instrumented: fresh install → Welcome → Folder access → picker (make Documents/Shadow, Use this folder, Allow) → Home"
  check "cancelled pick" "instrumented: a cancelled pick says \"shadow needs a folder to keep your notes in\" and grants nothing"
  check "starter note" "instrumented: the empty folder gets the starter note (Welcome to shadow notes.md)"
  check "revoked grant" "instrumented: grant released (releasePersistableUriPermission, from the debug-only test) → relaunch → Folder access saying the folder moved or access was removed"
  check "folder with notes" "instrumented: picking Documents/Existing (already holds Groceries.md) adds no starter note"

  adb shell ls -R /sdcard/Documents/Shadow /sdcard/Documents/Existing > "$out/ls-folders.log" 2>&1
  cat "$out/ls-folders.log"

  adb pull /data/local/tmp/shadow-m3/. "$out/" > /dev/null 2>&1
  for shot in 1-welcome 1-welcome-landscape 1-welcome-dark 2-folder-access 2-folder-access-landscape 2-cancelled 4-home 5-access-lost 7-home-existing; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "screenshot: $label $shot"
    else fail "screenshot: $label $shot" "not captured"; fi
  done
}

m4() {
  # 1. Host: the Home index (incremental rescans), the app's SafStorage-backed
  # notes commands (run here on FsStorage), and the phone layout's helpers.
  if run cargo-test-home bash -c "cd '$desk/src-tauri' && cargo test -p shadow-core home:: && cargo test --lib store::"; then
    pass "cargo test: shadow-core home:: (index, incremental rescan) and the app's store:: (notes through the Storage trait)"
  else
    fail "cargo test home:: / store::" "see cargo-test-home.log"
  fi
  # 2. Playwright at the plan's four viewports (412x915, 915x412, 800x1280, 1280x800):
  # grouping, two-pane selection, empty state, Undo, folder delete (and the drawer).
  # Runs on the phone's job only: it needs no device.
  if [ "$label" != phone ]; then
    echo "Playwright: runs in the phone job"
  elif ! (cd "$desk" && npx playwright --version > /dev/null 2>&1); then
    skip "Playwright at four viewports" "Playwright is not installed"
  else
    if run playwright bash -c "cd '$desk' && CI=1 npx playwright test"; then
      pass "Playwright: $(grep -oE '[0-9]+ passed' "$out/playwright.log" | tail -n 1) (4 viewports x grouping, two-pane selection, empty state, Undo, folder delete, drawer, saved first screen)"
    else
      fail "Playwright at four viewports" "see playwright.log"
    fi
    for v in phone-portrait phone-landscape tablet-portrait tablet-landscape; do
      for t in "grouping" "two-pane selection" "empty state" "Undo" "folder delete" "drawer" "saved first screen"; do
        if grep -E "✓.*\[$v\].*› $t" "$out/playwright.log" > /dev/null; then pass "  Playwright $v: $t"
        else fail "  Playwright $v: $t" "did not run or did not pass"; fi
      done
    done
  fi

  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M4 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  # 2,000 generated notes in Documents/Shadow (a quarter each in Inbox, Work, Ideas
  # and the top), each 30 minutes older than the one before.
  local now; now=$(date +%s)
  echo "== generating 2,000 notes in Documents/Shadow"
  adb shell "rm -rf /sdcard/Documents/Shadow && mkdir -p /sdcard/Documents/Shadow/Inbox /sdcard/Documents/Shadow/Work /sdcard/Documents/Shadow/Ideas && cd /sdcard/Documents/Shadow && i=1; while [ \$i -le 2000 ]; do case \$((i % 4)) in 0) d=Inbox;; 1) d=Work;; 2) d=Ideas;; *) d=.;; esac; f=\"\$d/Note \$i.md\"; printf '# Note %s\\n\\nGenerated note %s, for the cold start check. Milk, eggs, coffee.\\n' \$i \$i > \"\$f\"; touch -d @\$(( $now - i * 1800 )) \"\$f\" 2>/dev/null; i=\$((i + 1)); done"
  local made; made=$(adb shell "find /sdcard/Documents/Shadow -name '*.md' | wc -l" | tr -d '\r ')
  if [ "$made" = 2000 ]; then pass "2,000 notes generated in Documents/Shadow"; else fail "2,000 notes generated" "found $made"; fi

  GRADLE_EXTRA="-Pandroid.injected.androidTest.leaveApksInstalledAfterRun=true" connected_test M4HomeTest shadow-m4
  check() { if grep -q "PASS $1" "$out/device-test.log"; then pass "  $2"; else fail "  $2" "see device-test.log and test-results/"; fi; }
  check "home lists" "instrumented: picking Documents/Shadow lists all 2,000 notes on Home"
  check "index saved" "instrumented: every preview line read after the list showed, and the index saved"
  check "KEYCODE_BACK" "instrumented: KEYCODE_BACK with the drawer open closes the drawer and the app stays resumed"
  check "edge swipe" "instrumented: an edge swipe on Home doesn't open the drawer"
  check "screenshots" "instrumented: Home, drawer, note, landscape and dark screenshots"
  grep -E "first start \(no index yet\)" "$out/device-test.log" | sed 's/^ */- info: /' >> "$results"

  # Cold starts with the 2,000 notes: the process is killed, the app launched
  # from its launcher activity, and the page logs when its first row is on screen
  # (WebShell.kt). Timed from the app's screen starting (MainActivity.onCreate),
  # Rohit's call in M4: a CI emulator spends 0.4-1.0 s before that on the same
  # build. The time from the process start is logged too. Five runs, all logged;
  # the median counts.
  local times=() ms drifts=() drift
  for n in 1 2 3 4 5; do
    adb shell am force-stop "$pkg"
    sleep 2
    adb logcat -b all -c
    adb shell am start -W -n "$pkg/.AccessActivity" -a android.intent.action.MAIN -c android.intent.category.LAUNCHER > "$out/cold-start-$n.log" 2>&1
    ms=""
    for _ in $(seq 1 60); do
      ms=$(adb logcat -d -s shadow-home:I | grep "first row after" | head -n 1 | grep -oE "[0-9]+ ms from app start" | grep -oE "^[0-9]+")
      [ -n "$ms" ] && break
      sleep 0.5
    done
    adb logcat -d -s shadow-home:I | grep "first row after" | head -n 1 | tee -a "$out/cold-start.log"
    # Where the time went: the activity, the Rust start-up, the page's steps.
    adb logcat -d | grep -E "shadow-home|shadow notes:|Displayed $pkg" | grep -v ": ui " | sed 's/^/    /' | head -n 30 | tee -a "$out/cold-start.log"
    [ "$n" = 1 ] && adb exec-out screencap -p > "$out/$label-7-cold-start.png"
    times+=("${ms:-none}")
    # The saved first screen against the live Home that replaced it (PhoneApp.tsx
    # logs how far the chips and rows moved).
    drift=""
    for _ in $(seq 1 15); do
      drift=$(adb logcat -d | grep -oE "saved first screen replaced \([^)]*\)" | head -n 1)
      [ -n "$drift" ] && break
      sleep 0.3
    done
    echo "  first frame: ${drift:-no saved first screen}" | tee -a "$out/cold-start.log"
    drifts+=("${drift:-none}")
    # Leave as a person does (the Home key) before the next kill: the page saves its
    # first screen on leaving, as it would on the phone between two starts.
    sleep 1
    adb shell input keyevent KEYCODE_HOME
    sleep 1
  done
  echo "cold starts (ms from app start to the first row): ${times[*]}"
  # The launcher's front door hands over to Home inside one task: Android 14+
  # slides a hand-over between tasks whatever the app asks (Rohit's Pixel 7a,
  # Dec 2026). The last cold start's event log names each activity's task.
  local created tasks
  created=$(adb logcat -b events -d | grep "wm_create_activity" | grep "$pkg/" | grep -oE "\[[0-9]+,[0-9]+,[0-9]+,[^,]+" | sed 's/^\[//')
  echo "$created" | sed 's/^/  created: /' | tee -a "$out/cold-start.log"
  tasks=$(echo "$created" | grep -E "AccessActivity|MainActivity" | cut -d, -f3 | sort -u | grep -c .)
  if [ "$tasks" = 1 ] && echo "$created" | grep -q MainActivity; then
    pass "the launcher's front door and Home share one task (no task switch to slide)"
  else
    fail "the launcher's front door and Home share one task" "activities created: $(echo "$created" | tr '\n' ' ')"
  fi
  # Round 3 (calm opening): from the second start on, a saved first screen is shown
  # and the live Home lands exactly on it: no chip or row moves.
  local still
  still=$(printf '%s\n' "${drifts[@]:1}" | grep -cE "moved 0 px, 0 of [1-9]")
  if [ "$still" = 4 ]; then
    pass "cold start: the saved first screen and the live Home match (no chip or row moves, 4 of 4 starts)"
  else
    fail "cold start: the saved first screen and the live Home match" "$(printf '%s; ' "${drifts[@]}")"
  fi
  local sorted median
  sorted=$(printf '%s\n' "${times[@]}" | grep -E '^[0-9]+$' | sort -n)
  median=$(echo "$sorted" | sed -n 3p)
  if [ "$(echo "$sorted" | grep -c .)" = 5 ] && [ "$median" -lt 1500 ]; then
    pass "cold start with 2,000 notes reaches the first row in under 1.5 s from app start (median ${median} ms of ${times[*]} ms, logged)"
  else
    fail "cold start with 2,000 notes under 1.5 s" "runs: ${times[*]} ms (median ${median:-none})"
  fi
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1

  adb pull /data/local/tmp/shadow-m4/. "$out/" > /dev/null 2>&1
  for shot in 1-home 2-drawer 3-after-edge-swipe 4-note 5-home-landscape 6-home-dark 7-cold-start; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "screenshot: $label $shot"
    else fail "screenshot: $label $shot" "not captured"; fi
  done
}

m5() {
  # Pictures on the computer: saved to Attachments/YYYY-MM/ through the Storage
  # trait (what the phone does through the folder picker), found and read back.
  if run cargo-test-pictures bash -c "cd '$desk/src-tauri' && cargo test --lib store::tests::pictures"; then
    pass "cargo test: pictures go to Attachments/YYYY-MM/ through the Storage trait, are found from the note and read for shadow://"
  else
    fail "cargo test store::tests::pictures" "see cargo-test-pictures.log"
  fi

  # 1. Host: the editor in the browser preview at the plan's four viewports (the
  # formatting bar, 400 ms autosave, save on pause, discarding empty notes, renaming
  # after 3 s or on close, the landscape keyboard layout). Phone job only.
  if [ "$label" != phone ]; then
    echo "Playwright: runs in the phone job"
  elif ! (cd "$desk" && npx playwright --version > /dev/null 2>&1); then
    skip "Playwright editor checks" "Playwright is not installed"
  else
    if run playwright bash -c "cd '$desk' && CI=1 npx playwright test e2e/editor.spec.ts"; then
      pass "Playwright editor: $(grep -oE '[0-9]+ passed' "$out/playwright.log" | tail -n 1) (4 viewports)"
    else
      fail "Playwright editor" "see playwright.log"
    fi
    for v in phone-portrait phone-landscape tablet-portrait tablet-landscape; do
      for t in "formatting bar" "autosave: typing" "autosave: leaving" "discard empty notes" "rename after 3 s" "rename on close" "landscape keyboard" "rotation"; do
        if grep -E "✓.*\[$v\].*› $t" "$out/playwright.log" > /dev/null; then pass "  Playwright $v: $t"
        else fail "  Playwright $v: $t" "did not run or did not pass"; fi
      done
    done
  fi

  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M5 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  # A few notes in Documents/Shadow, newest first: Groceries, Book ideas, Roadmap.
  local now; now=$(date +%s)
  adb shell "rm -rf /sdcard/Documents/Shadow && mkdir -p /sdcard/Documents/Shadow/Work /sdcard/Documents/Shadow/Ideas /sdcard/Documents/Shadow/Inbox && cd /sdcard/Documents/Shadow && printf -- '- [ ] Milk\n- [ ] Eggs\n- [ ] Coffee beans\n' > Groceries.md && printf 'The one about quiet tools that last\n' > 'Ideas/Book ideas.md' && printf '## Q1\n\n1. Android app\n2. Sync\n' > Work/Roadmap.md && touch -d @$((now - 7200)) Work/Roadmap.md && touch -d @$((now - 3600)) 'Ideas/Book ideas.md'"

  # A picture for the picker: in Download (the files app) and Pictures (the photo picker).
  local pic="$out/shadow-test.png"
  convert -size 480x320 xc:'#e34234' -fill white -draw "circle 240,160 240,60" "$pic" 2>/dev/null \
    || python3 -c "import base64,sys;open(sys.argv[1],'wb').write(base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg=='))" "$pic"
  adb shell mkdir -p /sdcard/Download /sdcard/Pictures
  adb push "$pic" /sdcard/Download/shadow-test.png > /dev/null
  adb push "$pic" /sdcard/Pictures/shadow-test.png > /dev/null
  adb shell am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file:///sdcard/Pictures/shadow-test.png > /dev/null 2>&1
  adb shell am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file:///sdcard/Download/shadow-test.png > /dev/null 2>&1
  adb shell content call --uri content://media/ --method scan_volume --arg external_primary > /dev/null 2>&1
  rm -f "$pic"

  GRADLE_EXTRA="-Pandroid.injected.androidTest.leaveApksInstalledAfterRun=true" connected_test M5EditorTest shadow-m5
  check() { if grep -q "PASS $1" "$out/device-test.log"; then pass "  $2"; else fail "  $2" "see device-test.log and test-results/"; fi; }
  check "home lists" "instrumented: fresh install, pick Documents/Shadow, Home lists the notes"
  check "rotation keeps" "instrumented: rotating mid-edit keeps the cursor and the text (screenshots 1-before-rotate, 2-after-rotate)"
  check "landscape keyboard" "instrumented: on its side with the keyboard up, the formatting bar stays and (short window) the folder line goes"
  check "rename after 3 s" "instrumented: changing the title renames exactly one file, 3 s after the last title edit (find before/after)"
  check "rename on close" "instrumented: a title changed just before closing renames exactly one file when the note closes"
  check "an empty new note" "instrumented: a new note left empty is discarded"
  check "inserted picture" "instrumented: a picture added with the bar's picture button (Android's picker) renders in the note, from the notes folder through shadow://, and is in Attachments/YYYY-MM/"
  grep -E "picture: |note now: " "$out/device-test.log" | sed 's/^ */    /' >> "$results"
  grep -E "ls: |after 3 s: |closed [0-9]+ ms" "$out/device-test.log" | sed 's/^ */    /' >> "$results"

  # 2. always_finish_activities 1, type, press Home, am kill, relaunch: the text is
  # in the file. Driven from here (a test can't kill its own process): the page logs
  # where things are (shadow-home "ui {...}", CSS pixels).
  local scale; scale=$(adb shell wm density | tr -d '\r' | grep -oE '[0-9]+' | tail -n 1)
  css_tap() { # css_tap "x,y"
    local x=${1%,*} y=${1#*,}
    adb shell input tap "$(awk "BEGIN{print int($x*$scale/160)}")" "$(awk "BEGIN{print int($y*$scale/160)}")"
  }
  ui_wait() { # ui_wait <grep -E pattern> <key>: the last ui line matching, then its "key":"x,y"
    local line=""
    for _ in $(seq 1 60); do
      line=$(adb logcat -d -s shadow-home:I | grep ": ui " | grep -E "$1" | tail -n 1)
      [ -n "$line" ] && echo "$line" | grep -q "\"$2\":\"[0-9]" && break
      sleep 0.5
    done
    echo "$line" | grep -oE "\"$2\":\"[0-9.]+,[0-9.]+\"" | head -n 1 | cut -d'"' -f4
  }
  local kill_note="/sdcard/Documents/Shadow/Kill check.md"
  adb shell "printf 'Start of the note.\n' > '$kill_note'"
  adb shell settings put global always_finish_activities 1
  adb shell am force-stop "$pkg"; sleep 1; adb logcat -c
  adb shell am start -W -n "$pkg/.AccessActivity" -a android.intent.action.MAIN -c android.intent.category.LAUNCHER > "$out/kill-launch.log" 2>&1
  local at; at=$(ui_wait '"rowPath":"Kill check.md"' row)
  echo "Kill check row at $at (CSS px, density $scale)" | tee "$out/kill.log"
  if [ -z "$at" ]; then
    fail "always_finish_activities 1, type, Home, am kill, relaunch: the text is in the file" "Home did not show Kill check.md first (see kill.log)"
  else
    sleep 1; css_tap "$at"
    # The note opens to be read, with no keyboard (Rohit, Dec 2026): tap its text,
    # then type once the keyboard is up.
    at=$(ui_wait '"open":"Kill check.md"' body)
    echo "note open (body at $at)" | tee -a "$out/kill.log"
    sleep 1; css_tap "$at"
    at=$(ui_wait '"open":"Kill check.md".*"ime":true' body)
    echo "keyboard up (body at $at)" | tee -a "$out/kill.log"
    sleep 1
    # Typed, then Home straight away (one shell, so no pause between them).
    adb shell "input text 'Typed%sbefore%sHome' && input keyevent KEYCODE_HOME" 
    local typed_at; typed_at=$(date +%s.%N)
    sleep 1
    adb exec-out screencap -p > "$out/$label-5-after-home.png"
    adb shell dumpsys activity activities | grep -E "app.shadow.notepad/.MainActivity" | head -n 3 | sed 's/^ */  activity: /' | tee -a "$out/kill.log"
    # What the page had on screen just before (its text, its save state), for the log.
    adb logcat -d -s shadow-home:I | grep ": ui " | grep '"open":"Kill check.md"' | tail -n 2 | sed 's/^.*: ui /  ui before kill: /' | cut -c1-600 | tee -a "$out/kill.log"
    adb logcat -d | grep -E "shadow-home.*mark|shadow notes:|chromium.*Console|shadow-shell" | tail -n 15 | sed 's/^/  log: /' | tee -a "$out/kill.log"
    adb shell am kill "$pkg"
    sleep 1
    local pid; pid=$(adb shell pidof "$pkg" | tr -d '\r')
    echo "after am kill: pid '${pid}'" | tee -a "$out/kill.log"
    adb shell cat "'$kill_note'" | tee "$out/kill-file.txt"
    adb logcat -d | grep -E "shadow-home.*mark|shadow notes:" | tail -n 5 >> "$out/kill.log"
    if [ -n "$pid" ]; then
      fail "always_finish_activities 1, type, Home, am kill" "the process was still running after am kill (pid $pid)"
    elif grep -q "Typed before Home" "$out/kill-file.txt"; then
      pass "always_finish_activities 1, type, Home, am kill \$PKG: the text is in the file (Kill check.md: $(tr '\n' ' ' < "$out/kill-file.txt"))"
    else
      fail "always_finish_activities 1, type, Home, am kill: the text is in the file" "the file holds: $(tr '\n' ' ' < "$out/kill-file.txt")"
    fi
    # Relaunch: the note shows the text.
    adb logcat -c
    adb shell am start -W -n "$pkg/.AccessActivity" -a android.intent.action.MAIN -c android.intent.category.LAUNCHER >> "$out/kill-launch.log" 2>&1
    at=$(ui_wait '"rowPath":"Kill check.md"' row)
    if [ -n "$at" ]; then
      sleep 1; css_tap "$at"; at=$(ui_wait '"open":"Kill check.md"' body); sleep 2
      adb exec-out screencap -p > "$out/$label-6-relaunched.png"
      if adb logcat -d -s shadow-home:I | grep ": ui " | grep '"open":"Kill check.md"' | grep -q "Typed before Home"; then pass "relaunched: the note shows the typed text (screenshot $label-6-relaunched)"
      else fail "relaunched: the note shows the typed text" "see logcat"; fi
    else
      fail "relaunched: Home shows the note" "no row reported"
    fi
  fi
  adb shell settings put global always_finish_activities 0
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1

  adb pull /data/local/tmp/shadow-m5/. "$out/" > /dev/null 2>&1
  for shot in 1-before-rotate 2-after-rotate 3-landscape-keyboard 4-renamed 5-after-home 6-relaunched 8-picture; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "screenshot: $label $shot"
    else fail "screenshot: $label $shot" "not captured"; fi
  done
}

m6() {
  # 1. Host: the search index (plan: "cargo test covers index updates after an
  # external change and a rename"), and the app's search through it.
  if run cargo-test-search bash -c "cd '$desk/src-tauri' && cargo test -p shadow-core search:: && cargo test --lib store::tests::search && cargo test --lib folder::"; then
    pass "cargo test: shadow-core search:: ($(grep -cE '^test search::.* ok$' "$out/cargo-test-search.log") tests) and the app's search through it"
    for t in index_updates_after_an_external_change index_updates_after_a_rename a_rename_and_an_edit_at_once_is_read_again \
             finds_titles_first_then_newest_text_matches_with_snippets survives_a_restart_and_reads_nothing_known; do
      if grep -qE "^test search::tests::$t \.\.\. ok$" "$out/cargo-test-search.log"; then pass "  cargo: $t"
      else fail "  cargo: $t" "did not run or did not pass"; fi
    done
    if grep -qE "^test store::tests::search_follows_saves_renames_and_outside_changes \.\.\. ok$" "$out/cargo-test-search.log"; then pass "  cargo: the app's search follows saves, renames and outside changes"
    else fail "  cargo: store::tests::search_follows_saves_renames_and_outside_changes" "did not run or did not pass"; fi
  else
    fail "cargo test search" "see cargo-test-search.log"
  fi
  (cd "$desk/src-tauri" && grep -rn "std::fs" shadow-core/src --include=*.rs | grep -v storage/fs.rs) > "$out/invariant-1.log"
  if [ -s "$out/invariant-1.log" ]; then fail "invariant 1: std::fs only in storage/fs.rs" "see invariant-1.log"
  else pass "invariant 1: grep std::fs outside storage/fs.rs returns nothing"; fi

  # 2. Playwright at the four viewports: search, restore, Empty trash, Change folder
  # (mocked), and the theme. Phone job only.
  if [ "$label" != phone ]; then
    echo "Playwright: runs in the phone job"
  elif ! (cd "$desk" && npx playwright --version > /dev/null 2>&1); then
    skip "Playwright M6 checks" "Playwright is not installed"
  else
    if run playwright bash -c "cd '$desk' && CI=1 npx playwright test e2e/m6.spec.ts"; then
      pass "Playwright M6: $(grep -oE '[0-9]+ passed' "$out/playwright.log" | tail -n 1) (4 viewports)"
    else
      fail "Playwright M6" "see playwright.log"
    fi
    for v in phone-portrait phone-landscape tablet-portrait tablet-landscape; do
      for t in "search" "no results" "restore" "Empty trash" "Change folder" "theme"; do
        if grep -E "✓.*\[$v\].*› $t" "$out/playwright.log" > /dev/null; then pass "  Playwright $v: $t"
        else fail "  Playwright $v: $t" "did not run or did not pass"; fi
      done
    done
  fi

  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M6 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  # Notes in Documents/Shadow (newest first: Groceries, Client call, Book ideas,
  # Roadmap), and Documents/Other with one note, for Change folder.
  local now; now=$(date +%s)
  adb shell "rm -rf /sdcard/Documents/Shadow /sdcard/Documents/Other && mkdir -p /sdcard/Documents/Shadow/Work /sdcard/Documents/Shadow/Ideas /sdcard/Documents/Shadow/Inbox /sdcard/Documents/Other && cd /sdcard/Documents/Shadow && printf -- '- [ ] Milk\n- [ ] Eggs\n' > Groceries.md && printf 'Move launch to Friday. Hero copy needs another pass.\n' > 'Work/Client call.md' && printf 'The one about quiet tools that last\n' > 'Ideas/Book ideas.md' && printf '## Q1\n\n1. Android app\n2. Sync\n' > Work/Roadmap.md && touch -d @$((now - 1800)) 'Work/Client call.md' && touch -d @$((now - 3600)) 'Ideas/Book ideas.md' && touch -d @$((now - 7200)) Work/Roadmap.md && printf 'Tomatoes, basil, marigolds\n' > '/sdcard/Documents/Other/From the PC.md'"

  connected_test M6SearchTrashSettingsTest shadow-m6
  check() { if grep -q "PASS $1" "$out/device-test.log"; then pass "  $2"; else fail "  $2" "see device-test.log and test-results/"; fi; }
  check "home lists" "instrumented: fresh install, pick Documents/Shadow, Home lists the notes"
  check "search finds a note by a word" "instrumented: search finds a note by a word in its text"
  check "search finds a note another app" "instrumented: search finds a note another app just added (the index reads it)"
  check "no results" "instrumented: no results state"
  check "a result opens" "instrumented: a result opens its note; Back returns to the results, then Home"
  check "restore" "instrumented: a note swiped to Trash is listed; Restore puts it back where it was"
  check "empty trash" "instrumented: Empty trash asks first, then .trash/ is empty"
  check "theme" "instrumented: Settings › Theme: Dark, then System"
  check "change folder" "instrumented: Settings › Change folder: the picker, Documents/Other listed and searched, the old folder's grant let go"
  adb shell ls -R /sdcard/Documents/Shadow /sdcard/Documents/Other > "$out/ls-folders.log" 2>&1
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1

  adb pull /data/local/tmp/shadow-m6/. "$out/" > /dev/null 2>&1
  for shot in 1-search 2-no-results 3-result-open 4-trash 5-restored 6-empty-trash-ask 7-trash-empty 8-settings 9-settings-dark 10-folder-changed 11-home-other-folder; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "screenshot: $label $shot"
    else fail "screenshot: $label $shot" "not captured"; fi
  done
}

m7() {
  # 1. Host: shadow-core share (Inbox, one note per page, Attachments/YYYY-MM/, Undo),
  # all through the Storage trait.
  if run cargo-test-share bash -c "cd '$desk/src-tauri' && cargo test -p shadow-core share::"; then
    pass "cargo test -p shadow-core share:: ($(grep -cE '^test share::.* ok$' "$out/cargo-test-share.log") tests: Inbox note per page, Attachments/YYYY-MM/, Undo)"
  else
    fail "cargo test -p shadow-core share::" "see cargo-test-share.log"
  fi
  (cd "$desk/src-tauri" && grep -rn "std::fs" shadow-core/src --include=*.rs | grep -v storage/fs.rs) > "$out/invariant-1.log"
  if [ -s "$out/invariant-1.log" ]; then fail "invariant 1: std::fs only in storage/fs.rs" "see invariant-1.log"
  else pass "invariant 1: grep std::fs outside storage/fs.rs returns nothing"; fi

  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M7 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  adb shell "rm -rf /sdcard/Documents/Shadow && mkdir -p /sdcard/Documents/Shadow/Inbox && printf -- '- [ ] Milk\n- [ ] Eggs\n' > /sdcard/Documents/Shadow/Groceries.md"
  adb shell df -h /data | tail -n 1 | sed 's/^/data partition: /'

  # 2. The sheet itself, driven by the instrumented test (it leaves the app installed
  # with Documents/Shadow granted, for the plan's adb checks below).
  GRADLE_EXTRA="-Pandroid.injected.androidTest.leaveApksInstalledAfterRun=true" connected_test M7ShareTest shadow-m7
  check() { if grep -q "PASS $1" "$out/device-test.log"; then pass "  $2"; else fail "  $2" "see device-test.log and test-results/"; fi; }
  check "picked" "instrumented: fresh install, pick Documents/Shadow"
  check "a shared link" "instrumented: a shared link shows Saved to Inbox (youtube.com · link and title) and writes Inbox/Undo me.md"
  check "Undo" "instrumented: Undo removes the note; the folder is as it was"
  check "Open" "instrumented: Open opens the app on the saved note"
  check "same page, same note" "instrumented: a second highlight from the same page goes into the same note, under ---"
  check "two pictures" "instrumented: two pictures (SEND_MULTIPLE) copied into Attachments/YYYY-MM/ and linked from one Inbox note"
  check "screenshots: dark and landscape" "instrumented: the sheet in dark mode and in landscape"
  check "200 MB video" "instrumented: a 200 MB video is copied byte for byte off the main thread"
  check "the saved sheet closed by itself" "instrumented: the saved sheet closes by itself after 6 s"
  check "refused the app's own files" "instrumented: a file:// path and the app's own FileProvider are refused (only files from other apps are copied)"
  check "chip: moved" "instrumented: the folder chip moves a shared note from Inbox to Work"
  check "All folders search" "instrumented: All folders (searched) moves it to Work/Clients and fixes its picture link"
  check "Open after a move" "instrumented: Open opens the moved note"
  check "same page found in Work/Clients" "instrumented: the same page shared again goes into its note in Work/Clients; a move then Undo puts it back as it was"
  check "closed while picking" "instrumented: closing the sheet while picking leaves the note in Inbox"
  check "a folder deleted meanwhile" "instrumented: a folder deleted while the list is up is reported and the note stays put"
  grep -E "big video: " "$out/device-test.log" | sed 's/^ */- info: /' >> "$results"

  # 3. Plan: "A 200 MB video share gives adb logcat -d | grep -c ANR = 0" (the log of
  # the whole instrumented run, the 200 MB video included).
  local anr; anr=$(grep -c ANR "$out/logcat.txt")
  if [ "$anr" = 0 ]; then pass "adb logcat -d | grep -c ANR = 0 (after the 200 MB video share)"
  else grep ANR "$out/logcat.txt" | head -n 10; fail "adb logcat -d | grep -c ANR = 0" "got $anr"; fi

  # 4. Plan: the adb share creates a note in Shadow/Inbox, and MainActivity never starts.
  adb shell am force-stop "$pkg"
  sleep 1
  adb logcat -c
  echo "== am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT \"https://youtube.com/watch?v=x\" --es android.intent.extra.SUBJECT \"Test\" -n $pkg/.ShareActivity"
  adb shell am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT "https://youtube.com/watch?v=x" --es android.intent.extra.SUBJECT "Test" -n $pkg/.ShareActivity > "$out/adb-share.log" 2>&1
  cat "$out/adb-share.log"
  local saved=""
  for _ in $(seq 1 60); do
    saved=$(adb logcat -d -s shadow-share:I | grep "saved Inbox/" | head -n 1)
    [ -n "$saved" ] && break
    sleep 0.5
  done
  echo "${saved:-the share sheet logged no save}" | sed 's/^/  /'
  sleep 1
  adb exec-out screencap -p > "$out/$label-11-adb-share.png"
  adb shell ls -l /sdcard/Documents/Shadow/Inbox | tee "$out/ls-inbox.log"
  adb shell cat /sdcard/Documents/Shadow/Inbox/Test.md > "$out/inbox-test.md" 2>&1
  if grep -q "youtube.com/watch?v=x" "$out/inbox-test.md"; then
    pass "adb shell am start -a SEND ... -n \$PKG/.ShareActivity creates a note in Shadow/Inbox (Inbox/Test.md: $(tr '\n' ' ' < "$out/inbox-test.md"))"
  else
    fail "adb share creates a note in Shadow/Inbox" "Inbox/Test.md holds: $(tr '\n' ' ' < "$out/inbox-test.md")"
  fi
  adb shell dumpsys activity activities > "$out/dumpsys-activities.log"
  # Android 16 also names finished activities from earlier runs in two history
  # lines a force-stop doesn't clear: past orientation requests
  # ("source=ActivityRecord{...}") and the tablet's DisplayRotationCompatPolicy
  # ("topActivity=..."). Neither is a running activity.
  local raw main; raw=$(grep -c MainActivity "$out/dumpsys-activities.log")
  main=$(grep MainActivity "$out/dumpsys-activities.log" | grep -vE "source=ActivityRecord|DisplayRotationCompatPolicy")
  grep MainActivity "$out/dumpsys-activities.log" | head -n 8 | sed 's/^ */  dumpsys: /'
  if [ "$raw" = 0 ]; then pass "dumpsys activity activities | grep MainActivity is empty"
  elif [ -z "$main" ]; then pass "dumpsys activity activities | grep MainActivity: no MainActivity running ($raw history lines from earlier runs left out)"
  else echo "$main" | head -n 5; fail "dumpsys activity activities | grep MainActivity is empty" "MainActivity is there"; fi
  grep -E "ShareActivity" "$out/dumpsys-activities.log" | head -n 3 | sed 's/^ */  activity: /'

  # 5. Plan: with the grant revoked, the sheet shows the error and writes nothing.
  sleep 7
  adb logcat -c
  adb shell am instrument -w -e device "$label" -e class "$pkg.M7RevokedGrantTest" "$pkg.test/androidx.test.runner.AndroidJUnitRunner" > "$out/revoked.log" 2>&1
  tail -n 8 "$out/revoked.log"
  adb logcat -d | grep -E " (shadow-m7|shadow-share)" | sed -E "s/^.*(shadow-m7|shadow-share)[^:]*: /  /" | tee -a "$out/device-test.log"
  if grep -q "OK (1 test)" "$out/revoked.log" && grep -q "PASS revoked grant" "$out/device-test.log"; then
    pass "grant revoked: the sheet shows \"Choose a notes folder first\" (with Open) and writes nothing"
  else
    fail "grant revoked: the sheet shows the error and writes nothing" "see revoked.log"
  fi
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1

  adb pull /data/local/tmp/shadow-m7/. "$out/" > /dev/null 2>&1
  for shot in 1-saved 2-undone 3-highlight 4-opened 5-pictures 6-dark 7-landscape 9-video-saved 10-no-folder 11-adb-share; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "screenshot: $label $shot"
    else fail "screenshot: $label $shot" "not captured"; fi
  done
}

m8() {
  # 1. Host: shadow-core sync, through the Storage trait. The plan's four cases are
  # the m8_ tests; the rest (plan, merge, files, state, pairing) run with them.
  if run cargo-test-sync bash -c "cd '$desk/src-tauri' && cargo test -p shadow-core sync::"; then
    pass "cargo test -p shadow-core sync:: ($(grep -cE '^test sync::.* ok$' "$out/cargo-test-sync.log") tests)"
  else
    fail "cargo test -p shadow-core sync::" "see cargo-test-sync.log"
  fi
  for t in "m8_a_rename_produces_no_conflict:a rename produces no conflict" \
           "m8_a_delete_propagates_and_does_not_resurrect:a delete propagates and doesn't resurrect" \
           "m8_a_concurrent_edit_produces_exactly_one_conflict_copy:a concurrent edit produces exactly one conflict copy" \
           "m8_trash_is_ignored:.trash/ is ignored"; do
    if grep -qE "^test sync::tests::${t%%:*} \.\.\. ok$" "$out/cargo-test-sync.log"; then pass "  sync:: covers: ${t#*:}"
    else fail "  sync:: covers: ${t#*:}" "${t%%:*} did not pass"; fi
  done
  (cd "$desk/src-tauri" && grep -rn "std::fs" shadow-core/src --include=*.rs | grep -v storage/fs.rs) > "$out/invariant-1.log"
  if [ -s "$out/invariant-1.log" ]; then fail "invariant 1: std::fs only in storage/fs.rs" "see invariant-1.log"
  else pass "invariant 1: grep std::fs outside storage/fs.rs returns nothing"; fi

  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M8 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  # 2. The host peer, as the plan states it, with a few notes of its own.
  local peer_dir=/tmp/peer
  rm -rf "$peer_dir" "$peer_dir.state" && mkdir -p "$peer_dir/Work"
  printf 'Written on the computer\n' > "$peer_dir/From the PC.md"
  printf '## Q1\n\n1. Android app\n2. Sync\n' > "$peer_dir/Work/Plan from the PC.md"
  (cd "$desk/src-tauri" && cargo build -q -p shadow-core --bin peer) > "$out/peer-build.log" 2>&1
  echo "== cargo run -p shadow-core --bin peer -- --dir $peer_dir"
  (cd "$desk/src-tauri" && exec cargo run -q -p shadow-core --bin peer -- --dir "$peer_dir" --name "Test PC") > "$out/peer.log" 2> "$out/peer-err.log" &
  local peer_pid=$!
  local code="" port=""
  for _ in $(seq 1 120); do
    code=$(sed -n 's/^PAIR CODE //p' "$out/peer.log" | tail -n 1)
    port=$(sed -n 's/^PORT //p' "$out/peer.log" | tail -n 1)
    [ -n "$code" ] && [ -n "$port" ] && break
    sleep 0.5
  done
  cat "$out/peer.log"
  if [ -z "$code" ]; then
    fail "host peer starts and shows a pairing code" "see peer.log and peer-err.log"; kill "$peer_pid" 2>/dev/null; return
  fi
  pass "host peer (cargo run -p shadow-core --bin peer -- --dir $peer_dir) shows pairing code $code on port $port"

  # The phone's notes folder.
  adb shell "rm -rf /sdcard/Documents/Shadow && mkdir -p /sdcard/Documents/Shadow/Inbox && printf -- '- [ ] Milk\n- [ ] Eggs\n' > /sdcard/Documents/Shadow/Groceries.md && printf 'Written on the phone\n' > '/sdcard/Documents/Shadow/From the phone.md'"

  # 3. The instrumented test (it leaves the app installed, for the job check below).
  GRADLE_EXTRA="-Pandroid.injected.androidTest.leaveApksInstalledAfterRun=true -Pandroid.testInstrumentationRunnerArguments.code=$code -Pandroid.testInstrumentationRunnerArguments.addr=10.0.2.2:$port" connected_test M8SyncTest shadow-m8
  check() { if grep -q "PASS $1" "$out/device-test.log"; then pass "  $2"; else fail "  $2" "see device-test.log and test-results/"; fi; }
  check "picked" "instrumented: fresh install, pick Documents/Shadow; the dot shows not paired"
  check "camera denied" "instrumented: camera refused, so the code is typed instead (manual-code fallback)"
  check "paired over the IP fallback" "instrumented: code + address 10.0.2.2:$port typed in: paired with the host peer"
  check "synced" "instrumented: the peer's notes arrive in the picked folder"
  check "dot synced" "instrumented: the dot shows synced"
  check "wifi off" "svc wifi disable: the dot shows error, nothing crashes"
  check "wifi back" "instrumented: Wi-Fi back, the error goes"

  # 4. The end-to-end sync, from the peer's side: paired, synced, the phone's notes there.
  sleep 2
  cat "$out/peer.log" | tail -n 8
  ls -R "$peer_dir" > "$out/peer-folder.log" 2>&1
  cat "$out/peer-folder.log"
  if grep -q "^PAIRED " "$out/peer.log" && grep -q "^SYNCED " "$out/peer.log" && [ -f "$peer_dir/From the phone.md" ] && [ -f "$peer_dir/Groceries.md" ] \
     && grep -q "Written on the phone" "$peer_dir/From the phone.md"; then
    pass "end to end with the host peer over the IP fallback: paired, and the phone's notes are in $peer_dir (peer.log: $(grep -c '^SYNCED ' "$out/peer.log") syncs)"
  else
    fail "end to end with the host peer" "peer.log / peer-folder.log"
  fi
  # Round 3: the Trash follows. The phone sent a note to Trash, then emptied its
  # Trash; the peer's copy went from its folder into its Trash, and out again.
  local tpath left
  tpath=$(grep -oE "PASS trash emptied path=.*" "$out/device-test.log" | head -n 1 | sed 's/^PASS trash emptied path=//')
  ls -la "$peer_dir/.trash" > "$out/peer-trash.log" 2>&1
  cat "$out/peer-trash.log"
  left=$(find "$peer_dir/.trash" -mindepth 1 -maxdepth 1 ! -name .cleared 2>/dev/null | wc -l)
  if [ -n "$tpath" ] && [ ! -e "$peer_dir/$tpath" ] && [ "$left" = 0 ] && grep -qF "\"$tpath\"" "$peer_dir/.trash/.cleared"; then
    pass "Trash follows: the phone deleted \"$tpath\" and emptied its Trash; the peer's copy left its folder and then its Trash"
  else
    fail "Trash follows (Empty Trash on the phone empties the peer's)" "path '${tpath:-none}', peer trash items left: $left; see peer-trash.log"
  fi
  kill "$peer_pid" 2>/dev/null; pkill -f "target/debug/peer" 2>/dev/null

  # 5. Plan: dumpsys jobscheduler | grep $PKG shows the job.
  adb shell dumpsys jobscheduler > "$out/dumpsys-jobscheduler.log" 2>&1
  local jobs; jobs=$(grep "$pkg" "$out/dumpsys-jobscheduler.log")
  echo "$jobs" | head -n 6 | sed 's/^ */  job: /'
  if echo "$jobs" | grep -q "SystemJobService"; then pass "dumpsys jobscheduler | grep \$PKG shows the job ($(echo "$jobs" | grep -c .) lines)"
  elif grep -q "PASS job" "$out/device-test.log"; then pass "dumpsys jobscheduler | grep \$PKG shows the job (run by the instrumented test while the app was open)"
  else fail "dumpsys jobscheduler | grep \$PKG shows the job" "see dumpsys-jobscheduler.log"; fi

  # The app's own crashes (other apps', the camera's say, aren't this app's).
  local crashes; crashes=$(grep -cE "Process: $pkg|Fatal signal.*\($pkg\)" "$out/logcat.txt")
  if [ "$crashes" = 0 ]; then pass "no crash of the app in the whole run (logcat: no FATAL EXCEPTION or Fatal signal for $pkg)"
  else fail "no crash in the whole run" "$crashes in logcat.txt"; fi

  adb shell svc wifi enable > /dev/null 2>&1
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1
  adb pull /data/local/tmp/shadow-m8/. "$out/" > /dev/null 2>&1
  for shot in 1-home-not-paired 2-sync-devices 4-camera-denied 5-code-typed 6-paired 7-home-synced 8-sync-devices-synced 9-home-no-wifi 10-sync-devices-no-wifi 11-home-wifi-back; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "screenshot: $label $shot"
    else fail "screenshot: $label $shot" "not captured"; fi
  done
}

# icon_check <apk> <name>: the plan's apkanalyzer check, and what the round icon is.
icon_check() {
  local apk="$1" name="$2" log="$out/manifest-$2.xml"
  "$apkanalyzer" manifest print "$apk" > "$log" 2>&1
  local round; round=$(grep -oE 'android:roundIcon="[^"]*"' "$log" | head -n 1)
  local icon; icon=$(grep -oE 'android:icon="[^"]*"' "$log" | head -n 1)
  echo "  $name: $icon $round"
  # Which file the round icon is in each configuration, and that each is an adaptive
  # icon with a monochrome layer.
  "$bt/aapt2" dump resources "$apk" > "$out/resources-$name.txt" 2>&1
  # apkanalyzer prints a reference as its id (@ref/0x7f0d0001): name it from the table.
  local ref; ref=$(echo "$round" | grep -oE '0x[0-9a-f]{8}')
  if [ -n "$ref" ]; then
    local rname; rname=$(grep -m1 -E "resource $ref " "$out/resources-$name.txt" | awk '{print $3}')
    echo "  $name: roundIcon $ref is @$rname"
    [ -n "$rname" ] && round="android:roundIcon=\"@$rname\""
  fi
  local files; files=$(grep -A6 -E "resource 0x[0-9a-f]+ mipmap/ic_launcher_round$" "$out/resources-$name.txt" | grep -oE "res/[^ ]+" | sort -u)
  echo "$files" | sed "s/^/    ic_launcher_round -> /"
  local ok=1 f
  [ -n "$files" ] || ok=0
  for f in $files; do
    case "$f" in *.xml) ;; *) ok=0 ;; esac
    "$bt/aapt2" dump xmltree --file "$f" "$apk" > "$out/round-icon-$name.txt" 2>&1
    grep -q "E: adaptive-icon" "$out/round-icon-$name.txt" && grep -q "E: monochrome" "$out/round-icon-$name.txt" || ok=0
  done
  if [ "$round" = 'android:roundIcon="@mipmap/ic_launcher_round"' ] && [ "$ok" = 1 ]; then
    pass "apkanalyzer manifest print ($name APK): $round, which is the adaptive XML ($(echo $files | tr ' ' ',')) with foreground, background and monochrome"
  else
    fail "apkanalyzer manifest print ($name APK): roundIcon points at the adaptive XML" "got '${round:-none}' -> ${files:-nothing}; see manifest-$name.xml, round-icon-$name.txt"
  fi
}

# ui_wait <regex> <seconds>: waits for the page's report (shadow-home "ui {...}") to match.
ui_wait() {
  local re="$1" n=$(( $2 * 2 ))
  for _ in $(seq 1 "$n"); do
    adb logcat -d -s shadow-home:I | grep ": ui " | grep -qE "$re" && return 0
    sleep 0.5
  done
  return 1
}

m9() {
  echo "Device: $label"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "M9 device checks" "needs the Android SDK, NDK and a device on adb"
    return
  fi
  debug_build || return

  # 1. Plan: apkanalyzer manifest print $APK shows roundIcon pointing at the adaptive
  # XML. The debug APK this job built, and the release one if M0 built it here.
  if [ -z "$apkanalyzer" ] || [ -z "$bt" ]; then skip "apkanalyzer manifest print" "no apkanalyzer or build-tools"
  else
    local dapk; dapk=$(find "$android/app/build/outputs/apk" -name '*debug*.apk' | grep -v androidTest | head -n 1)
    if [ -n "$dapk" ]; then icon_check "$dapk" debug; else fail "apkanalyzer manifest print" "no debug APK found"; fi
    [ -f "$repo/out/M0/shadow-notes-aarch64.apk" ] && icon_check "$repo/out/M0/shadow-notes-aarch64.apk" release
  fi

  adb shell "rm -rf /sdcard/Documents/Shadow && mkdir -p /sdcard/Documents/Shadow/Work && printf -- '- [ ] Milk\n- [ ] Eggs\n' > /sdcard/Documents/Shadow/Groceries.md && printf '## Q1\n\n1. Android app\n' > /sdcard/Documents/Shadow/Work/Plan.md"

  # 2. The instrumented test: the icon as Android loads it, the shortcut intents from a
  # warm start, and the launcher (app list, long-press menu, both shortcuts).
  GRADLE_EXTRA="-Pandroid.injected.androidTest.leaveApksInstalledAfterRun=true" connected_test M9ShortcutTest "shadow-m9|shadow-settings"
  grep -E "Console.*(shortcut|new note):|START u0 .*app.shadow.notepad" "$out/logcat.txt" | cut -c1-220 | head -n 20
  check() { if grep -q "PASS $1" "$out/device-test.log"; then pass "  $2"; else fail "  $2" "see device-test.log and test-results/"; fi; }
  check "picked" "instrumented: fresh install, pick Documents/Shadow"
  check "icon" "instrumented: the icon and round icon load as adaptive icons with a monochrome layer"
  check "warm new note" "instrumented: warm start, the New note shortcut's intent opens a new note"
  check "warm search" "instrumented: warm start, the Search shortcut's intent opens search (over an open note)"
  check "launcher:" "instrumented: launcher screenshot, the app in the app list"
  check "long-press" "instrumented: long-press on the launcher icon shows New note and Search"
  check "launcher Search" "instrumented: the launcher's Search shortcut opens search"
  check "launcher New note" "instrumented: the launcher's New note shortcut opens a new note"

  # 3. The shortcuts as Android publishes them to the launcher.
  adb shell dumpsys shortcut > "$out/dumpsys-shortcut.log" 2>&1
  local sc; sc=$(awk -v p="Package: $pkg" 'index($0, p) {on=1} on && /Package: / && !index($0, p) {on=0} on' "$out/dumpsys-shortcut.log")
  echo "$sc" | grep -E "ShortcutInfo|intents=" | head -n 6 | sed 's/^ */  /'
  if echo "$sc" | grep -q "id=new_note" && echo "$sc" | grep -q "id=search" && echo "$sc" | grep -q "app.shadow.notepad.NEW_NOTE" && echo "$sc" | grep -q "app.shadow.notepad.SEARCH"; then
    pass "dumpsys shortcut: the manifest shortcuts new_note (NEW_NOTE) and search (SEARCH) are published"
  else
    fail "dumpsys shortcut shows new_note and search" "see dumpsys-shortcut.log"
  fi

  # 4. Cold start: the shortcuts' intents with the app not running.
  local n=8
  for a in "NEW_NOTE:new-note:\"open\":\"[^\"]*Untitled[^\"]*\"" "SEARCH:search:\"search\":\"\""; do
    local act="${a%%:*}" rest="${a#*:}"; local shotname="${rest%%:*}" re="${rest#*:}"
    adb shell am force-stop "$pkg"
    sleep 2
    adb logcat -c
    echo "== am start -W -a app.shadow.notepad.$act -f 0x10008000 -n $pkg/.AccessActivity (cold)"
    adb shell am start -W -a "app.shadow.notepad.$act" -f 0x10008000 -n "$pkg/.AccessActivity" > "$out/cold-$shotname.log" 2>&1
    grep -E "Status|LaunchState|TotalTime" "$out/cold-$shotname.log" | sed 's/^/  /'
    if ui_wait "$re" 40; then
      sleep 1.5
      adb exec-out screencap -p > "$out/$label-$n-$shotname-cold.png"
      adb logcat -d -s shadow-settings:I | grep "shortcut:" | head -n 1 | sed 's/^.*: /  app: /'
      pass "cold start: the $act shortcut intent opens $( [ "$act" = SEARCH ] && echo search || echo a new note )"
    else
      adb exec-out screencap -p > "$out/$label-$n-$shotname-cold.png"
      adb logcat -d -s shadow-home:I | grep ": ui " | tail -n 1 | cut -c1-600
      fail "cold start: the $act shortcut intent" "the page never showed it; see $label-$n-$shotname-cold.png"
    fi
    n=$((n + 1))
  done

  # 5. The splash, light and dark (cold start from the launcher's intent): best effort,
  # it is on screen for well under a second.
  for mode in no yes; do
    adb shell cmd uimode night "$mode" > /dev/null
    adb shell am force-stop "$pkg"
    sleep 2
    adb shell am start -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n "$pkg/.AccessActivity" > /dev/null 2>&1
    sleep 0.15
    adb exec-out screencap -p > "$out/$label-$n-splash$( [ $mode = yes ] && echo -dark ).png"
    n=$((n + 1))
    sleep 4
  done
  adb shell cmd uimode night no > /dev/null
  echo "- info: splash screenshots are caught on the fly (best effort), not a check" >> "$results"

  local crashes; crashes=$(adb logcat -d | grep -cE "Process: $pkg|Fatal signal.*\($pkg\)")
  crashes=$((crashes + $(grep -cE "Process: $pkg|Fatal signal.*\($pkg\)" "$out/logcat.txt")))
  if [ "$crashes" = 0 ]; then pass "no crash of the app in the whole run"
  else fail "no crash in the whole run" "$crashes in logcat"; fi

  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1
  adb pull /data/local/tmp/shadow-m9/. "$out/" > /dev/null 2>&1
  for shot in 1-home 2-new-note-warm 3-search-warm 4-launcher 5-launcher-shortcuts 6-search-from-launcher 7-new-note-from-launcher 8-new-note-cold 9-search-cold; do
    f="$out/$label-$shot.png"
    if [ -s "$f" ] && [ "$(stat -c %s "$f")" -gt 10000 ]; then pass "screenshot: $label $shot"
    else fail "screenshot: $label $shot" "not captured"; fi
  done
}

# bundletool, from its GitHub releases (pinned), into out/.tools/.
bundletool_version=1.18.2
bundletool() {
  local jar="$repo/out/.tools/bundletool-$bundletool_version.jar"
  if [ ! -s "$jar" ]; then
    mkdir -p "$repo/out/.tools"
    curl -fsSL -o "$jar" "https://github.com/google/bundletool/releases/download/$bundletool_version/bundletool-all-$bundletool_version.jar" || { rm -f "$jar"; return 127; }
  fi
  java -jar "$jar" "$@"
}

m10() {
  # 1. Plan: npm run tauri android build -- --aab succeeds. Release build, every ABI
  # (Tauri's default for --aab), signed with the release key from the environment.
  local aab=""
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ]; then
    skip "npm run tauri android build -- --aab" "no Android SDK/NDK here"; return
  fi
  local mark="$out/.build-start"; touch "$mark"
  if run android-aab bash -c "cd '$desk' && npm run tauri android build -- --aab"; then
    aab=$(find "$android/app/build/outputs/bundle" -name '*.aab' -newer "$mark" | head -n 1)
    if [ -n "$aab" ]; then
      cp "$aab" "$out/shadow-notes.aab"; aab="$out/shadow-notes.aab"
      pass "npm run tauri android build -- --aab ($(du -h "$aab" | cut -f1))"
    else fail "npm run tauri android build -- --aab" "build said OK but no .aab was written"; return; fi
  else
    fail "npm run tauri android build -- --aab" "see android-aab.log"; return
  fi

  # Extra (C9): the bundle is signed with the release key, the one Play App Signing
  # must keep as the app signing key.
  keytool -printcert -jarfile "$aab" > "$out/aab-cert.log" 2>&1
  local got; got=$(grep -m1 -oE 'SHA256: [0-9A-F:]+' "$out/aab-cert.log" | cut -d' ' -f2 | tr -d ':')
  if [ -n "$want_cert" ] && [ "$got" = "$want_cert" ]; then pass "keytool -printcert -jarfile: the AAB is signed with $want_name"
  else fail "AAB signed with $want_name" "got ${got:-no signature}"; fi

  # 2. Plan: bundletool validate --bundle $AAB passes.
  if run bundletool-validate bundletool validate --bundle "$aab"; then pass "bundletool validate --bundle \$AAB ($bundletool_version)"
  else fail "bundletool validate --bundle \$AAB" "see bundletool-validate.log"; fi

  # 3. Plan: bundletool dump manifest | grep -E "MANAGE_EXTERNAL_STORAGE|targetSdkVersion"
  # shows no MANAGE permission and target 36.
  if bundletool dump manifest --bundle "$aab" > "$out/aab-manifest.xml" 2> "$out/bundletool-dump.log"; then
    grep -E "MANAGE_EXTERNAL_STORAGE|targetSdkVersion" "$out/aab-manifest.xml" | tee "$out/aab-manifest-grep.log"
    if grep -q MANAGE_EXTERNAL_STORAGE "$out/aab-manifest-grep.log"; then fail "bundletool dump manifest: no MANAGE_EXTERNAL_STORAGE" "it is there"
    else pass "bundletool dump manifest: no MANAGE_EXTERNAL_STORAGE"; fi
    if grep -qE 'targetSdkVersion="36"' "$out/aab-manifest-grep.log"; then pass "bundletool dump manifest: targetSdkVersion=\"36\""
    else fail "bundletool dump manifest: targetSdkVersion 36" "$(grep -oE 'targetSdkVersion="[0-9]+"' "$out/aab-manifest-grep.log")"; fi
    grep -oE '(minSdkVersion|versionCode|versionName)="[^"]*"' "$out/aab-manifest.xml" | tr '\n' ' '; echo
    grep -oE 'uses-permission android:name="[^"]*"' "$out/aab-manifest.xml" | sed 's/.*name=//' | tr '\n' ' '; echo
    # Extra: no camera is required (scanning a pairing QR code is optional), so Play
    # doesn't hide the app from devices without one.
    grep -E '<uses-feature' "$out/aab-manifest.xml" | sed 's/^ *//'
    if grep -E '<uses-feature' "$out/aab-manifest.xml" | grep -E 'hardware\.camera' | grep -vq 'required="false"'; then
      fail "bundletool dump manifest: no camera feature is required" "see aab-manifest.xml"
    else pass "bundletool dump manifest: no camera feature is required (QR scanning is optional)"; fi
  else
    fail "bundletool dump manifest" "see bundletool-dump.log"
  fi

  # Extra (C8, Rohit 2026-12-04): Data safety says no data collected, so no Google ML
  # Kit or Play services code (it sends Google diagnostics) is in the bundle. The QR
  # scanner is ZXing, which works on the phone alone.
  local gms; gms=$(unzip -p "$aab" 'base/dex/*.dex' | grep -acE 'Lcom/google/mlkit/|Lcom/google/android/gms/|Lcom/google/firebase/')
  if [ "$gms" = 0 ]; then pass "no ML Kit, Play services or Firebase classes in the AAB's dex (QR scanning is ZXing, on the phone)"
  else fail "no ML Kit, Play services or Firebase classes in the AAB" "$gms dex matches"; fi

  # 4. Plan: llvm-readelf -l on each .so shows Align 0x4000 (16 KB pages): every LOAD
  # segment of every native library, in every ABI.
  local readelf; readelf=$(ls "$NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-readelf 2>/dev/null | head -n 1)
  if [ -z "$readelf" ]; then skip "llvm-readelf -l on each .so" "no llvm-readelf in the NDK"
  else
    rm -rf "$out/.so" && mkdir -p "$out/.so" && (cd "$out/.so" && unzip -q -o "$aab" 'base/lib/*')
    local n=0 bad=0 so abi aligns
    : > "$out/readelf.log"
    for so in "$out"/.so/base/lib/*/*.so; do
      [ -f "$so" ] || continue
      abi=$(basename "$(dirname "$so")")
      "$readelf" -lW "$so" >> "$out/readelf.log" 2>&1
      aligns=$("$readelf" -lW "$so" | awk '$1 == "LOAD" { print $NF }' | sort -u | tr '\n' ' ')
      echo "  $abi/$(basename "$so"): LOAD Align $aligns"
      n=$((n + 1))
      if [ "$aligns" = "0x4000 " ]; then pass "  llvm-readelf -l $abi/$(basename "$so"): Align 0x4000"
      else fail "  llvm-readelf -l $abi/$(basename "$so")" "Align $aligns"; bad=$((bad + 1)); fi
    done
    if [ "$n" -gt 0 ] && [ "$bad" = 0 ]; then pass "llvm-readelf -l: all $n .so files ($(ls "$out"/.so/base/lib | tr '\n' ' ')) are 16 KB aligned"
    elif [ "$n" = 0 ]; then fail "llvm-readelf -l on each .so" "no .so in the AAB"; fi
    rm -rf "$out/.so"
  fi

  # Extra, on this job's emulator: the AAB installs the way Play would serve it (the
  # split APKs for this device, from bundletool) and the app opens without a crash.
  if ! device; then skip "the AAB installs and opens on the emulator" "no device on adb"; return; fi
  echo "Device: $label"
  adb uninstall "$pkg" > /dev/null 2>&1
  adb uninstall "$pkg.test" > /dev/null 2>&1
  rm -f "$out/device.apks"
  if run build-apks bundletool build-apks --bundle "$aab" --output "$out/device.apks" --connected-device --adb "$(command -v adb)" \
       --ks "$ANDROID_KEYSTORE_FILE" --ks-pass "pass:$ANDROID_KEYSTORE_PASSWORD" --ks-key-alias "$ANDROID_KEY_ALIAS" --key-pass "pass:$ANDROID_KEY_PASSWORD" \
     && run install-apks bundletool install-apks --apks "$out/device.apks" --adb "$(command -v adb)"; then
    local splits; splits=$(unzip -l "$out/device.apks" | grep -oE 'splits/[^ ]+\.apk' | tr '\n' ' ')
    pass "bundletool build-apks --connected-device + install-apks ($splits)"
    adb shell pm path "$pkg" | tee "$out/pm-path.log"
    adb shell dumpsys package "$pkg" | grep -m2 -oE "versionCode=[0-9]+ minSdk=[0-9]+ targetSdk=[0-9]+|versionName=[^ ]+" | tr '\n' ' '; echo
    adb shell "rm -rf /sdcard/Documents/Shadow"
    adb logcat -c
    adb shell monkey -p "$pkg" -c android.intent.category.LAUNCHER 1 > /dev/null 2>&1
    sleep 8
    adb exec-out screencap -p > "$out/$label-1-first-start.png"
    adb logcat -d > "$out/logcat.txt"
    if grep -E "FATAL EXCEPTION" -A5 "$out/logcat.txt" | grep -q "$pkg" || grep -qE "Fatal signal|UnsatisfiedLink" "$out/logcat.txt"; then
      fail "the app from the AAB opens without crashing" "see logcat.txt"
      grep -E "FATAL EXCEPTION|Fatal signal|UnsatisfiedLink" -A5 "$out/logcat.txt" | head -n 40
    elif adb shell dumpsys activity activities | grep -m1 -E "topResumedActivity|mResumedActivity" | grep -q "$pkg"; then
      pass "the app from the AAB opens without crashing (screenshot $label-1-first-start.png)"
    else fail "the app from the AAB opens" "not in front after 8 s; see logcat.txt"; fi
    adb uninstall "$pkg" > /dev/null 2>&1
  else
    fail "bundletool build-apks --connected-device + install-apks" "see build-apks.log and install-apks.log"
  fi
}

# M11, the release candidate: every gate again on this device (the milestones before
# M11 in this run), then out/report.md with each result and every screenshot.
# The phone needs M0-M10, the tablet and API 30 phone M2-M10 (M0/M1 are host checks).
m11() {
  local need="M2 M3 M4 M5 M6 M7 M8 M9 M10" r="$repo/out/report.md" m
  [ "${VERIFY_DEVICE:-phone}" = phone ] && need="M0 M1 $need"
  local dev="${VERIFY_DEVICE:-device}" sdk="" model=""
  if device; then
    sdk=$(adb shell getprop ro.build.version.sdk | tr -d '\r'); model=$(adb shell getprop ro.product.model | tr -d '\r')
  fi
  {
    echo "# shadow notes Android release candidate: $dev"
    echo
    echo "Commit $(git -C "$repo" rev-parse --short HEAD 2>/dev/null), $(date -u +%Y-%m-%dT%H:%MZ)${model:+, $model}${sdk:+, API $sdk}."
    echo
    echo "| Gate | Result |"
    echo "|---|---|"
  } > "$r"
  local body="$out/.report-body"; : > "$body"
  for m in $need; do
    local f="$repo/out/$m/results.md" line
    if [ ! -f "$f" ]; then
      echo "| $m | not run |" >> "$r"; fail "$m ran on $dev" "no out/$m/results.md: pass M11 after the other milestones"; continue
    fi
    line=$(grep -E "^$m: [0-9]+ passed" "$f" | tail -n 1)
    echo "| $m | ${line#"$m: "} |" >> "$r"
    if echo "$line" | grep -qE ' 0 failed, 0 skipped$'; then pass "$m on $dev (${line#"$m: "})"
    else fail "$m on $dev" "${line:-no summary line}"; fi
    { echo; echo "## $m"; echo; sed '1d' "$f"; echo
      local png n=0
      for png in "$repo/out/$m"/*.png; do
        [ -f "$png" ] || continue
        echo "![$m $(basename "$png")]($m/$(basename "$png"))"; n=$((n+1))
      done
      [ "$n" = 0 ] && echo "_No screenshots for $m._"
    } >> "$body"
  done
  cat "$body" >> "$r"; rm -f "$body"
  # The report must name every screenshot the run made.
  local missing=0 png
  for png in "$repo"/out/M*/*.png; do
    [ -f "$png" ] || continue
    grep -qF "($(basename "$(dirname "$png")")/$(basename "$png"))" "$r" || { echo "not in report: $png"; missing=$((missing+1)); }
  done
  if [ "$missing" = 0 ]; then pass "out/report.md has every result and all $(ls "$repo"/out/M*/*.png 2>/dev/null | wc -l) screenshots"
  else fail "out/report.md has every screenshot" "$missing missing"; fi
  cp "$r" "$out/report.md"
}

# UPGRADE: pairing survives installing the new build over the one Rohit has
# (UPGRADE_FROM, default bbc4498 = the 1.3.0 test APK of 2026-12-04). The old
# build, from a git worktree, pairs with the host peer through its own M8SyncTest;
# then the new build goes on top with adb install -r (no uninstall, as an update
# on the phone), and the phone must keep its key and its pairing and still sync.
mup() {
  local from="${UPGRADE_FROM:-bbc4498ee7205a5a0b22b6d118f5ff2dec5b4717}" base=/tmp/shadow-upgrade-base
  echo "Device: $label; upgrading from $from to $(git -C "$repo" rev-parse --short HEAD)"
  if [ -z "${ANDROID_HOME:-}" ] || [ -z "${NDK_HOME:-}" ] || ! device; then
    skip "upgrade checks" "needs the Android SDK, NDK and a device on adb"; return
  fi
  local abi; abi=$(adb shell getprop ro.product.cpu.abi | tr -d '\r')
  local target=x86_64; [ "$abi" = "arm64-v8a" ] && target=aarch64

  # 1. The old build and its tests, from a worktree of $from.
  git -C "$repo" worktree remove --force "$base" > /dev/null 2>&1; rm -rf "$base"
  git -C "$repo" fetch -q --depth 1 origin "$from" || echo "could not fetch $from"
  if ! run worktree git -C "$repo" worktree add --detach "$base" "$from"; then fail "worktree of $from" "see worktree.log"; return; fi
  if run old-build bash -c "cd '$base/desktop' && npm ci --no-audit --no-fund && npm run tauri android build -- --debug --apk --target $target && cd src-tauri/gen/android && ./gradlew -q :app:assembleUniversalDebugAndroidTest -x rustBuildUniversalDebug"; then
    pass "old build ($from) for the $abi emulator, with its tests"
  else
    fail "old build ($from)" "see old-build.log"; return
  fi
  local old_apk old_test new_apk
  old_apk=$(find "$base/desktop/src-tauri/gen/android/app/build/outputs/apk" -name '*debug*.apk' | grep -v androidTest | head -n 1)
  old_test=$(find "$base/desktop/src-tauri/gen/android/app/build/outputs/apk" -name '*androidTest*.apk' | head -n 1)
  debug_build || return
  new_apk=$(find "$android/app/build/outputs/apk" -name '*debug*.apk' | grep -v androidTest | head -n 1)
  echo "old: $old_apk"; echo "old tests: $old_test"; echo "new: $new_apk"
  [ -f "$old_apk" ] && [ -f "$old_test" ] && [ -f "$new_apk" ] || { fail "APKs found" "old app, old tests or new app missing"; return; }

  # 2. The host peer and the phone's folder, as in M8.
  local peer_dir=/tmp/peer-upgrade
  # The same notes as M8's peer: the old build's M8SyncTest waits for both.
  rm -rf "$peer_dir" "$peer_dir.state" && mkdir -p "$peer_dir/Work"
  printf 'Written on the computer\n' > "$peer_dir/From the PC.md"
  printf '## Q1\n\n1. Android app\n2. Sync\n' > "$peer_dir/Work/Plan from the PC.md"
  (cd "$desk/src-tauri" && cargo build -q -p shadow-core --bin peer) > "$out/peer-build.log" 2>&1
  (cd "$desk/src-tauri" && exec cargo run -q -p shadow-core --bin peer -- --dir "$peer_dir" --name "Test PC") > "$out/peer.log" 2> "$out/peer-err.log" &
  local peer_pid=$! code="" port=""
  for _ in $(seq 1 120); do
    code=$(sed -n 's/^PAIR CODE //p' "$out/peer.log" | tail -n 1)
    port=$(sed -n 's/^PORT //p' "$out/peer.log" | tail -n 1)
    [ -n "$code" ] && [ -n "$port" ] && break
    sleep 1
  done
  [ -n "$code" ] || { fail "host peer shows a pairing code" "see peer.log"; kill "$peer_pid" 2>/dev/null; return; }
  adb shell "rm -rf /sdcard/Documents/Shadow && mkdir -p /sdcard/Documents/Shadow/Inbox && printf -- '- [ ] Milk\n' > /sdcard/Documents/Shadow/Groceries.md && printf 'Written on the phone\n' > '/sdcard/Documents/Shadow/From the phone.md'"

  # 3. Old app: fresh install, pick the folder, pair, sync (its own M8SyncTest).
  adb uninstall "$pkg" > /dev/null 2>&1; adb uninstall "$pkg.test" > /dev/null 2>&1
  adb install "$old_apk" > "$out/install-old.log" 2>&1 && adb install "$old_test" >> "$out/install-old.log" 2>&1 \
    || { fail "install the old build" "see install-old.log"; kill "$peer_pid" 2>/dev/null; return; }
  adb logcat -c
  adb shell am instrument -w -e device "$label" -e code "$code" -e addr "10.0.2.2:$port" -e class "$pkg.M8SyncTest" "$pkg.test/androidx.test.runner.AndroidJUnitRunner" > "$out/old-pair.log" 2>&1
  tail -n 8 "$out/old-pair.log"
  if grep -q "^OK (" "$out/old-pair.log" && grep -q "^PAIRED " "$out/peer.log"; then pass "old build: picked the folder, paired with the host peer and synced"
  else fail "old build pairs with the host peer" "see old-pair.log and peer.log"; kill "$peer_pid" 2>/dev/null; return; fi
  local id_before peers_before
  id_before=$(adb shell run-as "$pkg" cat files/sync/identity.json | tr -d '\r' | sed -n 's/.*"public" *: *"\([0-9a-f]*\)".*/\1/p')
  peers_before=$(adb shell run-as "$pkg" cat files/sync/peers.json | tr -d '\r')
  echo "before: key ${id_before:0:16}…, peers: $peers_before" | cut -c1-300
  # The old tests go; the app and everything it keeps stay.
  adb uninstall "$pkg.test" > /dev/null 2>&1
  adb shell am force-stop "$pkg"

  # 4. The update: the new build over the old one, the way a phone updates an app.
  if run install-new adb install -r "$new_apk"; then pass "new build installed over the old one (adb install -r, no uninstall)"
  else fail "new build installs over the old one" "see install-new.log"; kill "$peer_pid" 2>/dev/null; return; fi
  local id_after peers_after
  id_after=$(adb shell run-as "$pkg" cat files/sync/identity.json | tr -d '\r' | sed -n 's/.*"public" *: *"\([0-9a-f]*\)".*/\1/p')
  peers_after=$(adb shell run-as "$pkg" cat files/sync/peers.json | tr -d '\r')
  if [ -n "$id_before" ] && [ "$id_before" = "$id_after" ]; then pass "the phone keeps its sync key across the update"
  else fail "the phone keeps its sync key" "before '${id_before:0:16}', after '${id_after:0:16}'"; fi
  if echo "$peers_after" | grep -q '"Test PC"'; then pass "the phone is still paired with Test PC after the update"
  else fail "still paired after the update" "peers.json: $peers_after"; fi

  # 5. And it still syncs: a note made on the computer after the update reaches the phone.
  printf 'Written after the update\n' > "$peer_dir/After the update.md"
  local synced_before; synced_before=$(grep -c '^SYNCED ' "$out/peer.log")
  adb logcat -c
  adb shell am start -W -n "$pkg/.AccessActivity" > /dev/null 2>&1
  local ok=""
  for _ in $(seq 1 90); do
    if adb shell ls "'/sdcard/Documents/Shadow/After the update.md'" > /dev/null 2>&1; then ok=1; break; fi
    sleep 2
  done
  adb logcat -d > "$out/logcat.txt"
  if [ -n "$ok" ] && [ "$(grep -c '^SYNCED ' "$out/peer.log")" -gt "$synced_before" ]; then
    pass "after the update the phone syncs with Test PC without pairing again (a note made on the computer arrived)"
  else
    fail "syncs after the update" "see peer.log and logcat.txt"
  fi
  # No onboarding again: the update keeps the folder grant, so Home opens, not Folder access.
  if adb shell dumpsys activity activities | tr -d '\r' | grep -E "topResumedActivity|mResumedActivity" | grep -q "MainActivity"; then pass "the update keeps the folder: the app opens on Home, not Folder access"
  else fail "opens on Home after the update" "$(adb shell dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity' | head -n 1)"; fi
  adb shell screencap -p /sdcard/up.png && adb pull /sdcard/up.png "$out/1-after-update.png" > /dev/null 2>&1 && pass "screenshot: $label 1-after-update"
  local crashes; crashes=$(grep -cE "Process: $pkg|Fatal signal.*\($pkg\)" "$out/logcat.txt")
  if [ "$crashes" = 0 ]; then pass "no crash after the update"; else fail "no crash after the update" "$crashes in logcat.txt"; fi
  kill "$peer_pid" 2>/dev/null; pkill -f "target/debug/peer" 2>/dev/null
  git -C "$repo" worktree remove --force "$base" > /dev/null 2>&1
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
    M3) begin M3; m3 ;;
    M4) begin M4; m4 ;;
    M5) begin M5; m5 ;;
    M6) begin M6; m6 ;;
    M7) begin M7; m7 ;;
    M8) begin M8; m8 ;;
    M9) begin M9; m9 ;;
    M10) begin M10; m10 ;;
    M11) begin M11; m11 ;;
    UPGRADE) begin UPGRADE; mup ;;
    *) echo "No checks written for $M yet."; exit 2 ;;
  esac
  finish || status=1
done
exit $status
