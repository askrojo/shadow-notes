# Google Play: what to fill in

Everything the Play Console asks for shadow notes, ready to copy. Plan rev 2, M10
(C8, C9). The bundle itself: `shadow-notes.aab` in the `android-plan-checks-phone`
artifact of the **Android plan checks** workflow (`verify.sh M10`), built with
`npm run tauri android build -- --aab` and signed with the release key.

## App details

| Field | Answer |
|---|---|
| App name | shadow notes |
| Package | `app.shadow.notepad` |
| Category | Productivity |
| Contains ads | No |
| Privacy policy | https://www.shadownotes.co/privacy (source: `site/privacy.html`) |
| Target audience | 18 and over (not designed for children) |
| App access | All functionality is available without special access (no login) |
| Content rating | Utility / productivity, no user-generated content shared with others |
| Government / financial / health app | No |

## Data safety

Plan C8: no data collected, data stays on the device and the person's own Wi-Fi,
encrypted in transit.

**Does your app collect or share any of the required user data types?** **No.**

That is the whole form: answering No skips the data-type questions. Why it is true:

- Notes, pictures, settings, the search index: stored on the device only. Nothing
  is sent to us; there is no server, account, analytics, crash reporting or ads.
- Wi-Fi sync: device to device, end-to-end encrypted (Noise), over the person's own
  network. Play's guidance: data sent only between the user's own devices, never
  through the developer or a third party, is not "collected".
- Pairing QR codes are read on the phone by ZXing (`zxing-android-embedded`), which
  has no network code. Google's ML Kit scanner was removed for this (Rohit,
  2026-12-04: it sends Google diagnostics). `verify.sh M10` checks that no ML Kit,
  Play services or Firebase classes are in the bundle.
- Link cards (off by default on Android): a request straight to the website the
  person linked, like a browser visit. Nothing goes to us.
- Sharing a link without a title: the phone fetches the start of that page once,
  straight from the website, to read its title (like a browser visit). Nothing goes
  to us.
- Check for updates (Settings, only when tapped): asks GitHub for the latest
  release; Download opens the APK's address in the browser.

If a future version adds an SDK that talks to a server (crash reporting, ads,
analytics, Google services), this answer and the privacy policy must change first.

## Play App Signing with the existing key (C9)

Play must sign with the key the sideloaded builds use (certificate SHA-256
`6E:79:0C:B0:…:63:D4`), or Play updates won't install over them.

1. Play Console → Create app → **Test and release → Setup → App signing**.
2. Choose **Use a different key → Export and upload a key from Java keystore**.
3. Download Google's `pepk.jar` and the encryption public key from that page, then
   run (with `shadow-notes-release.jks` from the project files `android-signing/`):
   ```
   java -jar pepk.jar --keystore=shadow-notes-release.jks --alias=<ANDROID_KEY_ALIAS> \
     --output=shadow-notes-signing.zip --include-cert --rsa-aes-encryption \
     --encryption-key-path=encryption_public_key.pem
   ```
   and upload `shadow-notes-signing.zip`.
4. Make a separate **upload key** and keep it next to the release key, backed up
   off this machine:
   ```
   keytool -genkeypair -keystore shadow-notes-upload.jks -alias upload \
     -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=shadow notes upload"
   keytool -export -rfc -keystore shadow-notes-upload.jks -alias upload -file upload_certificate.pem
   ```
   Upload `upload_certificate.pem` on the same page.
5. From then on, CI signs bundles with the upload key: replace the four
   `ANDROID_*` repository secrets with the upload key's for Play builds, or add a
   second set (the sideloaded APK must keep the release key).
6. Check: App signing page → "App signing key certificate" SHA-256 equals
   `6E:79:0C:B0:F4:C0:4D:6D:33:74:58:5A:4E:49:5F:CE:DA:A9:CA:5A:86:EC:C9:A7:08:E1:1C:6F:EA:AF:63:D4`.

Back up both keystores (and their passwords) somewhere off this computer.
