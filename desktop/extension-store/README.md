# Publishing the extension to the Chrome Web Store

Listed in the store, the extension updates itself and is never switched off when
Chrome updates. "Unlisted" means only people with the link can find it.

## One-time setup (Rohit)

1. Go to the [Chrome Web Store developer dashboard](https://chrome.google.com/webstore/devconsole)
   with the Google account that should own the listing, accept the agreement and pay
   the one-time $5 registration fee.
2. Put [privacy.md](privacy.md) somewhere public (the store needs a link). Once the
   repository is public, the GitHub link to this file works.

## Each release

1. Get `shadow-notes-extension.zip`: from the `shadow-extension-zip` artifact of the
   **Desktop app** workflow run, or by running `node scripts/pack-extension.mjs` in
   `desktop/`. It is the `extension/` folder without the manifest's `key`.
2. Dashboard → **New item** (or the existing item → **Package** → **Upload new
   package**) → upload the zip.
3. **Store listing**: copy the text from [listing.md](listing.md); add the screenshots
   in this folder (1280×800).
4. **Privacy**: paste the single purpose and permission reasons from
   [listing.md](listing.md), tick "does not collect user data", add the privacy link.
5. **Distribution**: Visibility **Unlisted**. Submit for review (usually a few days).

## After the first approval

Done: listed as "Save to Shadow", ID `bncglcbmoijckdeljokkgcnbelgggjfo`, in the app since 1.3.3.

The store gives the extension a new ID (32 letters, in the item's URL). Add it to
`EXTENSION_IDS` in `src-tauri/src/browsers.rs` and set `STORE_URL` there, so the app
lets the store copy save and the Browser extension panel links to the store. Release
the app; the folder copy keeps working as well.

The same zip can go to [Edge Add-ons](https://partner.microsoft.com/dashboard/microsoftedge)
(free) if you want a listing there too; its ID then goes in `EXTENSION_IDS` as well.
