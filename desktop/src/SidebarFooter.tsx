import { useEffect, useRef, useState } from 'react';
import { Trash2, RotateCcw, X, Sun, Moon, FileText, Folder, Settings, Globe, Sparkles, Keyboard, RefreshCw, MonitorSmartphone, Link2 } from 'lucide-react';
import { isAndroid, isMobile, linkCardsOn, setLinkCards } from './platform';
import { parentOf, titleOf, type Trashed } from './vault';
import { currentTheme, applyTheme, type Theme } from './theme';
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
  onShowWelcome: () => void;
  onShowShortcuts: () => void;
  onCheckUpdates: () => void;
  onShowSync: () => void;
  /** The newer version found at start-up, if any. */
  updateReady: string | null;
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
        <SettingsMenu
          onShowWelcome={p.onShowWelcome}
          onShowShortcuts={p.onShowShortcuts}
          onCheckUpdates={p.onCheckUpdates}
          onShowSync={p.onShowSync}
          updateReady={p.updateReady}
        />
      </div>
    </div>
  );
}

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

/** Settings: sync, the browser extension, the welcome tour, shortcuts and updates. */
function SettingsMenu({
  onShowWelcome,
  onShowShortcuts,
  onCheckUpdates,
  onShowSync,
  updateReady,
}: {
  onShowWelcome: () => void;
  onShowShortcuts: () => void;
  onCheckUpdates: () => void;
  onShowSync: () => void;
  updateReady: string | null;
}) {
  const [cards, setCards] = useState(linkCardsOn);
  const [open, setOpen] = useState(false);
  const [extension, setExtension] = useState(false);
  const closeExtension = useRef(() => setExtension(false)).current;
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(() => setOpen(false)).current;
  useDismiss(open, ref, close);

  const item = (Icon: typeof Globe, label: string, action: () => void, extra?: React.ReactNode) => (
    <button
      role="menuitem"
      onClick={() => {
        setOpen(false);
        action();
      }}
    >
      <Icon />
      {label}
      {extra}
    </button>
  );

  return (
    <div className="settings" ref={ref}>
      <button
        className={`icon-btn${open ? ' on' : ''}`}
        onClick={() => setOpen((o) => !o)}
        title={updateReady ? `Settings. shadow notes ${updateReady} is ready to install` : 'Settings'}
        aria-label="Settings"
        aria-haspopup="menu"
        aria-expanded={open}
      >
        <Settings />
        {updateReady && <span className="update-dot" aria-label="Update available" />}
      </button>
      {open && (
        <div className="menu settings-menu" role="menu">
          {item(MonitorSmartphone, 'Sync devices', onShowSync)}
          {!isMobile && item(Globe, 'Browser extension', () => setExtension(true))}
          {!isAndroid && item(Sparkles, 'Welcome tour', onShowWelcome)}
          {!isMobile && item(Keyboard, 'Keyboard shortcuts', onShowShortcuts, <kbd className="menu-kbd">Ctrl /</kbd>)}
          {isMobile &&
            item(
              Link2,
              'Link previews',
              () => {
                setLinkCards(!cards);
                setCards(!cards);
              },
              <span className={`menu-check${cards ? ' on' : ''}`} aria-label={cards ? 'On' : 'Off'}>
                {cards ? 'On' : 'Off'}
              </span>,
            )}
          <div className="menu-sep" />
          {item(
            RefreshCw,
            updateReady ? `Update to ${updateReady}` : 'Check for updates',
            onCheckUpdates,
            updateReady ? <span className="update-dot inline" aria-hidden /> : undefined,
          )}
        </div>
      )}
      {extension && <BrowserExtension onClose={closeExtension} />}
    </div>
  );
}
