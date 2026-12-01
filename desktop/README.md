# shadow notes (desktop)

A small, fast notepad for Windows. Every note is a plain `.md` file in one
folder, so your coding agent (Claude Code, Codex, Gemini CLI, Antigravity,
Ollama tools) can read and organise your notes directly. No account, no cloud,
no built-in AI.

So far: the app shell, folder storage, rich editor (week 1); tabs, search, drag to move, trash, themes and highlights (week 2); and live updates when an agent edits a note, plus `[[links]]` between notes and an "Open folder in…" button for your agent (week 4). The browser extension saves highlights, pictures, GIFs and videos from web pages into Inbox.

## Working alongside an agent

Open the notes folder in your agent with the terminal button at the bottom of the
sidebar (**Open folder in…**). It lists File Explorer, a terminal, and each agent it
finds installed: Claude Code (`claude`), Codex (`codex`), Gemini CLI (`gemini`) and
Antigravity. An agent opens in a new terminal window already in the folder, where it
reads `AGENTS.md` (Claude Code reads it through `CLAUDE.md`). Then ask it things like
"tidy my Inbox into folders".

The app watches the notes folder. When an agent (or any other program) changes it:

- The sidebar and tabs update by themselves.
- A blue dot marks each note the agent changed, added or moved, in the sidebar and on its tab, until you open it. A closed folder shows the dot when a note inside it has one, so you can follow the agent's work. A note moved or renamed keeps its tab; a note deleted on disk closes its tab, unless it has unsaved typing, which is then saved back.
- The open note reloads in place, keeping your cursor, if you have nothing unsaved.
- If you were typing at the same time, the agent's change is merged with yours when you edited different paragraphs.
- If you both changed the same paragraph, a bar asks: **Keep mine** (the other version goes to the Trash), **Use theirs** (yours goes to the Trash) or **Keep both** (yours is saved as "Note (my edits)"). Closing the note without choosing keeps both.
- Saving never overwrites a change you have not seen: the app only writes a note if the file still holds what it last read.
- Opening a note never rewrites it. Markdown the editor has no button for (tables, front matter, footnotes, images, HTML) is shown as text in a dashed box or as plain text and saved back exactly as it was.
- Undo (`Ctrl+Z`) steps back over an agent's change like any other edit.
- Coming back to the window checks the folder again, in case a change was missed (for example on a network drive).
- Keep the folder in git if you want to review or undo what an agent did; the app ignores `.git`.

## Saving from the browser

The `extension/` folder is a Chrome extension (also runs in Edge and Brave). Select
text, or right-click a picture, GIF, video or link, and choose **Save to Shadow**.

