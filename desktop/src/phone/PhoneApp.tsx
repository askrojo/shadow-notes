// The phone and tablet app (plan M4): Home (a list of notes grouped by date, with
// folder chips), the drawer (opened only from ☰), and the note. Under 600dp one
// pane; 600-839dp one centred column; 840dp and up the list and the note side by
// side (plan W4, mockup 11).
//
// Back closes what is on top first: a sheet, search, the drawer, a panel, then
// (one pane) the open note. On Home, and always in two panes, it leaves the app;
// it never clears the note in the right pane.

import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { ArrowLeft, Check, ChevronRight, Download, ExternalLink, Folder, FolderInput, FolderOpen, FolderPlus, Folders, Inbox, Menu, MoreVertical, NotebookText, Plus, RefreshCw, RotateCcw, Search as SearchIcon, Settings, Trash2 } from 'lucide-react';
import { vault, openLink, isInboxFolder, type HomeData, type HomeRow, type Trashed, type Update } from '../vault';
import { onBack, onShare, onLeave, saveShare, reportFirstRow, reportUi, haptic, mark, appVersion } from '../android';
import { isAndroid } from '../platform';
import { chooseTheme, themeChoice, type ThemeChoice } from '../theme';
import PhoneSearch from './Search';
import { sync, syncSummary, conflictMessage, type SyncStatus } from '../sync';
import type { EditorHandle, SaveState } from '../NoteEditor';
import {
  layoutItems,
  notesIn,
  parentOf,
  rowTime,
  daysLeft,
  titleOf,
  topFolders,
  recentFolders,
  shellSignature,
  sessionFolders,
  matchFolders,
  CHIP_FOLDERS,
  DRAWER_FOLDERS,
  visibleItems,
  widthClass,
  isInbox,
  type FolderInfo,
  type Item,
} from './layout';

const NoteEditor = lazy(() => import('../NoteEditor').then((m) => ({ default: m.NoteEditor })));
const SyncPanel = lazy(() => import('../SyncPanel').then((m) => ({ default: m.SyncPanel })));

type Open = { path: string; focus: 'title' | 'body'; session: number };
type Snack = { id: number; text: string; undo?: () => void };
type Sheet =
  | { kind: 'newFolder' }
  | { kind: 'deleteFolder'; folder: FolderInfo }
  | { kind: 'emptyTrash' }
  /** A note's actions: from a long press on its row, or ⋮ in the open note. */
  | { kind: 'note'; path: string; step: 'menu' | 'move' };
type Panel = 'trash' | 'settings' | 'sync' | 'folders';

function useWindowSize(): { width: number; height: number } {
  const [size, setSize] = useState(() => ({ width: window.innerWidth, height: window.innerHeight }));
  useEffect(() => {
    const on = () => setSize((s) => (s.width === window.innerWidth && s.height === window.innerHeight ? s : { width: window.innerWidth, height: window.innerHeight }));
    window.addEventListener('resize', on);
    return () => window.removeEventListener('resize', on);
  }, []);
  return size;
}

/** Minutes tick on ("Synced 2 min ago", today's grouping after midnight). */
function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(t);
  }, []);
  return now;
}

let snackIds = 0;

