# shadownotes.co

The landing page for shadow notes: one static page (`index.html` + `logo.svg`),
no build step, hosted on Vercel (project root directory `site`, framework "Other").

The Download buttons point straight at the current release files
(`releases/download/v1.3.3/shadow-notes-1.3.3-setup.exe` and `shadow-notes-1.3.3.apk`).
The page also asks GitHub for the latest release; if a newer one has a `*setup.exe`
(and `*.apk`), the buttons switch to those files and the version and size update.
If that call fails, the v1.3.3 links still work. Bump them in `index.html` on each release.
On a phone, the top button downloads the APK.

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