- Everything saved from one article goes into one note, named after the page, in `Inbox`. Each new save goes under a `---` divider, and the article's link stays on the last line as `Source: [link](link)`. That line is how later saves find the note, so moving or renaming it is fine.
- The link is cleaned first: `utm_*`, `fbclid`, `gclid`, `ref` and similar tracking parts, `#:~:text=` highlight anchors and `#` parts are dropped, so the same article shared from different places still lands in one note.
- A highlight or file already in the note is not added again. If the article's note is in the Trash, it is put back first.
- Pictures, GIFs, video and audio files, and links to PDFs and other files are downloaded into `Attachments\<year>-<month>\` (up to 200 MB). Text and pictures selected together are saved together, in page order. A streaming video (YouTube and the like) has no file to download; on YouTube the note gets the video link, which plays in the note. A download the site blocks keeps the picture's web link instead.
- The extension sends nothing to the internet. Chrome hands each save to shadow notes on this computer ("native messaging"): the app registers itself for Chrome, Edge and Brave in the current user's registry every time it starts (and the installer does it too), and Chrome starts it without a window to write the note. That works with the app closed; an open app shows the change straight away.
- If shadow notes can't be reached, the save waits in the extension and goes through later. The toolbar button shows whether saving works and what is waiting.
- To add it: gear at the bottom of the sidebar → **Browser extension** shows the steps and the folder to load (it comes with the app, so it doesn't vanish). For the Chrome Web Store listing, see `extension-store/README.md`.

## Where notes live

- `Documents\Shadow` by default. Set the `SHADOW_DIR` environment variable to use another folder.
- On first run Shadow creates `Inbox\`, `AGENTS.md` and `CLAUDE.md` there. It never overwrites them.
- Deleting moves the note to `.trash\<time>\` inside the folder (with a `.from` file saying where it was), so it can be restored.
- Notes are written atomically (temp file, then rename), so an agent never reads half a file.
- A single line break in a note is kept as a line break (as in Notepad and Obsidian).
- Notes saved by Windows tools with a byte order mark or as UTF-16 open fine (they are saved back as UTF-8); other encodings are refused rather than damaged. Windows line endings are kept.
- Notes over 5 MB are not opened or searched.
- Links and junctions inside the folder that point outside it are not followed, and `node_modules` folders are skipped.
- Pictures, screenshots, videos and files added to notes are copied into `Attachments\<year>-<month>\` and linked from the note with a normal relative Markdown link, so they also show in Obsidian, VS Code and on GitHub. The sidebar hides `Attachments` (it holds no notes). Moving a note in the app fixes its links; trashing a note takes the files only it used along to the Trash, and restoring brings them back.

## Using it

| Action | How |
| --- | --- |
| New note | **New note** at the top of the sidebar, `Ctrl+N` or the + on the tab bar (top level). Hover a folder and click its **+** for a note inside it. |
| New folder | **New folder** at the top (top level), or a folder's ⋯ menu → New subfolder. Type its name straight away. |
| Clean-up | A new note you leave without naming or writing in, or a new folder you leave unnamed and empty, is removed when you open another note, close its tab or make something else. |
| Find a note | `Ctrl+P`, then type words from its name, folder or text |
| Tabs | Every note you open gets a tab. `Ctrl+Tab` / `Ctrl+Shift+Tab` to switch, `Ctrl+W` or middle-click to close. Tabs come back next time. |
| Move | Drag a note or folder onto a folder, or onto empty space for the top level |
| Select several | `Ctrl+click` to add or remove a row, `Shift+click` for a range. Drag any of them to move them all, drop them on **Trash**, press `Delete`, or use **Move to trash** under the list. `Esc` clears. |
| Rename | Edit the title at the top, double-click / `F2` in the sidebar, or the ⋯ menu |
| Delete | Drag onto **Trash** at the bottom of the sidebar, ⋯ menu, right-click, or `Delete`. Open Trash to restore or delete for good. |
| Links | `Ctrl+K` to add. Click a link to see it with Open / Change / Remove, or `Ctrl+click` to open it in your browser. Only web (`http`, `https`) and `mailto:` links open. |
| Links between notes | Type `[[` and pick a note (Enter or Tab), or write `[[Note name]]`. `Ctrl+click` opens it; a dimmed link names a note that does not exist yet, and `Ctrl+click` creates it next to the current note. |
| Open in your agent | The gear at the bottom of the sidebar → Open notes folder in: File Explorer, a terminal, or an installed agent (Claude Code, Codex, Gemini CLI, Antigravity) |
| Pictures and screenshots | Paste (`Ctrl+V`) or drag them into a note, or use the paperclip in the toolbar. Click to select (`Delete` removes it from the note; the file stays in `Attachments`), double-click to see full size, drag the round handle to resize. Hovering shows full size and remove buttons. Pasting with no note open puts it in a new note in `Inbox`. |
| Videos, audio, PDFs and other files | The same way. Videos and audio play in the note. A PDF opens inside the note when you click its card (click again to close); its buttons open it in your PDF app or show it in its folder. Other files open in their usual app. Files over 200 MB are refused. |
| Link cards | Paste a web link on an empty line and it shows the page's title and picture. A YouTube card plays the video in the note when clicked (from youtube-nocookie.com); its button opens it on YouTube. The gear at the bottom of the sidebar turns previews off. |
| Theme | Sun/moon switch at the bottom of the sidebar (follows Windows until you pick one) |
| Save | Automatic as you type; `Ctrl+S` saves immediately |
| Format | The toolbar above the note, or the shortcuts shown when you hover a button |
| Highlight | The highlighter in the toolbar: yellow, green or pink (`Ctrl+Shift+H` for yellow). Yellow is saved as `==text==`; green and pink as `<mark data-color="green">text</mark>`. |

Markdown shortcuts work as you type: `#` headings, `-` lists, `1.` numbered
lists, `>` quotes, ``` ``` ``` code blocks, `**bold**`, `*italic*`, `==highlight==`.

The window draws its own title bar (logo, name, tabs, and the minimise /
maximise / close buttons). Drag empty space in it to move the window;
double-click to maximise.

## Developing

Needs Node 22 and Rust (stable). On Windows also the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) (WebView2 ships with Windows 11).

```sh
cd desktop
npm install
npm run tauri dev      # the desktop app
npm run dev            # UI only, in a browser, with an in-memory folder
npm test               # Markdown round-trip and merge tests
cd src-tauri && cargo test   # folder storage and folder watch tests
npm run tauri build    # Windows installer in src-tauri/target/release/bundle/
```

Every push to a pull request also builds a Windows installer in GitHub Actions
(the **shadow-windows-installer** artifact on the run).

## Layout

- `src-tauri/src/vault.rs`: the folder store. All paths from the UI are checked to stay inside the Shadow folder and out of hidden folders, including through links on disk.
- `src-tauri/src/watch.rs`: watches the folder and tells the page what changed.
- `src-tauri/src/attachments.rs`: saving pasted files into `Attachments/`, finding the file a link points to, fixing links when notes move, and taking files along to the Trash.
- `src-tauri/src/preview.rs`: link cards. The app (not the window) fetches the page once, never from addresses on this computer or the local network, and caches it outside the notes folder.
- `src-tauri/src/launch.rs`: "Open folder in…". The page can only name an entry from its fixed list, never a command.
- `src-tauri/src/lib.rs`: the commands the page can call, and a guard that keeps the window on the app (other pages open in the browser).
- `src-tauri/templates/`: the `AGENTS.md` and `CLAUDE.md` written on first run.
- `src/highlight.ts`: the three-colour highlighter and how it is written to Markdown.
- `src/extensions.ts`: the TipTap editor setup. Anything added here must survive a Markdown round trip (see `src/markdown.test.ts`).
- `src/vault.ts`: the typed bridge to Rust, plus the in-memory folder used in the browser. In the browser preview, `shadowAgent.write("Welcome.md", "…")` in the console plays an agent editing a note.
- `src/NoteEditor.tsx`: loading, saving, reloading and merging one note.
- `src/media.ts`: pictures, videos, file cards and link cards in the editor, and how they are written as Markdown (see `src/media.test.ts`).
- `src/merge.ts`: the line-by-line three-way merge used when you and an agent edit the same note.
- `src/fidelity.ts`: keeps tables, front matter, footnotes and images as written, and escapes text only where Markdown needs it.
- `src/wikilinks.ts`, `src/WikilinkMenu.tsx`: `[[links]]` between notes.
