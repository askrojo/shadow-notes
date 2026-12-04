# shadownotes.co

The landing page for shadow notes: one static page (`index.html` + `logo.svg`),
no build step, hosted on Vercel (project root directory `site`, framework "Other").

The Download buttons point at
`https://github.com/askrojo/shadow-notes/releases/latest/download/shadow-notes-setup.exe`
(and `.../shadow-notes.apk` for Android), so a new release changes the download
without touching the site. The Android button only appears once the latest release
has the APK; on a phone, the top button then downloads the APK. The page also
asks GitHub for the latest version number and size; if that fails it still works.

## Domain

`shadownotes.co` uses Vercel's nameservers. In the Vercel project → Settings →
Domains, `shadownotes.co` redirects to `www.shadownotes.co`, which serves the site.

## Making a release

```
git tag v1.0.1
git push origin v1.0.1
```

Or Actions → **Release** → Run workflow → type the version (and a title if you
want one). The workflow builds the Windows installer, stamps the version into the
app, and publishes `shadow-notes-setup.exe`, `shadow-notes-<version>-setup.exe`
and `SHA256SUMS.txt` as a release of this repo. A few minutes later it adds
`shadow-notes.apk` (once the Android signing key is in the repository secrets). The site picks it up straight away.