export default function PhoneApp() {
  const { width, height } = useWindowSize();
  /** A phone on its side: with the keyboard up the note gets the short layout (plan W5). */
  const short = height < 500;
  const wc = widthClass(width);
  const twoPane = wc === 'expanded';
  const now = useNow();

  const [data, setData] = useState<HomeData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState('');
  const [drawer, setDrawer] = useState(false);
  const [open, setOpen] = useState<Open | null>(null);
  const [panel, setPanel] = useState<Panel | null>(null);
  /** The panel just closed, kept a moment so it can slide away instead of vanishing. */
  const [leaving, setLeaving] = useState<Panel | null>(null);
  // Set while rendering, not in an effect: an effect runs after the frame is drawn,
  // so the panel would vanish for a frame and then come back to slide away (a
  // flicker on the way back from Trash and Settings), and it would come back
  // remounted, its list empty again.
  const [lastPanel, setLastPanel] = useState<Panel | null>(null);
  if (lastPanel !== panel) {
    setLastPanel(panel);
    if (lastPanel && lastPanel !== 'sync') setLeaving(lastPanel);
  }
  useEffect(() => {
    if (!leaving) return;
    const t = window.setTimeout(() => setLeaving((l) => (l === leaving ? null : l)), 220);
    return () => window.clearTimeout(t);
  }, [leaving]);
  /** Screens fade in as they change, but not on the way in: the first screen (and
      the saved one shown before it) must not blink. */
  const [motion, setMotion] = useState(false);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState('');
  /** The open note came from search (one pane): Back from it goes back to the results. */
  const fromSearch = useRef(false);
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [snack, setSnack] = useState<Snack | null>(null);
  /** Notes and folders just sent to the Trash, hidden before the listing catches up. */
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [save, setSave] = useState<SaveState>('saved');
  const [syncState, setSyncState] = useState<SyncStatus | null>(null);
  useEffect(() => {
    if (!data || motion) return;
    const t = window.setTimeout(() => setMotion(true), 600);
    return () => window.clearTimeout(t);
  }, [data, motion]);
  // Sync devices opens at once the first time too: its code loads while the app is idle.
  useEffect(() => {
    if (!data) return;
    const t = window.setTimeout(() => void import('../SyncPanel').catch(() => undefined), 1500);
    return () => window.clearTimeout(t);
  }, [!data]);
  const editorRef = useRef<EditorHandle | null>(null);
  /** New notes nobody has written in yet: removed again when left empty. */
  const fresh = useRef<Set<string>>(new Set());
  const session = useRef(0);

  const say = useCallback((text: string, undo?: () => void) => setSnack({ id: ++snackIds, text, undo }), []);
  useEffect(() => {
    if (!snack) return;
    const t = window.setTimeout(() => setSnack((s) => (s?.id === snack.id ? null : s)), snack.undo ? 6000 : 4000);
    return () => window.clearTimeout(t);
  }, [snack]);
  // A sheet asks for a decision: a snack left over from before would cover its buttons.
  useEffect(() => {
    if (sheet) setSnack(null);
  }, [sheet]);

  // ---- The listing (plan W1: rescan on start, resume, after changes; incremental on the Rust side) ----
  const loading = useRef(false);
  const marked = useRef(false);
  const again = useRef(false);
  const refresh = useCallback(async () => {
    if (loading.current) {
      again.current = true;
      return;
    }
    loading.current = true;
    try {
      do {
        again.current = false;
        if (!marked.current) mark('home asked');
        const d = await vault.home();
        if (!marked.current) mark(`home answered (${d.notes.length} notes)`);
        marked.current = true;
        setData(d);
        setError(null);
      } while (again.current);
    } catch (e) {
      setError(String(e));
    } finally {
      loading.current = false;
    }
  }, []);

  useEffect(() => {
    mark('app mounted');
    void refresh();
    const onVisible = () => document.visibilityState === 'visible' && void refresh();
    document.addEventListener('visibilitychange', onVisible);
    let pending: number | undefined;
    const soon = () => {
      window.clearTimeout(pending);
      pending = window.setTimeout(() => void refresh(), 150);
    };
    const stopChange = vault.onChange(soon);
    const stopPreviews = vault.onHomePreviews(soon);
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      stopChange();
      stopPreviews();
      window.clearTimeout(pending);
    };
  }, [refresh]);

  useEffect(() => {
    const load = () => void sync.status().then(setSyncState, () => undefined);
    load();
    const stop = sync.onChange(() => {
      load();
      void refresh();
    });
    const t = window.setInterval(load, 30_000);
    return () => {
      stop();
      window.clearInterval(t);
    };
  }, [refresh]);

  const notes = useMemo(() => (data ? data.notes.filter((n) => !hidden.has(n.path) && ![...hidden].some((h) => n.path.startsWith(h + '/'))) : []), [data, hidden]);
  /** When each folder was last picked in the app (path -> ms): with its newest note, what makes it recent. */
  const [picks, setPicks] = useState<Record<string, number>>(readPicks);
  /** Shows a folder's notes (or all, ''), and remembers it was used. */
  const pickFolder = (path: string) => {
    setFilter(path);
    if (!path) return;
    setPicks((p) => {
      const next = { ...p, [path]: Date.now() };
      try {
        localStorage.setItem(PICKS_KEY, JSON.stringify(next));
      } catch {
        /* not kept: the folder is still shown now */
      }
      return next;
    });
  };
  const folders = useMemo(() => (data ? topFolders(notes, data.folders.filter((f) => !hidden.has(f) && ![...hidden].some((h) => f.startsWith(h + '/')))) : []), [data, notes, hidden]);
  const inboxes = folders.filter((f) => isInbox(f.path));
  const others = folders.filter((f) => !isInbox(f.path));
  const chipsRef = useRef<HTMLDivElement>(null);
  // The chip of the folder on screen is scrolled into sight (one picked from All folders can be the last).
  useEffect(() => {
    const on = chipsRef.current?.querySelector<HTMLElement>('.ph-chip.on');
    if (on && chipsRef.current) {
      const box = chipsRef.current;
      if (on.offsetLeft < box.scrollLeft || on.offsetLeft + on.offsetWidth > box.scrollLeft + box.clientWidth) {
        const left = Math.max(0, on.offsetLeft - 16);
        if (typeof box.scrollTo === 'function') box.scrollTo({ left, behavior: 'smooth' });
        else box.scrollLeft = left;
      }
    }
  }, [filter, data]);
  // The chips and the drawer's folders keep one order while the app is open
  // (sessionFolders): switching folders never reshuffles them.
  const chipOrder = useRef<string[] | null>(null);
  /** How far each list (all notes, or a folder) was scrolled, kept while the app is open. */
  const listScrolls = useRef(new Map<string, number>());
  const drawerOrder = useRef<string[] | null>(null);
  const chipFolders = useMemo(() => {
    if (!data) return [];
    chipOrder.current = sessionFolders(chipOrder.current, folders, picks, CHIP_FOLDERS, filter);
    return chipOrder.current.map((p) => folders.find((f) => f.path === p)!).filter(Boolean);
  }, [data, folders, picks, filter]);
  const drawerFolders = useMemo(() => {
    if (!data) return [];
    drawerOrder.current = sessionFolders(drawerOrder.current, folders, picks, DRAWER_FOLDERS, filter);
    return drawerOrder.current.map((p) => folders.find((f) => f.path === p)!).filter(Boolean);
  }, [data, folders, picks, filter]);
  const shown = useMemo(() => notesIn(notes, filter), [notes, filter]);
  const allPaths = useMemo(() => notes.map((n) => n.path), [notes]);
  useEffect(() => {
    if (filter && data && !folders.some((f) => f.path === filter)) setFilter('');
  }, [filter, folders, data]);

  // The cold start's end: the first row (or the empty state) is on screen. The
  // saved first screen (public/shell.js) goes once the live Home is drawn.
  useEffect(() => {
    if (!data) return;
    requestAnimationFrame(() =>
      window.setTimeout(() => {
        reportFirstRow(data.notes.length);
        const shell = document.getElementById('shadow-shell');
        if (!shell) return;
        const replace = () => {
          // How far the live Home is from the picture (the device check wants 0 px).
          mark(`saved first screen replaced (${shellDrift(shell, rootRef.current)})`);
          shell.remove();
        };
        // The bars' sizes come from Android a moment after the page starts; until
        // then the live Home sits too high, so the picture stays until they're in.
        if (isAndroid && !document.documentElement.style.getPropertyValue('--inset-top')) {
          let done = false;
          const go = () => {
            if (done) return;
            done = true;
            window.removeEventListener('shadow-insets', go);
            requestAnimationFrame(replace);
          };
          window.addEventListener('shadow-insets', go);
          window.setTimeout(go, 400);
        } else replace();
      }, 0),
    );
  }, [data]);

  // ---- Notes ----
  const flush = () => editorRef.current?.flush() ?? Promise.resolve();

  /**
   * Removes the note just left if it was made here, never named, and has no text
   * (plan M5: empty notes are discarded). The folder's own check keeps any note
   * with text in it.
   */
  const tidy = async (path: string | undefined) => {
    if (!path || !fresh.current.has(path)) return;
    fresh.current.delete(path);
    try {
      if (await vault.discard(path)) void refresh();
    } catch {
      /* kept */
    }
  };

  const openNote = async (path: string, focus: 'title' | 'body' = 'body', viaSearch = false) => {
    setDrawer(false);
    // Two panes: the results stay on the left. One pane: the note takes the screen,
    // and Back returns to the results.
    fromSearch.current = viaSearch && !twoPane;
    if (!viaSearch || !twoPane) setSearching(false);
    if (open?.path === path) return;
    const before = open?.path;
    await editorRef.current?.close().catch(() => undefined);
    setOpen({ path, focus, session: ++session.current });
    void tidy(before);
  };

  const closeNote = async () => {
    const before = open?.path;
    await editorRef.current?.close().catch(() => undefined);
    setOpen(null);
    if (fromSearch.current) {
      fromSearch.current = false;
      setSearching(true);
    }
    await tidy(before);
    void refresh();
  };

  const newNote = async () => {
    setDrawer(false);
    setSearching(false);
    fromSearch.current = false;
    try {
      const path = await vault.createNote(filter, 'Untitled');
      fresh.current.add(path);
      void refresh();
      await openNote(path, 'title');
    } catch (e) {
      console.warn(`new note: ${String(e)}`);
      say(`Couldn't make a note: ${String(e)}`);
    }
  };

  const rename = async (path: string, title: string) => {
    fresh.current.delete(path);
    try {
      await flush();
      const to = await vault.rename(path, title);
      setOpen((o) => (o && o.path === path ? { ...o, path: to } : o));
      void refresh();
    } catch (e) {
      say(String(e));
    }
  };

  const moveNote = async (path: string, folder: string) => {
    setSheet(null);
    if (parentOf(path) === folder) return;
    try {
      if (open?.path === path) await flush();
      fresh.current.delete(path);
      const to = await vault.move(path, folder);
      haptic('confirm');
      setOpen((o) => (o && o.path === path ? { ...o, path: to } : o));
      await refresh();
      say(`Moved “${titleOf(path)}” to ${folder}.`, async () => {
        try {
          const back = await vault.move(to, parentOf(path));
          setOpen((o) => (o && o.path === to ? { ...o, path: back } : o));
          await refresh();
        } catch (e) {
          say(`Couldn't move it back: ${String(e)}`);
        }
      });
    } catch (e) {
      say(`Couldn't move it: ${String(e)}`);
    }
  };

  /** The newest Trash item that was at `original`, for Undo. */
  const trashId = async (original: string): Promise<string | null> => {
    const items: Trashed[] = await vault.trash().catch(() => []);
    return items.find((t) => t.original === original)?.id ?? null;
  };

  const hide = (p: string, on: boolean) =>
    setHidden((s) => {
      const next = new Set(s);
      if (on) next.add(p);
      else next.delete(p);
      return next;
    });

  const undoTrash = (path: string, id: string | null, label: string) => async () => {
    if (!id) return;
    try {
      await vault.restore(id);
      haptic('confirm');
      await refresh();
      hide(path, false);
      say(`Restored ${label}.`);
    } catch (e) {
      say(`Couldn't restore: ${String(e)}`);
    }
  };

  const trashNote = async (path: string) => {
    hide(path, true);
    haptic('confirm');
    try {
      if (open?.path === path) {
        await editorRef.current?.flush().catch(() => undefined);
        setOpen(null);
      }
      fresh.current.delete(path);
      await vault.remove(path);
      const id = await trashId(path);
      await refresh();
      hide(path, false);
      const label = `“${titleOf(path)}”`;
      say(`Moved ${label} to Trash.`, id ? undoTrash(path, id, label) : undefined);
    } catch (e) {
      hide(path, false);
      say(`Couldn't move it to Trash: ${String(e)}`);
    }
  };

  const deleteFolder = async (f: FolderInfo) => {
    setSheet(null);
    if (isInboxFolder(f.path)) return;
    setDrawer(false);
    hide(f.path, true);
    try {
      if (open && (open.path.startsWith(f.path + '/'))) {
        await editorRef.current?.flush().catch(() => undefined);
        setOpen(null);
      }
      if (filter === f.path) setFilter('');
      await vault.remove(f.path);
      const id = await trashId(f.path);
      await refresh();
      hide(f.path, false);
      const label = `“${f.name}”`;
      const what = f.count === 1 ? ' and its note' : f.count > 1 ? ` and its ${f.count} notes` : '';
      say(`Moved ${label}${what} to Trash.`, id ? undoTrash(f.path, id, label) : undefined);
    } catch (e) {
      hide(f.path, false);
      say(`Couldn't delete the folder: ${String(e)}`);
    }
  };

  const newFolder = async (name: string) => {
    setSheet(null);
    try {
      const path = await vault.createFolder('', name.trim() || 'New folder');
      await refresh();
      pickFolder(path);
      setDrawer(false);
      setPanel((p) => (p === 'folders' ? null : p));
    } catch (e) {
      say(`Couldn't make the folder: ${String(e)}`);
    }
  };

  // ---- Android: shares, Back, and what the tests read ----
  const pendingAction = useRef<'new' | 'search' | null>(null);
  const actionRef = useRef<() => void>(() => {});
  actionRef.current = () => {
    const action = pendingAction.current;
    if (!action) return;
    pendingAction.current = null;
    console.info(`shortcut: ${action}`);
    setSheet(null);
    setPanel(null);
    setDrawer(false);
    if (action === 'new') {
      void newNote();
    } else {
      void (async () => {
        if (open && !twoPane) await closeNote();
        fromSearch.current = false;
        setSearching(true);
      })();
    }
  };
  useEffect(() => {
    if (data) actionRef.current();
  }, [data]);
  const shareRef = useRef<(s: Parameters<Parameters<typeof onShare>[0]>[0]) => void>(() => {});
  shareRef.current = (shared) => {
    // The launcher's shortcuts (plan M9): New note, or Search. They wait for Home's
    // first listing, so a start straight into one finds the notes folder open.
    if (shared.action) {
      pendingAction.current = shared.action;
      if (data) actionRef.current();
      return;
    }
    // The share sheet saved it already; Open shows the note.
    if (shared.open) {
      const path = shared.open;
      void refresh().then(() => openNote(path), (e) => say(String(e)));
      return;
    }
    void saveShare(shared).then(
      async (o) => {
        await refresh();
        await openNote(o.note);
        say(o.warnings[0] ?? `Saved to “${titleOf(o.note)}”.`);
      },
      (e) => say(`Couldn't save what was shared: ${String(e)}`),
    );
  };
  useEffect(() => onShare((s) => shareRef.current(s), () => setPanel('sync')), []);
  // A sync that kept both versions of some notes says so once (plan W3).
  useEffect(() => {
    sync.setOffset(-new Date().getTimezoneOffset()).catch(() => undefined);
    return sync.onConflicts((n) => say(conflictMessage(n)));
  }, [say]);

  const backRef = useRef<() => boolean>(() => false);
  backRef.current = () => {
    if (sheet) setSheet(null);
    else if (searching) setSearching(false);
    else if (drawer) setDrawer(false);
    else if (panel) setPanel(null);
    else if (open && !twoPane) void closeNote();
    else return false;
    return true;
  };
  useEffect(() => onBack(() => backRef.current()), []);
  useEffect(() => {
    if (!sheet && !drawer) return;
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && backRef.current();
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [sheet, drawer]);

  // Save when the app leaves the screen: Android's onPause, hidden, or unloaded (plan M5).
  useEffect(
    () =>
      onLeave(() => {
        if (!editorRef.current) return;
        // Logged, so the device checks show the save on leaving went through.
        mark('leaving: saving the open note');
        void flush().then(
          () => mark('leaving: saved'),
          (e) => mark(`leaving: not saved (${String(e)})`),
        );
      }),
    [],
  );

  const rootRef = useRef<HTMLDivElement>(null);
  const screen = panel ?? (open && !twoPane ? 'note' : 'home');
  useEffect(() => {
    // Where ☰ and the first note are (CSS pixels in the window), so the device
    // tests can tap them.
    const at = (sel: string) => {
      const r = rootRef.current?.querySelector(sel)?.getBoundingClientRect();
      return r && r.width ? `${Math.round(r.left + r.width / 2)},${Math.round(r.top + r.height / 2)}` : null;
    };
    const rowAt = (n: number) => {
      const el = rootRef.current?.querySelectorAll<HTMLElement>('.ph-row')[n];
      return el ? { at: at(`.ph-row[data-path="${CSS.escape(el.dataset.path ?? '')}"]`), path: el.dataset.path ?? null } : { at: null, path: null };
    };
    let t = 0;
    let tries = 0;
    let last = '';
    const send = () => {
      const row = rowAt(0);
      const row2 = rowAt(1);
      // The open note (plan M5's device checks): where to tap, the cursor and text.
      const ed = open ? editorRef.current?.state() : undefined;
      const where = rootRef.current?.querySelector<HTMLElement>('.ph-where');
      const state = {
        drawer,
        screen,
        width: wc,
        open: open?.path ?? null,
        sheet: sheet?.kind ?? null,
        search: searching ? query : null,
        hits: searching ? rootRef.current?.querySelectorAll('[data-test=results] .ph-row').length ?? 0 : null,
        noResults: searching && !!rootRef.current?.querySelector('[data-test=no-results]'),
        hit: searching ? at('[data-test=results] .ph-row') : null,
        panel: panel ?? null,
        // Plan M6's device checks: search, Trash and Settings.
        searchAt: at('.ph-search-text'),
        clear: at('[data-test=search] [aria-label=Clear]'),
        dTrash: drawer ? at('[data-test=d-trash]') : null,
        dSettings: drawer ? at('[data-test=d-settings]') : null,
        trashRows: panel === 'trash' ? rootRef.current?.querySelectorAll('[data-test=trash] .ph-trow').length ?? 0 : null,
        restore: panel === 'trash' ? at('[data-test=trash] .ph-restore') : null,
        emptyTrash: panel === 'trash' ? at('[data-test=empty-trash]') : null,
        confirm: sheet ? at('.ph-sheet .danger') : null,
        dark: panel === 'settings' ? at('[data-test=settings] [role=radio]:nth-child(3)') : null,
        system: panel === 'settings' ? at('[data-test=settings] [role=radio]:nth-child(1)') : null,
        change: panel === 'settings' ? at('[data-test=change-folder]') : null,
        folder: panel === 'settings' ? rootRef.current?.querySelector('[data-test=folder]')?.textContent ?? null : null,
        theme: document.documentElement.getAttribute('data-theme'),
        snack: snack?.text ?? null,
        notes: data?.notes.length ?? -1,
        menu: at('[data-test=menu]'),
        row: row.at,
        rowPath: row.path,
        row2: row2.at,
        row2Path: row2.path,
        fab: at('.ph-fab'),
        title: open ? at('.ph-editor .title') : null,
        body: open ? at('.ph-editor .body .tiptap') : null,
        bar: open ? at('.ph-editor .phone-bar') : null,
        pic: open ? at('.ph-editor .phone-bar [aria-label="Add a picture"]') : null,
        // Pictures in the note that have loaded and drawn (plan M5: an inserted picture renders).
        images: open ? [...(rootRef.current?.querySelectorAll<HTMLImageElement>('.ph-editor img.media-img') ?? [])].filter((i) => i.complete && i.naturalWidth > 0).length : null,
        imageSrc: open ? rootRef.current?.querySelector<HTMLImageElement>('.ph-editor img.media-img')?.getAttribute('src') ?? null : null,
        whereShown: !!where && getComputedStyle(where).visibility !== 'hidden',
        ime: document.documentElement.classList.contains('ime'),
        short,
        cursor: ed?.cursor ?? null,
        chars: ed?.chars ?? null,
        scroll: ed?.scroll ?? null,
        text: ed?.text ?? null,
        save,
        // Plan M8's device checks: the status dot and Sync devices.
        syncDot: at('.ph-sync'),
        syncTone: syncSummary(syncState)?.tone ?? 'none',
        syncLine: syncSummary(syncState)?.text ?? null,
        // When the last sync ended (ms): a device check waits for a newer one, not just an "ok" dot.
        syncLast: Math.max(0, ...(syncState?.peers ?? []).map((p) => p.lastSync ?? 0)),
        scan: panel === 'sync' ? at('.sync-main') : null,
        typeCode: panel === 'sync' ? at('[data-test=type-code]') : null,
        codeInput: panel === 'sync' ? at('.sync-code-input') : null,
        askAddr: panel === 'sync' ? at('.sync-ask-addr') : null,
        addrInput: panel === 'sync' ? at('.sync-addr-input') : null,
        pair: panel === 'sync' ? at('[data-test=pair]') : null,
        syncNow: panel === 'sync' ? at('.sync-now') : null,
        joined: panel === 'sync' ? rootRef.current?.querySelector('.sync-joined')?.textContent ?? null : null,
        problem: panel === 'sync' ? rootRef.current?.querySelector('.ext-problem')?.textContent ?? null : null,
        peerLine: panel === 'sync' ? rootRef.current?.querySelector('.sync-peer-line')?.textContent ?? null : null,
        offline: panel === 'sync' && !!rootRef.current?.querySelector('.sync-offline'),
      };
      const json = JSON.stringify(state);
      if (json !== last) {
        last = json;
        reportUi(state);
      }
      // The rows can be drawn a moment after the listing arrives: report again when they are.
      if (!row.at && data?.notes.length && screen === 'home' && ++tries < 20) t = window.setTimeout(send, 500);
      // With a note open, the cursor and text change without a render here: keep
      // reporting; the same while search results arrive.
      else if (open || searching || panel) t = window.setTimeout(send, 400);
    };
    t = window.setTimeout(send, 250);
    return () => window.clearTimeout(t);
  }, [drawer, screen, wc, open, sheet, data, save, short, searching, query, panel, snack, syncState]);

  // ---- The saved first screen (public/shell.js) ----
  // A copy of Home's markup for the next cold start, which always opens on All
  // notes at the top. It is saved a second after anything on Home changes and again
  // when the app leaves the screen, so it shows what the next start will show: the
  // same notes, the chips the next start picks, and where the status bar puts them.
  const nextChips = useMemo(() => recentFolders(folders, picks, CHIP_FOLDERS).map((f) => f.path), [folders, picks]);
  const sig = useMemo(() => (data ? shellSignature(notes, nextChips) : ''), [data, notes, nextChips]);
  const shellNow = useRef({ ok: false, sig: '', chips: nextChips, more: false, inboxes: [] as string[], names: new Map<string, string>(), total: 0 });
  shellNow.current = {
    ok: !!data && screen === 'home' && !drawer && !sheet && !filter && !open && !searching && !panel,
    sig,
    chips: nextChips,
    more: others.length > nextChips.length,
    inboxes: inboxes.map((f) => f.path),
    names: new Map(folders.map((f) => [f.path, f.name])),
    total: data?.notes.length ?? 0,
  };
  /** A note was saved since the picture was: it moves to the top of All notes. */
  const wrote = useRef(false);
  /** Saves the picture if Home is showing All notes at the top; false if it can't now. */
  const saveShell = useCallback((): boolean => {
    const now = shellNow.current;
    const el = rootRef.current;
    const list = el?.querySelector('[data-test=list], [data-test=empty]');
    if (!now.ok || !el || !list || list.scrollTop > 0) return false;
    try {
      const copy = el.cloneNode(true) as HTMLElement;
      // A snackbar is about to go anyway, and the button it lifted comes back down.
      copy.querySelectorAll('.ph-snack').forEach((n) => n.remove());
      copy.querySelectorAll('.ph-fab.lifted').forEach((n) => n.classList.remove('lifted'));
      if (!shellChips(copy, now)) return false;
      const rows = copy.querySelectorAll('.ph-row').length;
      // Style attributes as data-s: public/shell.js sets them back (the page's policy drops them in markup).
      for (const s of [copy, ...copy.querySelectorAll<HTMLElement>('[style]')]) {
        const css = s.getAttribute('style');
        if (css) {
          s.setAttribute('data-s', css);
          s.removeAttribute('style');
        }
      }
      // Not tappable and not found by tests or the page's own queries.
      copy.querySelectorAll('[data-test]').forEach((n) => n.removeAttribute('data-test'));
      copy.querySelectorAll('[id]').forEach((n) => n.removeAttribute('id'));
      const html = copy.outerHTML;
      // Where the app sits inside the status and navigation bars, and the colour around it.
      const r = el.getBoundingClientRect();
      const box = { t: r.top, l: r.left, w: r.width, h: r.height };
      const bg = getComputedStyle(document.documentElement).backgroundColor;
      if (html.length < 400_000) {
        localStorage.setItem('shadow.shell', JSON.stringify({ v: 2, w: window.innerWidth, rows, notes: now.total, sig: now.sig, box, bg, html }));
        wrote.current = false;
        return true;
      }
    } catch {
      /* storage full or off: the next start just waits for the app */
    }
    return false;
  }, []);
  useEffect(() => {
    if (!data) return;
    const t = window.setTimeout(saveShell, 1000);
    return () => window.clearTimeout(t);
  }, [data, sig, screen, drawer, sheet, snack, filter, open, searching, panel, wc, saveShell]);
  // Leaving: save it now; if Home isn't showing All notes and the notes changed
  // since it was saved (or a note open now was edited, and its save on leaving
  // lands after this), drop it rather than show old notes at the next start.
  useEffect(
    () =>
      onLeave(() => {
        if (saveShell()) return;
        try {
          const saved = JSON.parse(localStorage.getItem('shadow.shell') ?? 'null') as { sig?: string } | null;
          if (saved && (saved.sig !== shellNow.current.sig || wrote.current)) {
            localStorage.removeItem('shadow.shell');
            mark('saved first screen dropped (out of date)');
          }
        } catch {
          /* nothing saved */
        }
      }),
    [saveShell],
  );

  const tone = syncSummary(syncState)?.tone ?? 'none';
  const syncLine = syncSummary(syncState)?.text ?? 'Not paired';

  // ---- Screens ----
  const home = (
    <div className="ph-home">
      <div className="ph-top">
        <div className="ph-search">
          <button className="ph-icon" aria-label="Open menu" data-test="menu" onClick={() => setDrawer(true)}>
            <Menu />
          </button>
          <button className="ph-search-text" onClick={() => setSearching(true)}>
            Search notes
          </button>
          <button className={`ph-sync ${tone}`} aria-label={`Sync devices: ${syncLine}`} onClick={() => setPanel('sync')}>
            <i />
          </button>
        </div>
        <div className="ph-chips" role="tablist" aria-label="Folders" ref={chipsRef}>
          {/* First, where it is always in sight: the chips after it can run off the screen. */}
          {others.length > chipFolders.length && (
            <button className="ph-chip ph-chip-more" onClick={() => setPanel('folders')} aria-label="All folders" title="All folders" data-test="all-folders-chip" data-chip-more="">
              <Folders />
            </button>
          )}
          <button role="tab" aria-selected={!filter} className={`ph-chip${!filter ? ' on' : ''}`} onClick={() => setFilter('')} data-chip="">
            All
          </button>
          {[...inboxes, ...chipFolders].map((f) => (
            <button
              key={f.path}
              role="tab"
              aria-selected={filter === f.path}
              className={`ph-chip${filter === f.path ? ' on' : ''}`}
              onClick={() => pickFolder(filter === f.path ? '' : f.path)}
              data-chip={f.path}
            >
              {isInbox(f.path) && f.count ? `${f.name} · ${f.count}` : f.name}
            </button>
          ))}

        </div>
      </div>
      {error && !data ? (
        <div className="ph-empty" role="alert">
          <b>Can't read your notes folder</b>
          <span>{error}</span>
          <button className="ph-btn" onClick={() => void refresh()}>
            Try again
          </button>
        </div>
      ) : !data ? (
        <div className="ph-list" aria-busy />
      ) : shown.length === 0 ? (
        <div className="ph-empty" data-test="empty" key={`empty:${filter}`}>
          {filter ? (
            <>
              <b>Nothing in {filter} yet</b>
              <span>Notes you put in this folder show up here.</span>
            </>
          ) : (
            <>
              <b>No notes yet</b>
              <span>Tap Note to write your first one. Notes are plain files in your notes folder.</span>
            </>
          )}
        </div>
      ) : (
        <NoteList scrollKey={filter} scrolls={listScrolls.current} rows={shown} now={now} tags={!filter} selected={twoPane ? open?.path ?? null : null} onOpen={(p) => void openNote(p)} onTrash={(p) => void trashNote(p)} onMenu={(p) => setSheet({ kind: 'note', path: p, step: 'menu' })} />
      )}
      <button className={`ph-fab${snack ? ' lifted' : ''}`} onClick={() => void newNote()} aria-label="New note">
        <Plus />
        Note
      </button>
    </div>
  );

  const search = searching ? (
    <PhoneSearch
      query={query}
      onQuery={setQuery}
      onOpen={(p) => void openNote(p, 'body', true)}
      onClose={() => {
        setSearching(false);
        setQuery('');
      }}
      selected={twoPane ? open?.path ?? null : null}
      now={now}
    />
  ) : null;

  const editor = open ? (
    <div className="ph-editor">
      <header className="ph-ebar">
        {!twoPane && (
          <button className="ph-icon" aria-label="Back to notes" onClick={() => void closeNote()}>
            <ArrowLeft />
          </button>
        )}
        <span className="ph-where">
          {parentOf(open.path).split('/').pop() || 'Notes'}
          {(() => {
            const row = data?.notes.find((n) => n.path === open.path);
            return row ? ` · ${rowTime(row.modified, now)}` : '';
          })()}
        </span>
        <span className={`ph-saved ${save}`}>{save === 'saved' ? 'Saved' : save === 'saving' ? 'Saving…' : 'Not saved'}</span>
        <button className="ph-icon" aria-label="Note actions" data-test="note-menu" onClick={() => setSheet({ kind: 'note', path: open.path, step: 'menu' })}>
          <MoreVertical />
        </button>
      </header>
      <Suspense fallback={<div className="empty" />}>
        <NoteEditor
          key={open.session}
          path={open.path}
          register={(h) => (editorRef.current = h)}
          onSaveState={(s) => {
            // A save makes the note the newest: the saved first screen's order is old.
            if (s === 'saving') wrote.current = true;
            setSave(s);
          }}
          onNotice={(m) => say(m)}
          onOpenWikilink={(target) => {
            const hit = allPaths.find((p) => titleOf(p).toLowerCase() === target.toLowerCase());
            if (hit) void openNote(hit);
          }}
          notes={allPaths}
          focus={open.focus}
          onRename={(t) => void rename(open.path, t)}
          phone
          onRenamed={(to, from) => {
            fresh.current.delete(from);
            setOpen((o) => (o && o.path === from ? { ...o, path: to } : o));
            void refresh();
          }}
        />
      </Suspense>
    </div>
  ) : null;

  return (
    <div className={`ph mobile ph-${wc}${short ? ' ph-short' : ''}${motion ? ' ph-motion' : ''}`} ref={rootRef}>
      {/* One tree for both layouts, the note always in the second slot: when the
          window turns between one pane and two (a phone on its side, split screen),
          the open note stays mounted, with its cursor, scroll and undo (plan W7). */}
      <div className={twoPane ? 'ph-two' : 'ph-col'}>
        {twoPane || !open ? <section className={twoPane ? 'ph-pane-list' : 'ph-solo'}>{search ?? home}</section> : null}
        {twoPane || open ? (
          <section className={twoPane ? 'ph-pane-note' : 'ph-solo'}>
            {editor ?? (
              <div className="ph-empty ph-select" data-test="select">
                <b>Select a note or start a new one.</b>
              </div>
            )}
          </section>
        ) : null}
      </div>

      {(panel === 'trash' || leaving === 'trash') && <TrashPanel leaving={panel !== 'trash'} now={now} onClose={() => setPanel(null)} onChanged={() => void refresh()} onEmpty={() => setSheet({ kind: 'emptyTrash' })} say={say} />}
      {(panel === 'settings' || leaving === 'settings') && (
        <SettingsPanel
          leaving={panel !== 'settings'}
          onClose={() => setPanel(null)}
          say={say}
          beforeChange={async () => {
            // The open note saves first: on the phone a new folder starts the app again.
            await flush().catch(() => undefined);
            // The saved first screen shows the old folder's notes.
            try {
              localStorage.removeItem('shadow.shell');
            } catch {
              /* nothing saved */
            }
          }}
          onChanged={() => {
            setOpen(null);
            setFilter('');
            setHidden(new Set());
            setQuery('');
            try {
              localStorage.removeItem('shadow.shell');
            } catch {
              /* nothing saved */
            }
            void refresh();
          }}
        />
      )}
      {(panel === 'folders' || leaving === 'folders') && (
        <FoldersPanel
          leaving={panel !== 'folders'}
          inboxes={inboxes}
          others={others}
          filter={filter}
          onClose={() => setPanel(null)}
          onPick={(p) => (pickFolder(p), setPanel(null))}
          onNew={() => setSheet({ kind: 'newFolder' })}
          onDelete={(f) => setSheet({ kind: 'deleteFolder', folder: f })}
        />
      )}
      {panel === 'sync' && (
        <Suspense fallback={null}>
          <SyncPanel onClose={() => setPanel(null)} />
        </Suspense>
      )}

      <div className={`ph-scrim${drawer ? ' on' : ''}`} onClick={() => setDrawer(false)} aria-hidden />
      <nav className={`ph-drawer${drawer ? ' open' : ''}`} aria-label="Notes and folders" aria-hidden={!drawer} inert={!drawer || undefined} data-test="drawer">
        <div className="ph-dhead">
          <img src="/logo.svg" alt="" onError={(e) => ((e.target as HTMLImageElement).style.display = 'none')} />
          shadow notes
        </div>
        <button className={`ph-di${!filter ? ' on' : ''}`} onClick={() => (setFilter(''), setDrawer(false))}>
          <NotebookText />
          All notes
          <span className="n">{notesIn(notes, '').length}</span>
        </button>
        {inboxes.map((f) => (
          <FolderItem key={f.path} f={f} on={filter === f.path} icon={<Inbox />} onPick={() => (pickFolder(f.path), setDrawer(false))} onDelete={isInboxFolder(f.path) ? undefined : () => setSheet({ kind: 'deleteFolder', folder: f })} />
        ))}
        <div className="ph-dsub">{others.length > drawerFolders.length ? 'Recent folders' : 'Folders'}</div>
        {drawerFolders.map((f) => (
          <FolderItem key={f.path} f={f} on={filter === f.path} icon={<Folder />} onPick={() => (pickFolder(f.path), setDrawer(false))} onDelete={() => setSheet({ kind: 'deleteFolder', folder: f })} />
        ))}
        {others.length > drawerFolders.length ? (
          <button className="ph-di" onClick={() => (setPanel('folders'), setDrawer(false))} data-test="d-all-folders">
            <Folders />
            All folders
            <span className="n">
              {others.length}
              <ChevronRight />
            </span>
          </button>
        ) : (
          <button className="ph-di muted" onClick={() => setSheet({ kind: 'newFolder' })}>
            <FolderPlus />
            New folder
          </button>
        )}
        <div className="ph-sep" />
        <button className="ph-di" data-test="d-trash" onClick={() => (setPanel('trash'), setDrawer(false))}>
          <Trash2 />
          Trash
        </button>
        <button className="ph-di" onClick={() => (setPanel('sync'), setDrawer(false))}>
          <RefreshCw />
          <span>
            Sync devices
            <small className={tone}>{syncLine}</small>
          </span>
        </button>
        <button className="ph-di" data-test="d-settings" onClick={() => (setPanel('settings'), setDrawer(false))}>
          <Settings />
          Settings
        </button>
        <p className="ph-dhint">Press and hold a folder to delete it.</p>
      </nav>

      {sheet && (
        <>
          <div className="ph-scrim on sheet" onClick={() => setSheet(null)} aria-hidden />
          <div
            className={`ph-sheet${sheet.kind === 'note' ? '' : sheet.kind === 'newFolder' ? ' ph-dialog ph-dialog-top' : ' ph-dialog'}`}
            role="dialog"
            aria-modal
            data-test={`sheet-${sheet.kind}`}
          >
            {sheet.kind === 'newFolder' && <NewFolderSheet onCancel={() => setSheet(null)} onCreate={(n) => void newFolder(n)} />}
            {sheet.kind === 'deleteFolder' && (
              <>
                <b>Delete “{sheet.folder.name}”?</b>
                <p>
                  {sheet.folder.count === 0
                    ? 'The folder goes to Trash.'
                    : `The folder and its ${sheet.folder.count === 1 ? 'note go' : `${sheet.folder.count} notes go`} to Trash. You can restore them for 30 days.`}
                </p>
                <div className="ph-row2">
                  <button className="ph-btn ghost" onClick={() => setSheet(null)}>
                    Cancel
                  </button>
                  <button className="ph-btn danger" onClick={() => void deleteFolder(sheet.folder)}>
                    Delete
                  </button>
                </div>
              </>
            )}
            {sheet.kind === 'note' && sheet.step === 'menu' && (
              <>
                <b className="ph-stitle">{titleOf(sheet.path)}</b>
                <div className="ph-acts">
                  <button className="ph-act" onClick={() => setSheet({ ...sheet, step: 'move' })}>
                    <FolderInput />
                    Move to folder
                  </button>
                  <button
                    className="ph-act danger"
                    onClick={() => {
                      setSheet(null);
                      void trashNote(sheet.path);
                    }}
                  >
                    <Trash2 />
                    Move to Trash
                  </button>
                </div>
                <button className="ph-btn ghost" onClick={() => setSheet(null)}>
                  Cancel
                </button>
              </>
            )}
            {sheet.kind === 'note' && sheet.step === 'move' && (
              <>
                <b className="ph-stitle">Move “{titleOf(sheet.path)}” to</b>
                <div className="ph-acts ph-acts-scroll">
                  {folders.map((f) => {
                    const here = parentOf(sheet.path) === f.path;
                    return (
                      <button key={f.path} className={`ph-act${here ? ' here' : ''}`} disabled={here} onClick={() => void moveNote(sheet.path, f.path)}>
                        {isInbox(f.path) ? <Inbox /> : <Folder />}
                        {f.name}
                        {here && <Check className="end" />}
                      </button>
                    );
                  })}
                </div>
                <button className="ph-btn ghost" onClick={() => setSheet({ ...sheet, step: 'menu' })}>
                  Back
                </button>
              </>
            )}
            {sheet.kind === 'emptyTrash' && (
              <>
                <b>Empty Trash?</b>
                <p>Everything in Trash is deleted for good. This can't be undone.</p>
                <div className="ph-row2">
                  <button className="ph-btn ghost" onClick={() => setSheet(null)}>
                    Cancel
                  </button>
                  <button
                    className="ph-btn danger"
                    onClick={() => {
                      setSheet(null);
                      void vault.emptyTrash().then(
                        () => {
                          haptic('confirm');
                          window.dispatchEvent(new Event('shadow-trash'));
                          say('Trash emptied.');
                        },
                        (e) => say(`Couldn't empty Trash: ${String(e)}`),
                      );
                    }}
                  >
                    Empty Trash
                  </button>
                </div>
              </>
            )}
          </div>
        </>
      )}

      {snack && (
        <div className="ph-snack" role="status" key={snack.id}>
          <span>{snack.text}</span>
          {snack.undo && (
            <button
              onClick={() => {
                const u = snack.undo!;
                setSnack(null);
                u();
              }}
            >
              Undo
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** A folder in the drawer or in All folders. Press and hold it to delete it; the Inbox has no `onDelete`, so holding it does nothing. */
function FolderItem({ f, on, icon, onPick, onDelete }: { f: FolderInfo; on: boolean; icon: React.ReactNode; onPick: () => void; onDelete?: () => void }) {
  const timer = useRef<number | undefined>(undefined);
  const held = useRef(false);
  const start = () => {
    held.current = false;
    timer.current = window.setTimeout(() => {
      // A hold never opens the folder; on the Inbox it does nothing at all.
      held.current = true;
      if (!onDelete) return;
      haptic('long');
      onDelete();
    }, 550);
  };
  const stop = () => window.clearTimeout(timer.current);
  return (
    <button
      className={`ph-di${on ? ' on' : ''}`}
      onPointerDown={start}
      onPointerUp={stop}
      onPointerLeave={stop}
      onPointerCancel={stop}
      onContextMenu={(e) => {
        e.preventDefault();
        stop();
        if (!onDelete) return;
        if (!held.current) onDelete();
        held.current = true;
      }}
      onClick={() => {
        if (held.current) return;
        onPick();
      }}
      data-folder={f.path}
    >
      {icon}
      {f.name}
      <span className="n">{f.count}</span>
    </button>
  );
}

const PICKS_KEY = 'shadow.folderPicks';
function readPicks(): Record<string, number> {
  try {
    const v = JSON.parse(localStorage.getItem(PICKS_KEY) ?? '{}');
    return v && typeof v === 'object' ? v : {};
  } catch {
    return {};
  }
}

/** Every folder, A to Z with Inbox first, to pick from or search (Rohit's pick for many folders). */
function FoldersPanel({
  leaving,
  inboxes,
  others,
  filter,
  onClose,
  onPick,
  onNew,
  onDelete,
}: {
  leaving?: boolean;
  inboxes: FolderInfo[];
  others: FolderInfo[];
  filter: string;
  onClose: () => void;
  onPick: (path: string) => void;
  onNew: () => void;
  onDelete: (f: FolderInfo) => void;
}) {
  const [query, setQuery] = useState('');
  const shown = matchFolders([...inboxes, ...others], query);
  return (
    <div className={`ph-panel${leaving ? ' leaving' : ''}`} role="dialog" aria-label="All folders" data-test={leaving ? undefined : 'folders'} aria-hidden={leaving || undefined}>
      <header className="ph-ebar">
        <button className="ph-icon" aria-label="Back" onClick={onClose}>
          <ArrowLeft />
        </button>
        <span className="ph-ptitle">All folders</span>
        <button className="ph-link" onClick={onNew} data-test="folders-new">
          New folder
        </button>
      </header>
      <div className="ph-search ph-fsearch">
        <SearchIcon className="ph-fsearch-icon" />
        <input
          className="ph-sinput"
          type="search"
          placeholder={`Search ${inboxes.length + others.length} folders`}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Search folders"
          enterKeyHint="search"
        />
      </div>
      <div className="ph-plist ph-flist">
        {shown.length ? (
          shown.map((f) => <FolderItem key={f.path} f={f} on={filter === f.path} icon={isInbox(f.path) ? <Inbox /> : <Folder />} onPick={() => onPick(f.path)} onDelete={isInboxFolder(f.path) ? undefined : () => onDelete(f)} />)
        ) : (
          <div className="ph-empty" data-test="folders-none">
            <b>No folder called “{query.trim()}”</b>
            <span>Try another word, or make it with New folder.</span>
          </div>
        )}
        <p className="ph-dhint">Press and hold a folder to delete it.</p>
      </div>
    </div>
  );
}

function NewFolderSheet({ onCancel, onCreate }: { onCancel: () => void; onCreate: (name: string) => void }) {
  const [name, setName] = useState('');
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        onCreate(name);
      }}
    >
      <b>New folder</b>
      <input autoFocus className="ph-input" placeholder="Folder name" value={name} onChange={(e) => setName(e.target.value)} aria-label="Folder name" />
      <div className="ph-row2">
        <button type="button" className="ph-btn ghost" onClick={onCancel}>
          Cancel
        </button>
        <button type="submit" className="ph-btn">
          Create
        </button>
      </div>
    </form>
  );
}

/** The virtual list: only the rows near the screen are in the page. */
function NoteList({
  scrollKey,
  scrolls,
  rows,
  now,
  tags,
  selected,
  onOpen,
  onTrash,
  onMenu,
}: {
  /** Which list this is ('' all notes, or a folder): the list stays the same element when you switch, and each keeps its own scroll. */
  scrollKey: string;
  scrolls: Map<string, number>;
  rows: HomeRow[];
  now: number;
  tags: boolean;
  selected: string | null;
  onOpen: (path: string) => void;
  onTrash: (path: string) => void;
  onMenu: (path: string) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 800 });
  const { items, height } = useMemo(() => layoutItems(rows, now, tags), [rows, now, tags]);
  const key = useRef(scrollKey);
  // Another folder: swap the rows in place (no new list, no blank frame) and put
  // back where that folder's list was scrolled to, before the screen is drawn.
  useLayoutEffect(() => {
    key.current = scrollKey;
    const el = box.current;
    if (!el) return;
    const top = scrolls.get(scrollKey) ?? 0;
    if (el.scrollTop !== top) el.scrollTop = top;
    setView((v) => (v.top === el.scrollTop ? v : { ...v, top: el.scrollTop }));
  }, [scrollKey, scrolls]);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    let frame = 0;
    const on = () => {
      scrolls.set(key.current, el.scrollTop);
      cancelAnimationFrame(frame);
      // Never more than the window: while the page's styles are still arriving the
      // list isn't a scroll box yet and is as tall as all its rows, and drawing all
      // 2,000 of them would cost seconds on a phone.
      frame = requestAnimationFrame(() => setView({ top: el.scrollTop, height: Math.min(el.clientHeight, window.innerHeight) }));
    };
    on();
    el.addEventListener('scroll', on, { passive: true });
    const ro = new ResizeObserver(on);
    ro.observe(el);
    return () => {
      el.removeEventListener('scroll', on);
      ro.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [scrolls]);
  const visible = visibleItems(items, view.top, view.height);
  return (
    <div className="ph-list" ref={box} role="list" data-test="list">
      <div style={{ height: height + 108, position: 'relative' }}>
        {visible.map((it) =>
          it.kind === 'header' ? (
            <div key={it.key} className="ph-group" style={{ top: it.top, height: it.height }} role="presentation">
              {it.label}
            </div>
          ) : (
            <NoteRow key={it.key} item={it} now={now} selected={selected === it.row.path} onOpen={onOpen} onTrash={onTrash} onMenu={onMenu} />
          ),
        )}
      </div>
    </div>
  );
}

/**
 * A note on Home. Swipe it right to send it to Trash; a swipe to the left does
 * nothing for now (kept free for a later action). Press and hold it for Move to
 * folder and Move to Trash.
 */
function NoteRow({
  item,
  now,
  selected,
  onOpen,
  onTrash,
  onMenu,
}: {
  item: Extract<Item, { kind: 'row' }>;
  now: number;
  selected: boolean;
  onOpen: (path: string) => void;
  onTrash: (path: string) => void;
  onMenu: (path: string) => void;
}) {
  const { row, tag } = item;
  const el = useRef<HTMLDivElement>(null);
  const start = useRef<{ x: number; y: number; t: number; id: number; swiping: boolean; edge: boolean } | null>(null);
  /** The last few moves, for how fast the finger was going when it let go. */
  const last = useRef<{ x: number; t: number }>({ x: 0, t: 0 });
  const moved = useRef(false);
  const held = useRef(false);
  const hold = useRef<number | undefined>(undefined);
  const past = useRef(false);
  const [dx, setDx] = useState(0);
  const [gone, setGone] = useState(false);
  const stopHold = () => window.clearTimeout(hold.current);
  const reset = () => {
    stopHold();
    start.current = null;
    past.current = false;
    setDx(0);
  };
  const menu = () => {
    stopHold();
    if (held.current || gone) return;
    held.current = true;
    start.current = null;
    setDx(0);
    haptic('long');
    onMenu(row.path);
  };
  return (
    <div className="ph-slot" style={{ top: item.top, height: item.height }} role="listitem">
      <div className="ph-swipe-bg" aria-hidden>
        <Trash2 />
        Trash
      </div>
      <div
        ref={el}
        className={`ph-row${selected ? ' sel' : ''}${start.current?.swiping ? ' dragging' : ''}${gone ? ' gone' : ''}`}
        style={{ transform: gone ? 'translateX(110%)' : dx ? `translateX(${dx}px)` : undefined }}
        tabIndex={0}
        role="button"
        aria-label={`${titleOf(row.path)}${tag ? `, in ${tag}` : ''}`}
        data-path={row.path}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          moved.current = false;
          held.current = false;
          past.current = false;
          // Android's Back gesture owns the left edge: no swipe starts there.
          const edge = e.clientX < 24;
          start.current = { x: e.clientX, y: e.clientY, t: e.timeStamp, id: e.pointerId, swiping: false, edge };
          last.current = { x: e.clientX, t: e.timeStamp };
          stopHold();
          hold.current = window.setTimeout(menu, 500);
        }}
        onPointerMove={(e) => {
          const s = start.current;
          if (!s) return;
          const ddx = e.clientX - s.x;
          const ddy = e.clientY - s.y;
          if (!s.swiping) {
            if (Math.abs(ddx) > 10 || Math.abs(ddy) > 10) {
              moved.current = true;
              stopHold();
            }
            if (!s.edge && Math.abs(ddx) > 12 && Math.abs(ddx) > Math.abs(ddy) * 1.5) {
              s.swiping = true;
              el.current?.setPointerCapture(e.pointerId);
            } else if (Math.abs(ddy) > 12 || (s.edge && Math.abs(ddx) > 12)) {
              start.current = null;
              return;
            } else return;
          }
          // Only a swipe to the right moves the row; a drag to the left is
          // still taken as a swipe (no scroll, no open) but leaves it in place.
          const right = Math.max(0, ddx);
          const w = el.current?.offsetWidth ?? 360;
          const over = right > w * 0.35;
          if (over !== past.current) {
            past.current = over;
            if (over) haptic('tick');
          }
          last.current = { x: e.clientX, t: e.timeStamp };
          setDx(right);
        }}
        onPointerUp={(e) => {
          stopHold();
          const s = start.current;
          if (s?.swiping) {
            const w = el.current?.offsetWidth ?? 360;
            const dt = Math.max(1, e.timeStamp - last.current.t);
            const speed = (e.clientX - last.current.x) / dt;
            const fling = dx > w * 0.15 && speed > 0.5;
            if (dx > w * 0.35 || fling) {
              setGone(true);
              window.setTimeout(() => onTrash(row.path), 160);
            } else setDx(0);
            start.current = null;
            past.current = false;
            return;
          }
          start.current = null;
        }}
        onPointerCancel={reset}
        onPointerLeave={() => {
          if (!start.current?.swiping) stopHold();
        }}
        onContextMenu={(e) => {
          // Android's long press: our menu, not the system's text selection.
          e.preventDefault();
          if (!start.current?.swiping && !moved.current) menu();
        }}
        onClick={() => {
          if (moved.current || held.current || gone) return;
          onOpen(row.path);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') onOpen(row.path);
          if (e.key === 'Delete') onTrash(row.path);
          if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
            e.preventDefault();
            onMenu(row.path);
          }
        }}
      >
        <div className="t">
          <b>{titleOf(row.path)}</b>
          <span>{rowTime(row.modified, now)}</span>
        </div>
        <div className="x">{row.preview ?? ' '}</div>
        {tag && <span className={`ph-tag${isInbox(parentOf(row.path)) ? ' in' : ''}`}>{tag}</span>}
      </div>
    </div>
  );
}

