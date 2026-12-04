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

How the form's questions map to what the app does. "We" never receive anything;
the only data that leaves the device to anyone but the person's own paired devices
is Google ML Kit's diagnostics (see the note below).

**Does your app collect or share any of the required user data types?** Yes
(ML Kit's diagnostics only, see below). If ML Kit is ever replaced with an offline
scanner, the answer becomes **No**.

**Is all of the user data collected by your app encrypted in transit?** Yes.

**Do you provide a way for users to request that their data is deleted?** No
account and no data held by us; answer "No" and explain in the policy that the
notes are local files the person deletes themselves.

Data types (only these):

| Data type | Collected | Shared | Optional? | Purpose |
|---|---|---|---|---|
| App info and performance → Diagnostics | Yes (by Google ML Kit, when scanning a pairing QR code) | No | Optional (scanning is optional; a code can be typed) | Analytics |
| App info and performance → Other app performance data | Yes (same) | No | Optional | Analytics |
| Device or other IDs | Yes (same: device model and a per-session id) | No | Optional | Analytics |

Everything else is **not collected**: notes, files and docs, photos, contacts,
location, messages, web browsing, personal info, app activity, financial info.

Why this is not "collected" by Play's definition:

- Notes, pictures, settings, the search index: stored on the device only.
- Wi-Fi sync: device-to-device, end-to-end encrypted (Noise), over the person's own
  network. Play's guidance: data that is transferred only between the user's own
  devices without passing through the developer or a third party is not collection.
- Link cards (off by default on Android): a request straight to the website the
  person linked, like a browser visit. Nothing goes to us.

ML Kit: the QR scanner (`tauri-plugin-barcode-scanner`) uses
`play-services-mlkit-barcode-scanning`. Google's
[ML Kit data disclosure](https://developers.google.com/ml-kit/android-data-disclosure)
says all ML Kit SDKs send Google device information, app information, performance
metrics, API configuration and error codes "for diagnostics and usage analytics",
encrypted with HTTPS, and not transferred to third parties.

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
