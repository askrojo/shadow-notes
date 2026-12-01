import { useEffect, useRef, useState } from 'react';
import { Trash2, RotateCcw, X, Sun, Moon, FileText, Folder, FolderOpen, SquareTerminal, Bot, Code, Settings, Globe, Sparkles, Keyboard } from 'lucide-react';
import { vault, parentOf, titleOf, type Launcher, type Trashed } from './vault';
import { currentTheme, applyTheme, type Theme } from './theme';
import { linkPreviewsOn, setLinkPreviews } from './media';
import { BrowserExtension } from './BrowserExtension';
import { ago } from './time';

type Props = {
  trash: Trashed[];
  open: boolean;
  onToggle: () => void;
  dropActive: boolean;
  dropProps: Record<string, unknown>;
  onRestore: (id: string) => void;
  onDeleteForever: (id: string) => void;
  onEmpty: () => void;
  onOpenFolderIn: (id: string) => void;
  onShowWelcome: () => void;
  onShowShortcuts: () => void;
};

/** Bottom of the sidebar: the trash (drop things on it to delete them), the theme switch and settings. */
export function SidebarFooter(p: Props) {
  // Permanent deletes need a second click on the same button.
  const [armed, setArmed] = useState<string | null>(null);
  const [theme, setTheme] = useState<Theme>(currentTheme);
  const foot = useRef<HTMLDivElement>(null);

  // The open trash closes on a click anywhere else, or Esc. Dropping a note on
  // the Trash button still works while it is closed.
  const { open, onToggle } = p;
  useEffect(() => {
    if (!open) return;
    const onEvent = (ev: Event) => {
      if (ev instanceof KeyboardEvent ? ev.key === 'Escape' : !foot.current?.contains(ev.target as Node)) onToggle();
    };
    window.addEventListener('mousedown', onEvent);
    window.addEventListener('keydown', onEvent);
    return () => {
      window.removeEventListener('mousedown', onEvent);
      window.removeEventListener('keydown', onEvent);
    };
  }, [open, onToggle]);

  const flip = () => {
    const next = theme === 'dark' ? 'light' : 'dark';
    applyTheme(next);
    setTheme(next);
  };

  return (
    <div className="sidebar-foot" ref={foot}>
      {/* Always drawn, so it can fold open and shut smoothly; inert while shut. */}
      <div className={`collapse${p.open ? ' open' : ''}`} inert={!p.open}>
        <div>
          <div className="trash-panel">
            {p.trash.length === 0 ? (
              <p className="trash-empty">Trash is empty. Drag a note here to delete it.</p>
            ) : (
              <>
                <ul>
                  {p.trash.map((t) => (
                    <li
                      key={t.id}
                      title={`Was in: ${parentOf(t.original) || 'top level'}\nDeleted ${new Date(t.deletedAt).toLocaleString()}`}
                    >
                      {t.kind === 'folder' ? <Folder className="icon" /> : <FileText className="icon" />}
                      <span className="trash-name">{titleOf(t.original)}</span>
                      <span className="trash-when">{ago(t.deletedAt)}</span>
                      <button className="icon-btn small" title="Restore" aria-label={`Restore ${titleOf(t.original)}`} onClick={() => p.onRestore(t.id)}>
                        <RotateCcw />
                      </button>
                      <button
                        className={`icon-btn small${armed === t.id ? ' armed' : ''}`}
                        title={armed === t.id ? 'Click again to delete for good' : 'Delete for good'}
                        aria-label={`Delete ${titleOf(t.original)} for good`}
                        onMouseLeave={() => setArmed((a) => (a === t.id ? null : a))}
                        onClick={() => (armed === t.id ? (setArmed(null), p.onDeleteForever(t.id)) : setArmed(t.id))}
                      >
                        <X />
                      </button>
                    </li>
                  ))}
                </ul>
                <button
                  className={`empty-trash${armed === '*' ? ' armed' : ''}`}
                  onMouseLeave={() => setArmed((a) => (a === '*' ? null : a))}
                  onClick={() => (armed === '*' ? (setArmed(null), p.onEmpty()) : setArmed('*'))}
                >
                  {armed === '*' ? 'Click again to empty for good' : 'Empty trash'}
                </button>
              </>
            )}
          </div>
        </div>
      </div>
      <div className="foot-row">
        <button
          className={`trash-btn${p.open ? ' on' : ''}${p.dropActive ? ' drop' : ''}`}
          onClick={p.onToggle}
          title="Trash: drag notes here to delete them"
          {...p.dropProps}
        >
          <Trash2 aria-hidden />
          <span>Trash</span>
          {p.trash.length > 0 && <span className="count">{p.trash.length}</span>}
        </button>
        <button
          className="icon-btn"
          onClick={flip}
          title={theme === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'}
          aria-label={theme === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'}
        >
          {theme === 'dark' ? <Sun /> : <Moon />}
        </button>
        <SettingsMenu onOpenFolderIn={p.onOpenFolderIn} onShowWelcome={p.onShowWelcome} onShowShortcuts={p.onShowShortcuts} />
      </div>
    </div>
  );
}

const launcherIcon = { files: FolderOpen, terminal: SquareTerminal, agent: Bot, editor: Code } as const;

/** Closes a popup menu on Escape, a click outside it, or leaving the window. */
function useDismiss(open: boolean, ref: React.RefObject<HTMLDivElement | null>, close: () => void) {
  useEffect(() => {
    if (!open) return;
    const onEvent = (ev: Event) => {
      if (ev instanceof KeyboardEvent ? ev.key === 'Escape' : !ref.current?.contains(ev.target as Node)) close();
    };
    window.addEventListener('keydown', onEvent);
    window.addEventListener('mousedown', onEvent);
    window.addEventListener('blur', close);
    return () => {
      window.removeEventListener('keydown', onEvent);
      window.removeEventListener('mousedown', onEvent);
      window.removeEventListener('blur', close);
    };
  }, [open, ref, close]);
}

/**
 * Settings: open the notes folder in File Explorer, a terminal or an installed
 * coding agent (Claude Code, Codex, Gemini CLI, Antigravity), and link previews.
 * There is no "send to agent": the agent works on the folder itself.
 */
function SettingsMenu({
  onOpenFolderIn,
  onShowWelcome,
  onShowShortcuts,
}: {
  onOpenFolderIn: (id: string) => void;
  onShowWelcome: () => void;
  onShowShortcuts: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [launchers, setLaunchers] = useState<Launcher[] | null>(null);
  const [previews, setPreviews] = useState(linkPreviewsOn);
  const [extension, setExtension] = useState(false);
  const closeExtension = useRef(() => setExtension(false)).current;
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(() => setOpen(false)).current;
  useDismiss(open, ref, close);

  // Looked up each time, so an agent installed while the app is open shows up.
  const toggle = () => {
    if (!open) void vault.launchers().then(setLaunchers, () => setLaunchers([]));
    setOpen((o) => !o);
  };

  return (
    <div className="open-in settings" ref={ref}>
      <button
        className={`icon-btn${open ? ' on' : ''}`}
        onClick={toggle}
        title="Settings, and open the notes folder in your coding agent"
        aria-label="Settings"
        aria-haspopup="menu"
        aria-expanded={open}
      >
        <Settings />
      </button>
      {open && (
        <div className="menu open-in-menu settings-menu" role="menu">
          <p className="menu-label">Open notes folder in</p>
          {(launchers ?? []).map((l) => {
            const Icon = launcherIcon[l.kind] ?? SquareTerminal;
            return (
              <button
                key={l.id}
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  onOpenFolderIn(l.id);
                }}
              >
                <Icon />
                {l.label}
              </button>
            );
          })}
          {launchers && !launchers.some((l) => l.kind === 'agent' || l.kind === 'editor') && (
            <p className="menu-note">No coding agent found. Install Claude Code, Codex or Gemini CLI and it shows up here.</p>
          )}
          <button
            role="menuitem"
            className="menu-section"
            onClick={() => {
              setOpen(false);
              setExtension(true);
            }}
          >
            <Globe />
            Browser extension
          </button>
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onShowWelcome();
            }}
          >
            <Sparkles />
            Welcome tour
          </button>
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onShowShortcuts();
            }}
          >
            <Keyboard />
            Keyboard shortcuts
            <kbd className="menu-kbd">Ctrl /</kbd>
          </button>
          <label className="switch-row">
            <span>
              <span className="switch-title">Link previews</span>
              <span className="menu-note">Title and picture for links on their own line</span>
            </span>
            <input
              type="checkbox"
              role="switch"
              checked={previews}
              onChange={(e) => {
                setLinkPreviews(e.target.checked);
                setPreviews(e.target.checked);
              }}
            />
          </label>
        </div>
      )}
      {extension && <BrowserExtension onClose={closeExtension} />}
    </div>
  );
}