function TrashPanel({
  leaving,
  now,
  onClose,
  onChanged,
  onEmpty,
  say,
}: {
  leaving?: boolean;
  now: number;
  onClose: () => void;
  onChanged: () => void;
  onEmpty: () => void;
  say: (t: string, undo?: () => void) => void;
}) {
  const [items, setItems] = useState<Trashed[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(
    () =>
      void vault.trash().then(
        (t) => {
          setItems(t);
          setError(null);
        },
        (e) => setError(String(e)),
      ),
    [],
  );
  useEffect(() => {
    load();
    window.addEventListener('shadow-trash', load);
    return () => window.removeEventListener('shadow-trash', load);
  }, [load]);
  const restore = (t: Trashed) =>
    void vault.restore(t.id).then(
      (to) => {
        haptic('confirm');
        load();
        onChanged();
        const where = parentOf(to);
        // Undo sends it back to Trash.
        say(`${t.kind === 'folder' ? 'Folder' : 'Note'} restored to ${where ? where.split('/').pop() : 'Notes'}.`, () =>
          void vault.remove(to).then(
            () => {
              load();
              onChanged();
            },
            (e) => say(`Couldn't undo: ${String(e)}`),
          ),
        );
      },
      (e) => say(`Couldn't restore: ${String(e)}`),
    );
  return (
    <div className={`ph-panel${leaving ? ' leaving' : ''}`} role="dialog" aria-label="Trash" data-test={leaving ? undefined : 'trash'} aria-hidden={leaving || undefined}>
      <header className="ph-ebar">
        <button className="ph-icon" aria-label="Back" onClick={onClose}>
          <ArrowLeft />
        </button>
        <span className="ph-ptitle">Trash</span>
        {!!items?.length && (
          <button className="ph-link" onClick={onEmpty} data-test="empty-trash">
            Empty trash
          </button>
        )}
      </header>
      {error && !items ? (
        <div className="ph-empty" role="alert">
          <b>Can't read Trash</b>
          <span>{error}</span>
          <button className="ph-btn" onClick={load}>
            Try again
          </button>
        </div>
      ) : items && !items.length ? (
        <div className="ph-empty" data-test="trash-empty">
          <Trash2 className="ph-big" aria-hidden />
          <b>Trash is empty</b>
          <span>Notes you delete stay here for 30 days.</span>
        </div>
      ) : (
        <div className="ph-plist">
          {items && <p className="ph-hint">Notes here are removed for good after 30 days.</p>}
          {items?.map((t) => (
            <div key={t.id} className="ph-trow" data-original={t.original}>
              <div>
                <b>{titleOf(t.original)}</b>
                <small>
                  {t.kind === 'folder' ? 'Folder' : parentOf(t.original).split('/').pop() || 'Notes'} · <span className="ph-days">{daysLeft(t.deletedAt, now)}</span>
                </small>
              </div>
              <button className="ph-restore" aria-label={`Restore ${titleOf(t.original)}`} onClick={() => restore(t)}>
                <RotateCcw />
                Restore
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function SettingsPanel({
  leaving,
  onClose,
  say,
  beforeChange,
  onChanged,
}: {
  leaving?: boolean;
  onClose: () => void;
  say: (t: string) => void;
  beforeChange: () => Promise<void>;
  onChanged: () => void;
}) {
  const [where, setWhere] = useState('');
  const [theme, setTheme] = useState<ThemeChoice>(() => themeChoice());
  const [version, setVersion] = useState('');
  const [picking, setPicking] = useState(false);
  // Check for updates: only when tapped (the phone never checks by itself).
  const [update, setUpdate] = useState<{ step: 'idle' | 'checking' | 'opening' } | { step: 'done'; found: Update } | { step: 'failed'; message: string }>({ step: 'idle' });
  const checkUpdate = async () => {
    setUpdate({ step: 'checking' });
    try {
      setUpdate({ step: 'done', found: await vault.checkUpdate() });
    } catch (e) {
      setUpdate({ step: 'failed', message: String(e) });
    }
  };
  const download = async () => {
    setUpdate({ step: 'opening' });
    try {
      // Opens the new APK's download in the browser; Android installs it over this one.
      await vault.installUpdate();
      setUpdate({ step: 'idle' });
    } catch (e) {
      setUpdate({ step: 'failed', message: String(e) });
    }
  };
  const updateNote =
    update.step === 'checking'
      ? 'Checking…'
      : update.step === 'opening'
        ? 'Opening the download…'
        : update.step === 'failed'
          ? "Couldn't reach GitHub. Tap to try again."
          : update.step === 'done'
            ? update.found.available
              ? `Version ${update.found.latest} is available`
              : 'You have the latest version'
            : 'Asks GitHub for the newest release';
  const loadWhere = useCallback(() => void vault.info().then(setWhere, () => undefined), []);
  useEffect(() => {
    loadWhere();
    void appVersion().then(setVersion, () => undefined);
  }, [loadWhere]);
  const pick = (c: ThemeChoice) => {
    chooseTheme(c);
    setTheme(c);
    haptic('tick');
  };
  const change = async () => {
    setPicking(true);
    try {
      await beforeChange();
      const how = await vault.changeFolder();
      if (how === 'changed') {
        loadWhere();
        onChanged();
        say('Notes folder changed.');
      } else if (how === 'same') say('That is already your notes folder.');
      else say('Notes folder not changed.');
    } catch (e) {
      say(`Couldn't change the folder: ${String(e)}`);
    } finally {
      setPicking(false);
    }
  };
  const themes: [ThemeChoice, string][] = [
    ['system', 'System'],
    ['light', 'Light'],
    ['dark', 'Dark'],
  ];
  return (
    <div className={`ph-panel${leaving ? ' leaving' : ''}`} role="dialog" aria-label="Settings" data-test={leaving ? undefined : 'settings'} aria-hidden={leaving || undefined}>
      <header className="ph-ebar">
        <button className="ph-icon" aria-label="Back" onClick={onClose}>
          <ArrowLeft />
        </button>
        <span className="ph-ptitle">Settings</span>
      </header>
      <div className="ph-plist">
        <div className="ph-sec">Look</div>
        <div className="ph-card">
          <div className="ph-li">
            <span className="tx">Theme</span>
            <span className="ph-seg" role="radiogroup" aria-label="Theme">
              {themes.map(([k, label]) => (
                <button key={k} role="radio" aria-checked={theme === k} className={theme === k ? 'on' : ''} onClick={() => pick(k)}>
                  {label}
                </button>
              ))}
            </span>
          </div>
        </div>
        <div className="ph-sec">Notes</div>
        <div className="ph-card">
          <div className="ph-li">
            <span className="tx">
              Notes folder
              <small data-test="folder">{where || '…'}</small>
            </span>
            <button className="ph-pill" onClick={() => void change()} disabled={picking} data-test="change-folder">
              <FolderOpen />
              {picking ? 'Opening…' : 'Change folder'}
            </button>
          </div>
        </div>
        <p className="ph-hint">Your notes stay where they are. shadow notes reads the folder you pick instead, and you can switch back any time.</p>
        <div className="ph-sec">About</div>
        <div className="ph-card">
          <div className="ph-li">
            <span className="tx">
              Version
              <small data-test="version">{version || '…'}</small>
            </span>
          </div>
          {update.step === 'done' && update.found.available ? (
            <div className="ph-li">
              <span className="tx">
                Update available
                <small data-test="update-note">{updateNote}</small>
              </span>
              <button className="ph-pill" onClick={() => void download()} data-test="update-download">
                <Download />
                Download
              </button>
            </div>
          ) : (
            <button className="ph-li" onClick={() => void checkUpdate()} disabled={update.step === 'checking' || update.step === 'opening'} data-test="check-update">
              <span className="tx">
                Check for updates
                <small data-test="update-note">{updateNote}</small>
              </span>
              <RefreshCw />
            </button>
          )}
          <button className="ph-li" onClick={() => void openLink('https://shadownotes.co').catch((e) => say(String(e)))}>
            <span className="tx">
              shadownotes.co
              <small>Help, source code, Windows app</small>
            </span>
            <ExternalLink />
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * Sets the chip row of a saved first screen (`copy`) to the chips the next start
 * will show (`now.chips`, after All and Inbox), so they don't change when the live
 * Home takes over. False if it can't (the All folders button would be missing).
 */
function shellChips(copy: HTMLElement, now: { chips: string[]; more: boolean; inboxes: string[]; names: Map<string, string> }): boolean {
  const row = copy.querySelector('.ph-chips');
  if (!row) return true;
  const have = new Map([...row.querySelectorAll<HTMLElement>('[data-chip]')].map((c) => [c.dataset.chip!, c]));
  const plain = [...have.values()].find((c) => c.dataset.chip && !c.classList.contains('on') && !isInbox(c.dataset.chip));
  const more = row.querySelector('[data-chip-more]');
  if (now.more && !more) return false;
  if (!now.more && more) more.remove();
  const want = ['', ...now.inboxes, ...now.chips];
  const nodes: HTMLElement[] = [];
  for (const p of want) {
    let c = have.get(p);
    if (!c) {
      if (!plain) return false;
      c = plain.cloneNode(false) as HTMLElement;
      c.className = 'ph-chip';
      c.setAttribute('aria-selected', 'false');
      c.dataset.chip = p;
      c.textContent = now.names.get(p) ?? p;
    }
    nodes.push(c);
  }
  for (const c of have.values()) c.remove();
  for (const c of nodes) row.appendChild(c);
  return true;
}

/** "moved N px, M of K differ": how far the chips and rows of the live Home are from the saved picture's. */
function shellDrift(shell: HTMLElement, live: HTMLElement | null): string {
  let most = 0;
  let differ = 0;
  let seen = 0;
  for (const el of shell.querySelectorAll<HTMLElement>('[data-chip], .ph-row[data-path]')) {
    const a = el.getBoundingClientRect();
    if (!a.width || a.top >= window.innerHeight) continue;
    const sel = el.dataset.path !== undefined ? `.ph-row[data-path="${CSS.escape(el.dataset.path)}"]` : `[data-chip="${CSS.escape(el.dataset.chip ?? '')}"]`;
    const b = live?.querySelector(sel)?.getBoundingClientRect();
    seen++;
    const d = b ? Math.max(Math.abs(a.top - b.top), Math.abs(a.left - b.left)) : Infinity;
    if (d > 0.5) differ++;
    if (Number.isFinite(d)) most = Math.max(most, d);
  }
  return `moved ${Math.round(most)} px, ${differ} of ${seen} differ`;
}
