# shadow notes

A small, fast notepad for Windows and Android. Every note is a plain `.md` file in one
folder, so your coding agent (Claude Code, Codex, Gemini CLI, Antigravity,
Ollama tools) can read and organise your notes directly. No account, no cloud,
no built-in AI. Your computer and phone sync directly over your own Wi-Fi.

[![shadow notes in 45 seconds: watch the video on YouTube](docs/explainer-poster.png)](https://youtu.be/kDYGcGUjVXg)

*What shadow notes does, in 45 seconds. Click the picture to watch it on
[YouTube](https://youtu.be/kDYGcGUjVXg), or [download the video](site/explainer.mp4).*

Download the latest version for Windows or Android from
[Releases](https://github.com/askrojo/shadow-notes/releases/latest).

- The app (Windows and Android) and its Chrome extension live in [`desktop/`](desktop/README.md).
- Windows installers are built by the **Desktop app** workflow in GitHub Actions
  (artifact `shadow-windows-installer`).
- Android APKs are built and tested on an emulator by the **Android app** workflow.
- Releases: push a `v*` tag (or run the **Release** workflow) and the Windows installer
  and Android APK are published under [Releases](https://github.com/askrojo/shadow-notes/releases).
- The website (shadownotes.co) is in [`site/`](site/README.md).

## Questions or ideas?

shadow notes is made by Rohit Joshi. If you have a question, found a bug or want
to share an idea, connect with me on [LinkedIn](https://www.linkedin.com/in/askrojo/)
or write to [rohit@ramme.digital](mailto:rohit@ramme.digital). Bugs and feature
requests are also welcome as [GitHub issues](https://github.com/askrojo/shadow-notes/issues).

## Licence

MIT. See [LICENSE](LICENSE).
