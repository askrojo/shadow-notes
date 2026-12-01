//! "Open folder in…": opens the notes folder in File Explorer, in a terminal, or in
//! a terminal already running a coding agent, so the agent works on the notes.
//!
//! The page only ever names an entry from the fixed list below. It never sends a
//! command or a path, so it cannot start anything else.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The file manager.
    Files,
    /// A terminal in the folder.
    Terminal,
    /// A command-line agent, started in a terminal in the folder.
    Agent,
    /// An editor that opens the folder as a project.
    Editor,
}

#[derive(Debug, Clone, Serialize)]
pub struct Launcher {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}

struct Known {
    id: &'static str,
    label: &'static str,
    kind: Kind,
    /// The program looked up on PATH. Empty for the built-in entries.
    program: &'static str,
}

const KNOWN: &[Known] = &[
    Known { id: "files", label: FILES_LABEL, kind: Kind::Files, program: "" },
    Known { id: "terminal", label: "Terminal", kind: Kind::Terminal, program: "" },
    Known { id: "claude", label: "Claude Code", kind: Kind::Agent, program: "claude" },
    Known { id: "codex", label: "Codex", kind: Kind::Agent, program: "codex" },
    Known { id: "gemini", label: "Gemini CLI", kind: Kind::Agent, program: "gemini" },
    Known { id: "antigravity", label: "Antigravity", kind: Kind::Editor, program: "antigravity" },
];

#[cfg(windows)]
const FILES_LABEL: &str = "File Explorer";
#[cfg(not(windows))]
const FILES_LABEL: &str = "Files";

/// Finds `program` on PATH, trying the Windows program extensions (`.exe`, `.cmd`…).
fn find_on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    #[cfg(windows)]
    let exts: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
        .split(';')
        .filter(|e| !e.is_empty())
        .map(|e| e.to_ascii_lowercase())
        .collect();
    #[cfg(not(windows))]
    let exts: Vec<String> = vec![String::new()];
    std::env::split_paths(&path).find_map(|dir| {
        exts.iter().map(|ext| dir.join(format!("{program}{ext}"))).find(|p| is_program(p))
    })
}

#[cfg(unix)]
fn is_program(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

#[cfg(not(unix))]
fn is_program(p: &Path) -> bool {
    p.is_file()
}

/// What can open the folder on this computer: always the file manager and a
/// terminal, plus each agent or editor that is installed.
pub fn available() -> Vec<Launcher> {
    KNOWN
        .iter()
        .filter(|k| k.program.is_empty() || find_on_path(k.program).is_some())
        .map(|k| Launcher { id: k.id, label: k.label, kind: k.kind })
        .collect()
}

/// Opens `root` with the launcher called `id`. `open_files` shows a folder in the
/// file manager (the opener plugin does that best).
pub fn launch(id: &str, root: &Path, open_files: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let known = KNOWN.iter().find(|k| k.id == id).ok_or_else(|| format!("unknown launcher: {id}"))?;
    if !root.is_dir() {
        return Err("the notes folder is missing".into());
    }
    match known.kind {
        Kind::Files => open_files(root),
        Kind::Terminal => terminal(root, None),
        Kind::Agent => {
            find_on_path(known.program).ok_or_else(|| format!("{} is not installed (no `{}` on PATH)", known.label, known.program))?;
            terminal(root, Some(known.program))
        }
        Kind::Editor => {
            let exe = find_on_path(known.program).ok_or_else(|| format!("{} is not installed", known.label))?;
            editor(&exe, root)
        }
    }
}

/// A new console window in `root`, running `program` if given. On Windows 11 the
/// console opens in Windows Terminal when that is the default terminal.
#[cfg(windows)]
fn terminal(root: &Path, program: Option<&str>) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let mut cmd = match program {
        // cmd finds `claude.cmd`, `codex.exe` and so on, where PowerShell might refuse
        // an npm `.ps1` shim because of its script policy. `/k` keeps the window
        // open when the agent exits, so its last words can still be read.
        Some(p) => {
            let mut c = Command::new("cmd.exe");
            c.args(["/k", p]);
            c
        }
        None => {
            let mut c = Command::new("powershell.exe");
            c.args(["-NoLogo", "-NoExit"]);
            c
        }
    };
    cmd.current_dir(root).creation_flags(CREATE_NEW_CONSOLE);
    cmd.spawn().map(|_| ()).map_err(|e| format!("could not open a terminal: {e}"))
}

#[cfg(not(windows))]
fn terminal(root: &Path, program: Option<&str>) -> Result<(), String> {
    // For development on Linux and macOS only; the app ships for Windows.
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.args(["-a", "Terminal", "."]);
        c
    } else {
        let mut c = Command::new("x-terminal-emulator");
        if let Some(p) = program {
            c.args(["-e", p]);
        }
        c
    };
    cmd.current_dir(root);
    cmd.spawn().map(|_| ()).map_err(|e| format!("could not open a terminal: {e}"))
}

fn editor(exe: &Path, root: &Path) -> Result<(), String> {
    let mut cmd = Command::new(exe);
    cmd.arg(".").current_dir(root);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Editors put a `.cmd` launcher on PATH; run it without flashing a console.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("could not open the editor: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_terminal_are_always_offered() {
        let ids: Vec<_> = available().into_iter().map(|l| l.id).collect();
        assert_eq!(&ids[..2], ["files", "terminal"]);
    }

    #[test]
    fn unknown_ids_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let err = launch("calc.exe", dir.path(), |_| Ok(())).unwrap_err();
        assert!(err.contains("unknown"), "{err}");
    }

    #[test]
    fn files_uses_the_given_opener() {
        let dir = tempfile::tempdir().unwrap();
        let mut seen = None;
        launch("files", dir.path(), |p| {
            seen = Some(p.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen.as_deref(), Some(dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn programs_are_found_on_path_only_when_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("shadow-test-agent");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        let old = std::env::var_os("PATH");
        std::env::set_var("PATH", dir.path());
        assert!(find_on_path("shadow-test-agent").is_none(), "not executable yet");
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let found = find_on_path("shadow-test-agent");
        if let Some(old) = old {
            std::env::set_var("PATH", old);
        }
        assert_eq!(found.as_deref(), Some(exe.as_path()));
    }
}
