# shadow notes

A small, fast notepad for Windows and Android. Every note is a plain `.md` file in one
folder, so your coding agent (Claude Code, Codex, Gemini CLI, Antigravity,
Ollama tools) can read and organise your notes directly. No account, no cloud,
no built-in AI. Your computer and phone sync directly over your own Wi-Fi.

- The app (Windows and Android) and its Chrome extension live in [`desktop/`](desktop/README.md).
- Windows installers are built by the **Desktop app** workflow in GitHub Actions
  (artifact `shadow-windows-installer`).
- Android APKs are built and tested on an emulator by the **Android app** workflow.
- Releases: push a `v*` tag (or run the **Release** workflow) and the Windows installer
  and Android APK are published under [Releases](https://github.com/askrojo/shadow-notes/releases).
- The website (shadownotes.co) is in [`site/`](site/README.md).

## Licence

MIT. See [LICENSE](LICENSE).
