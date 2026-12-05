import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Sidebar } from './Sidebar';
import { Tabs } from './Tabs';
import { TitleBar } from './TitleBar';
import { QuickSearch } from './QuickSearch';
import { Welcome, welcomeSeen } from './Welcome';
import { EmptyState } from './EmptyState';
import { ago } from './time';
import { Shortcuts } from './Shortcuts';
import { Updates } from './Updates';
import { NoteEditor, type EditorHandle, type SaveState } from './NoteEditor';
import { type Update, vault, parentOf, titleOf, isInboxFolder, isPreview, revealWindow, changedByApp, type Changes, type Entry, type Trashed } from './vault';
import { linkTarget, resolveWikilink } from './wikilinks';
import { syncTitleBar } from './theme';
import { saveFiles, filesOf, markdownFor, cardFor, screenshotName, type CardContent } from './media';
import { isAndroid, isMobile } from './platform';
import { MobileBar } from './MobileBar';
import { SyncPanel } from './SyncPanel';
import { ConflictBar } from './ConflictBar';
import { sync, syncSummary, conflictMessage, type SyncStatus } from './sync';
import { onShare, saveShare, onBack } from './android';

function allNotes(entries: Entry[], out: string[] = []): string[] {
  for (const e of entries) {
    if (e.kind === 'note') out.push(e.path);
    else if (e.children) allNotes(e.children, out);
  }
  return out;
}

/** Every note under each folder, by folder path. */
function notesByFolder(entries: Entry[], out = new Map<string, string[]>()): Map<string, string[]> {
  for (const e of entries) {
    if (e.kind !== 'folder') continue;
    notesByFolder(e.children ?? [], out);
    out.set(e.path, allNotes(e.children ?? []));
  }
  return out;
}

function allPaths(entries: Entry[], out: string[] = []): string[] {
  for (const e of entries) {
    out.push(e.path);
    if (e.children) allPaths(e.children, out);
  }
  return out;
}

/**
 * The sidebar lists notes, so the folder of pasted pictures and files stays out
 * of the way (unless somebody keeps notes in it).
 */
function withoutAttachments(entries: Entry[]): Entry[] {
  const hide = (e: Entry) => e.kind === 'folder' && /^attachments$/i.test(e.path) && allNotes(e.children ?? []).length === 0;
  return entries.some(hide) ? entries.filter((e) => !hide(e)) : entries;
}

const isAgentFile = (p: string) => /^(AGENTS|CLAUDE)\.md$/i.test(p);

/** Replaces `from` (and anything under it) with `to` in a path. */
function movePath(path: string, from: string, to: string): string {
  if (path === from) return to;
  return path.startsWith(from + '/') ? to + path.slice(from.length) : path;
}
const isUnder = (path: string, dir: string) => path === dir || path.startsWith(dir + '/');

// Open tabs are remembered between launches, like Notepad. Only this window reads them.
const TABS_KEY = 'shadow.tabs';
type SavedTabs = { tabs: string[]; active: string | null };
function loadTabs(): SavedTabs | null {
  try {
    const raw = localStorage.getItem(TABS_KEY);
    return raw ? (JSON.parse(raw) as SavedTabs) : null;
  } catch {
    return null;
  }
}
function saveTabs(t: SavedTabs) {
  try {
    localStorage.setItem(TABS_KEY, JSON.stringify(t));
  } catch {
    /* storage unavailable: tabs just won't be restored */
  }
}

// New notes and folders nobody has named or written in yet, kept across launches
// so one left open when the app closed is still cleaned up.
const FRESH_KEY = 'shadow.fresh';
function loadFresh(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(FRESH_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((p): p is string => typeof p === 'string') : [];
  } catch {
    return [];
  }
}
function saveFresh(s: Set<string>) {
  try {
    localStorage.setItem(FRESH_KEY, JSON.stringify([...s]));
  } catch {
    /* storage unavailable: clean-up just won't survive a restart */
  }
}

// Notes opened lately, newest first, for the screen shown when no note is open.
const RECENT_KEY = 'shadow.recent';
function loadRecent(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((p): p is string => typeof p === 'string') : [];
  } catch {
    return [];
  }
}
function saveRecent(r: string[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(r));
  } catch {
    /* storage unavailable: the list just starts empty */
  }
}

// Sidebar width and whether it is hidden, remembered between launches.
const SIDE_KEY = 'shadow.sidebar';
const SIDE_DEFAULT = 272;
const SIDE_MIN = 220;
const SIDE_MAX = 480;
type SideState = { width: number; hidden: boolean };
const clampSide = (w: number) => Math.round(Math.min(SIDE_MAX, Math.max(SIDE_MIN, w)));
function loadSide(): SideState {
  try {
    const v = JSON.parse(localStorage.getItem(SIDE_KEY) ?? 'null') as Partial<SideState> | null;
    return { width: clampSide(Number(v?.width) || SIDE_DEFAULT), hidden: v?.hidden === true };
  } catch {
    return { width: SIDE_DEFAULT, hidden: false };
  }
}
function saveSide(s: SideState) {
  try {
    localStorage.setItem(SIDE_KEY, JSON.stringify(s));
  } catch {
    /* storage unavailable: the sidebar just starts at its usual width */
  }
}

export default function App() {
  const [root, setRoot] = useState('');
  const [tree, setTree] = useState<Entry[]>([]);
  const [tabs, setTabs] = useState<string[]>([]);
  const [active, setActive] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [save, setSave] = useState<{ state: SaveState; message?: string }>({ state: 'saved' });
  const [notice, setNotice] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [side, setSide] = useState(loadSide);
  useEffect(() => saveSide(side), [side]);
  const toggleSidebar = () => setSide((s) => ({ ...s, hidden: !s.hidden }));
  /** Drags the sidebar's right edge to resize it. A double-click puts it back to its usual width. */
  const startResize = (ev: React.PointerEvent<HTMLDivElement>) => {
    if (ev.button !== 0) return;
    ev.preventDefault();
    const handle = ev.currentTarget;
    handle.setPointerCapture(ev.pointerId);
    document.body.classList.add('resizing');
    const move = (e: PointerEvent) => setSide((s) => ({ ...s, width: clampSide(e.clientX) }));
    const up = () => {
      document.body.classList.remove('resizing');
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
      handle.removeEventListener('pointercancel', up);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
    handle.addEventListener('pointercancel', up);
  };
  // On Android the native onboarding (AccessActivity) replaces the tour.
  const [welcome, setWelcome] = useState(() => !isAndroid && !welcomeSeen());
  // The phone's sidebar slides over the note.
  const [drawer, setDrawer] = useState(false);
  const [syncOpen, setSyncOpen] = useState(false);
  const closeSync = useCallback(() => setSyncOpen(false), []);
  const [syncState, setSyncState] = useState<SyncStatus | null>(null);
  useEffect(() => {
    const load = () => void sync.status().then(setSyncState, () => undefined);
    load();
    const stop = sync.onChange(load);
    const stopPaired = sync.onPaired((name) => setNotice(`Paired with ${name}. Syncing now.`));
    const stopConflicts = sync.onConflicts((n) => setNotice(conflictMessage(n)));
    sync.setOffset(-new Date().getTimezoneOffset()).catch(() => undefined);
    // "Synced 2 min ago" moves on.
    const t = window.setInterval(load, 30_000);
    return () => {
      stop();
      stopPaired();
      stopConflicts();
      window.clearInterval(t);
    };
  }, []);
  const [keysOpen, setKeysOpen] = useState(false);
  const closeKeys = useCallback(() => setKeysOpen(false), []);
  // A newer version found quietly a few seconds after start-up, and the updates dialog.
  const [update, setUpdate] = useState<Update | null>(null);
  const [updatesOpen, setUpdatesOpen] = useState(false);
  const closeUpdates = useCallback(() => setUpdatesOpen(false), []);
  useEffect(() => {
    if (isPreview) return;
    const t = window.setTimeout(() => void vault.checkUpdate().then(setUpdate, () => undefined), 5000);
    return () => window.clearTimeout(t);
  }, []);
  const editorRef = useRef<EditorHandle | null>(null);
  const [focus, setFocus] = useState<'title' | 'body'>('body');
  // Bumped whenever a different note is shown, so the editor remounts then and only then.
  const [session, setSession] = useState(0);
  const [loaded, setLoaded] = useState(false);
  const [trash, setTrash] = useState<Trashed[]>([]);
  const [trashOpen, setTrashOpen] = useState(false);
  const [justCreated, setJustCreated] = useState<{ path: string } | null>(null);
  // Untouched new notes and folders. Once the user moves on from one, it is removed
  // if nothing was written in it (or put in it) and it was never named, so pressing
  // New a few times doesn't leave a trail of "Untitled" notes and "New folder"s.
  const fresh = useRef<Set<string>>(new Set());
  const updateFresh = (f: (s: Set<string>) => void) => {
    f(fresh.current);
    saveFresh(fresh.current);
  };

  const treeJson = useRef('');
  const refresh = useCallback(async () => {
    const t = await vault.tree();
    // The folder is re-read on every change on disk; only redraw when something moved.
    const json = JSON.stringify(t);
    if (json !== treeJson.current) {
      treeJson.current = json;
      setTree(t);
    }
    return t;
  }, []);
  const notes = useMemo(() => allNotes(tree), [tree]);
  const sidebarTree = useMemo(() => withoutAttachments(tree), [tree]);

  // Notes an agent (or any other program) changed since they were last opened,
  // marked with a dot in the sidebar and on tabs so its work is easy to find.
  const [changed, setChanged] = useState<Set<string>>(new Set());
  const marks = useMemo(() => {
    const exist = new Set(notes);
    return new Set([...changed].filter((p) => exist.has(p)));
  }, [changed, notes]);
  // A folder an agent created or moved stands for the notes inside it.
  useEffect(() => {
    const byFolder = notesByFolder(tree);
    setChanged((s) => {
      if (![...s].some((p) => byFolder.has(p))) return s;
      const next = new Set<string>();
      for (const p of s) for (const q of byFolder.get(p) ?? [p]) next.add(q);
      return next;
    });
  }, [tree]);
  const [recent, setRecent] = useState(loadRecent);
  useEffect(() => {
    if (!active) return;
    setRecent((r) => {
      const next = [active, ...r.filter((p) => p !== active)].slice(0, 12);
      saveRecent(next);
      return next;
    });
  }, [active]);
  const recentNotes = useMemo(() => {
    const exist = new Set(notes);
    return recent.filter((p) => exist.has(p) && !isAgentFile(p)).slice(0, 5);
  }, [recent, notes]);

  // Opening a note clears its mark.
  useEffect(() => {
    if (active) setChanged((s) => (s.has(active) ? new Set([...s].filter((p) => p !== active)) : s));
  }, [active]);

  const fail = (e: unknown) => setNotice(String(e));

  const loadTrash = useCallback(() => vault.trash().then(setTrash, () => setTrash([])), []);

  /** Removes the untouched new notes and folders, except those holding a path in `keep`. */
  const sweep = async (keep: (string | null)[]) => {
    const held = keep.filter((k): k is string => !!k);
    // Deepest first, so a new folder whose only note was left empty goes too.
    const due = [...fresh.current]
      .filter((p) => !held.some((k) => isUnder(k, p)))
      .sort((a, b) => b.split('/').length - a.split('/').length);
    if (!due.length) return;
    updateFresh((s) => due.forEach((p) => s.delete(p)));
    const gone: string[] = [];
    for (const p of due) {
      try {
        if (await vault.discard(p)) gone.push(p);
      } catch {
        /* leave it where it is */
      }
    }
    if (!gone.length) return;
    await refresh();
    setTabs((t) => t.filter((p) => !gone.some((g) => isUnder(p, g))));
  };

  const expand = (path: string) =>
    setExpanded((s) => {
      const next = new Set(s);
      for (let p = path; p; p = parentOf(p)) next.add(p);
      return next;
    });

  useEffect(() => {
    syncTitleBar();
    void loadTrash();
    void vault.info().then(setRoot);
    void refresh()
      .then((t) => {
        const notes = allNotes(t);
        const saved = loadTabs();
        let open = (saved?.tabs ?? []).filter((p) => notes.includes(p));
        let first: string | null = saved?.active && open.includes(saved.active) ? saved.active : (open[0] ?? null);
        if (!first) {
          // First run: prefer a note at the top of the folder over one inside a subfolder.
          const candidates = notes.filter((p) => !isAgentFile(p));
          first = candidates.find((p) => !p.includes('/')) ?? candidates[0] ?? null;
          open = first ? [first] : [];
        }
        setTabs(open);
        setActive(first);
        if (first) {
          expand(parentOf(first));
        }
        const paths = new Set(allPaths(t));
        updateFresh((s) => loadFresh().forEach((p) => paths.has(p) && s.add(p)));
        void sweep([first]);
        setLoaded(true);
        // With a note to open, the editor reveals the window once it has drawn.
        if (!first) revealWindow();
      })
      .catch((e) => {
        fail(e);
        revealWindow();
      });
  }, [refresh]);

  useEffect(() => {
    if (loaded) saveTabs({ tabs, active });
  }, [tabs, active, loaded]);

  const flush = () => editorRef.current?.flush() ?? Promise.resolve();

  /** Shows a note, opening a tab for it next to the current one if it has none. */
  const show = async (path: string, focusOn: 'title' | 'body' = 'body') => {
    setDrawer(false);
    await flush();
    setTabs((t) => {
      if (t.includes(path)) return t;
      const at = active ? t.indexOf(active) + 1 : t.length;
      return [...t.slice(0, at), path, ...t.slice(at)];
    });
    expand(parentOf(path));
    if (path === active) return;
    setFocus(focusOn);
    setSession((n) => n + 1);
    setActive(path);
    void sweep([path]);
  };

  const closeTab = async (path: string) => {
    if (path === active) await flush();
    const i = tabs.indexOf(path);
    const rest = tabs.filter((p) => p !== path);
    setTabs(rest);
    let next = active;
    if (path === active) {
      next = rest[Math.min(i, rest.length - 1)] ?? null;
      setSession((n) => n + 1);
      setFocus('body');
      setActive(next);
    }
    void sweep([next]);
  };

  const cycleTab = (step: number) => {
    if (!active || tabs.length < 2) return;
    const i = tabs.indexOf(active);
    void show(tabs[(i + step + tabs.length) % tabs.length]);
  };

  /** New note: at the top level, or inside `inFolder` (the + on a folder). */
  const newNote = async (inFolder = '') => {
    setDrawer(false);
    try {
      await flush();
      // The open note is a new one nobody has named or written in yet.
      const cur = active;
      const blank =
        !!cur && fresh.current.has(cur) && !editorRef.current?.dirty() && !(await vault.read(cur).catch(() => 'gone')).trim();
      // Asking for another new note in the same place: this one will do. Making a
      // second one and removing the first made the tabs and sidebar flicker.
      if (blank && parentOf(cur) === inFolder) {
        editorRef.current?.focusTitle();
        return;
      }
      // Elsewhere: remove the blank one first, so its tab can be reused in place.
      const replaced = blank && (await vault.discard(cur).catch(() => false)) ? cur : null;
      if (replaced) updateFresh((s) => s.delete(replaced));
      const path = await vault.createNote(inFolder, 'Untitled');
      updateFresh((s) => s.add(path));
      await refresh();
      if (replaced) {
        setTabs((t) => t.map((p) => (p === replaced ? path : p)));
        expand(parentOf(path));
        setFocus('title');
        setSession((n) => n + 1);
        setActive(path);
        void sweep([path]);
        return;
      }
      await show(path, 'title');
    } catch (e) {
      fail(e);
    }
  };

  const newFolder = async (inFolder = '') => {
    try {
      const path = await vault.createFolder(inFolder, 'New folder');
      updateFresh((s) => s.add(path));
      await refresh();
      expand(inFolder);
      setJustCreated({ path });
      void sweep([path, active]);
    } catch (e) {
      fail(e);
    }
  };

  /** After a rename or move, points tabs and open folders at the new path. */
  const repoint = (from: string, to: string) => {
    updateFresh((s) => {
      const moved = [...s].map((p) => movePath(p, from, to));
      s.clear();
      moved.forEach((p) => s.add(p));
    });
    setTabs((t) => t.map((p) => movePath(p, from, to)));
    setActive((cur) => (cur ? movePath(cur, from, to) : cur));
    setExpanded((s) => new Set([...s].map((p) => movePath(p, from, to))));
  };

  const rename = async (path: string, name: string) => {
    // Named by the user, so it is theirs to keep even if it stays empty.
    updateFresh((s) => s.delete(path));
    try {
      // Save first, so the open note's latest text moves with it.
      await flush();
      const to = await vault.rename(path, name);
      await refresh();
      repoint(path, to);
    } catch (e) {
      fail(e);
    }
  };

  /** Leaves only the outermost paths, since moving or trashing a folder takes what is inside. */
  const outermost = (paths: string[]) => paths.filter((p) => !paths.some((q) => q !== p && isUnder(p, q)));

  const move = async (paths: string[], into: string) => {
    const items = outermost(paths).filter((p) => parentOf(p) !== into && !isUnder(into, p));
    if (!items.length) return;
    await flush();
    for (const path of items) {
      try {
        repoint(path, await vault.move(path, into));
      } catch (e) {
        fail(e);
      }
    }
    await refresh();
    if (into) expand(into);
  };

  const remove = async (paths: string[]) => {
    // The Inbox stays (Delete key, a selection or a drag to Trash may include it).
    const items = outermost(paths).filter((p) => !isInboxFolder(p));
    if (!items.length) return;
    if (active && items.some((p) => isUnder(active, p))) await flush();
    const done: string[] = [];
    let error: unknown = null;
    for (const path of items) {
      try {
        await vault.remove(path);
        done.push(path);
      } catch (e) {
        error = e;
      }
    }
    const gone = (p: string) => done.some((d) => isUnder(p, d));
    if (done.length) {
      updateFresh((s) => [...s].forEach((p) => gone(p) && s.delete(p)));
      await refresh();
      const rest = tabs.filter((p) => !gone(p));
      if (rest.length !== tabs.length) {
        setTabs(rest);
        if (active && gone(active)) {
          // The nearest tab that is still open: the next one, else the one before.
          const i = tabs.indexOf(active);
          const next = tabs.slice(i + 1).find((p) => !gone(p)) ?? tabs.slice(0, i).reverse().find((p) => !gone(p)) ?? null;
          setSession((n) => n + 1);
          setActive(next);
        }
      }
      void loadTrash();
    }
    if (error) fail(error);
    else if (done.length)
      setNotice(done.length === 1 ? `Moved "${titleOf(done[0])}" to the trash.` : `Moved ${done.length} items to the trash.`);
  };

  const restore = async (id: string) => {
    try {
      const to = await vault.restore(id);
      await refresh();
      await loadTrash();
      expand(parentOf(to));
      setNotice(`Restored "${titleOf(to)}".`);
    } catch (e) {
      fail(e);
    }
  };

  const deleteForever = async (id: string) => {
    try {
      await vault.deleteForever(id);
      await loadTrash();
    } catch (e) {
      fail(e);
    }
  };

  const emptyTrash = async () => {
    try {
      await vault.emptyTrash();
      await loadTrash();
    } catch (e) {
      fail(e);
    }
  };

  /** Opens the note a [[link]] names, or creates it next to the current note. */
  const openWikilink = async (target: string) => {
    const found = resolveWikilink(target, notes, active ?? '');
    if (found) return show(found);
    const name = linkTarget(target);
    const folder = name.includes('/') && notes.some((p) => parentOf(p) === parentOf(name)) ? parentOf(name) : parentOf(active ?? '');
    try {
      await flush();
      const path = await vault.createNote(folder, titleOf(name));
      // Left empty, it is tidied away like any other new note.
      updateFresh((s) => s.add(path));
      await refresh();
      await show(path);
    } catch (e) {
      fail(e);
    }
  };

  // Agents (and any other program) change the folder directly. Keep the sidebar,
  // the tabs and the open note in step with what is on disk.
  const pendingRefresh = useRef<number | undefined>(undefined);
  const onChanges = useRef<(c: Changes) => void>(() => {});
  onChanges.current = (c: Changes) => {
    let current = active;
    for (const [from, to] of c.renamed) {
      repoint(from, to);
      if (current) current = movePath(current, from, to);
    }
    // Mark what somebody else changed. The open note is not marked: it reloads in
    // place and says so in the status bar.
    const outside = [
      ...c.paths.filter((p) => !changedByApp(p)),
      ...c.renamed.filter(([, to]) => !changedByApp(to)).map(([, to]) => to),
    ].filter((p) => p !== current);
    if (outside.length || c.renamed.length) {
      setChanged((s) => {
        const next = new Set([...s].map((p) => c.renamed.reduce((q, [from, to]) => movePath(q, from, to), p)));
        outside.forEach((p) => next.add(p));
        return next;
      });
    }
    // The open note was moved into another folder: show where it went.
    if (current && current !== active) expand(parentOf(current));
    if (c.trash) void loadTrash();
    if (c.structure || c.renamed.length) {
      window.clearTimeout(pendingRefresh.current);
      pendingRefresh.current = window.setTimeout(() => void reconcileRef.current(), 80);
    }
    // The app rewrites a note's links when it moves it; that needs no notice.
    if (current && c.paths.includes(current)) void editorRef.current?.reload(changedByApp(current));
  };
  useEffect(() => vault.onChange((c) => onChanges.current(c)), []);

  // The latest tabs, for code that runs after a delay.
  const now = useRef({ tabs, active });
  now.current = { tabs, active };

  /** After the folder changed on disk: drop tabs whose notes are gone. */
  const reconcile = async (second = false) => {
    let t: Entry[];
    try {
      t = await refresh();
    } catch {
      return;
    }
    const { tabs, active } = now.current;
    const exists = new Set(allNotes(t));
    const gone = tabs.filter((p) => !exists.has(p));
    if (!gone.length) return;
    const activeGone = !!active && gone.includes(active);
    // Some programs save by deleting and re-creating a file; look again before closing it.
    if (activeGone && !second) {
      window.setTimeout(() => void reconcileRef.current(true), 600);
      return;
    }
    // A note with unsaved text stays open; saving it writes it back.
    const keep = activeGone && editorRef.current?.dirty() ? active : null;
    const rest = tabs.filter((p) => exists.has(p) || p === keep);
    setTabs(rest);
    if (activeGone && !keep) {
      const i = tabs.indexOf(active!);
      const next = tabs.slice(i + 1).find((p) => rest.includes(p)) ?? tabs.slice(0, i).reverse().find((p) => rest.includes(p)) ?? null;
      setSession((n) => n + 1);
      setActive(next);
      setNotice(`"${titleOf(active!)}" was moved or deleted outside the app.`);
    }
  };

  const reconcileRef = useRef(reconcile);
  reconcileRef.current = reconcile;

  // Coming back to the window: check the open note and the sidebar against the
  // disk, in case a change was missed (for example on a network drive that reports none).
  useEffect(() => {
    const onFocus = () => {
      void editorRef.current?.reload();
      void reconcileRef.current();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, []);

  /**
   * A screenshot or file pasted with no note open goes into a new note in the
   * Inbox, so it is never lost and can be sorted later.
   */
  const pasteIntoNewNote = async (files: File[]) => {
    try {
      // With no files handed over, the picture is read from the clipboard by the app.
      const native = !files.length ? await vault.pasteImage(screenshotName()) : null;
      if (!files.length && !native) return;
      const t = await refresh();
      const inbox =
        t.find((e) => e.kind === 'folder' && /^inbox$/i.test(e.path))?.path ?? (await vault.createFolder('', 'Inbox'));
      const d = new Date();
      const p2 = (n: number) => String(n).padStart(2, '0');
      const name = `Pasted ${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${p2(d.getHours())}${p2(d.getMinutes())}`;
      const content: CardContent[] = native ? [cardFor(native, inbox)] : await saveFiles(files, inbox, fail);
      if (!content.length) return;
      const path = await vault.createNote(inbox, name);
      await vault.write(path, markdownFor(content) + '\n');
      await refresh();
      await show(path);
    } catch (e) {
      fail(e);
    }
  };

  useEffect(() => {
    if (active) return;
    const onPaste = (e: ClipboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t?.closest?.('input, textarea, [contenteditable="true"]')) return;
      const files = filesOf(e.clipboardData);
      const text = e.clipboardData?.types.some((t) => t === 'text/plain' || t === 'text/html');
      if (!files.length && text) return;
      e.preventDefault();
      void pasteIntoNewNote(files);
    };
    window.addEventListener('paste', onPaste);
    return () => window.removeEventListener('paste', onPaste);
  });

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      const k = e.key.toLowerCase();
      if (k === 'n') {
        e.preventDefault();
        void newNote();
      } else if (k === 's') {
        e.preventDefault();
        void flush();
      } else if (k === 'p') {
        e.preventDefault();
        setSearching(true);
      } else if (e.key === '/') {
        e.preventDefault();
        setKeysOpen((o) => !o);
      } else if (e.key === '\\') {
        e.preventDefault();
        toggleSidebar();
      } else if (k === 'w') {
        e.preventDefault();
        if (active) void closeTab(active);
      } else if (e.key === 'Tab') {
        e.preventDefault();
        cycleTab(e.shiftKey ? -1 : 1);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  // Save when the window is hidden or the page reloads.
  useEffect(() => {
    const onHide = () => void flush();
    const onUnload = () => void editorRef.current?.close();
    window.addEventListener('beforeunload', onUnload);
    document.addEventListener('visibilitychange', onHide);
    return () => {
      window.removeEventListener('beforeunload', onUnload);
      document.removeEventListener('visibilitychange', onHide);
    };
  }, []);

  // Closing the window (the × in the title bar, Alt+F4, the taskbar) waits for the
  // open note to be saved first; otherwise the last few keystrokes could be lost.
  useEffect(() => {
    if (isPreview) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void import('@tauri-apps/api/window').then(({ getCurrentWindow }) =>
      getCurrentWindow()
        .onCloseRequested(async (event) => {
          // Never let a stuck save keep the window open.
          const saved = editorRef.current?.close().catch(() => undefined);
          await Promise.race([saved, new Promise((r) => window.setTimeout(r, 2000))]);
          // With a device paired, the app stays by the clock and goes on syncing.
          if (await sync.hideToTray().catch(() => false)) event.preventDefault();
        })
        .then((un) => (gone ? un() : (stop = un))),
    );
    return () => {
      gone = true;
      stop?.();
    };
  }, []);

  // Android: things shared from other apps land in a note, which opens.
  const shareRef = useRef<(s: Parameters<Parameters<typeof onShare>[0]>[0]) => void>(() => {});
  shareRef.current = (shared) => {
    if (shared.open) {
      const path = shared.open;
      void refresh().then(() => show(path));
      return;
    }
    void saveShare(shared).then(
      async (o) => {
        await refresh();
        // Show what was just saved; the tour waits for the next normal start.
        setWelcome(false);
        await show(o.note);
        const what = o.added === 1 ? 'Saved' : o.added > 1 ? `Saved ${o.added} things` : 'Saved the link';
        setNotice(o.warnings[0] ?? `${what} to "${titleOf(o.note)}".`);
      },
      (e) => setNotice(`Couldn't save what was shared: ${String(e)}`),
    );
  };
  useEffect(() => onShare((s) => shareRef.current(s), () => setSyncOpen(true)), []);
  const backRef = useRef<() => boolean>(() => false);
  backRef.current = () => {
    if (searching) setSearching(false);
    else if (syncOpen) setSyncOpen(false);
    else if (updatesOpen) setUpdatesOpen(false);
    else if (drawer) setDrawer(false);
    else return false;
    return true;
  };
  useEffect(() => onBack(() => backRef.current()), []);

  useEffect(() => {
    if (!notice) return;
    const t = window.setTimeout(() => setNotice(null), 5000);
    return () => window.clearTimeout(t);
  }, [notice]);

  // Word count and when the open note was last written, for the status bar.
  const [words, setWords] = useState<number | null>(null);
  const [modified, setModified] = useState<number | null>(null);
  const [, setTick] = useState(0);
  useEffect(() => {
    setWords(null);
    setModified(null);
  }, [active]);
  useEffect(() => {
    if (!active || save.state !== 'saved') return;
    let live = true;
    vault.modified(active).then(
      (t) => live && setModified(t),
      () => live && setModified(null),
    );
    return () => {
      live = false;
    };
  }, [active, save.state]);
  // "Edited 3 min ago" counts on while the window stays open.
  useEffect(() => {
    const t = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(t);
  }, []);

  const registerEditor = useCallback((h: EditorHandle | null) => {
    editorRef.current = h;
  }, []);
  const onSaveState = useCallback((state: SaveState, message?: string) => setSave({ state, message }), []);

  return (
    <div
      className={`shell${side.hidden && !isMobile ? ' side-hidden' : ''}${isMobile ? ' mobile' : ''}${drawer ? ' drawer-open' : ''}`}
      style={{ '--side-w': `${side.width}px` } as React.CSSProperties}
    >
      {isMobile ? (
        <MobileBar
          place={active ? parentOf(active).split('/').pop() ?? '' : ''}
          marked={marks.size > 0}
          onMenu={() => setDrawer(true)}
          onSearch={() => setSearching(true)}
          onNew={() => void newNote(active && /^inbox(\/|$)/i.test(parentOf(active)) ? parentOf(active) : '')}
        />
      ) : (
        <TitleBar sidebarHidden={side.hidden} onToggleSidebar={toggleSidebar}>
          <Tabs tabs={tabs} active={active} changed={marks} onSelect={(p) => void show(p)} onClose={(p) => void closeTab(p)} onNew={() => void newNote()} />
        </TitleBar>
      )}
      <div className="app">
        {isMobile && <div className="drawer-backdrop" onClick={() => setDrawer(false)} aria-hidden />}
        <Sidebar
          tree={sidebarTree}
          openPath={active}
          expanded={expanded}
          onOpen={(p) => void show(p)}
          onToggle={(p) =>
            setExpanded((s) => {
              const next = new Set(s);
              if (!next.delete(p)) next.add(p);
              return next;
            })
          }
          onSearch={() => setSearching(true)}
          onNewNote={(f) => void newNote(f)}
          onNewFolder={(f) => void newFolder(f)}
          onRename={(p, n) => void rename(p, n)}
          onMove={(p, f) => void move(p, f)}
          onDelete={(p) => void remove(p)}
          trash={trash}
          trashOpen={trashOpen}
          onToggleTrash={() => {
            if (!trashOpen) void loadTrash();
            setTrashOpen((o) => !o);
          }}
          onRestore={(id) => void restore(id)}
          onDeleteForever={(id) => void deleteForever(id)}
          onEmptyTrash={() => void emptyTrash()}
          justCreated={justCreated}
          changed={marks}
          onShowWelcome={() => setWelcome(true)}
          onShowShortcuts={() => setKeysOpen(true)}
          onCheckUpdates={() => setUpdatesOpen(true)}
          onShowSync={() => {
            setDrawer(false);
            setSyncOpen(true);
          }}
          updateReady={update?.available ? update.latest : null}
        />
        {!side.hidden && !isMobile && (
          <div
            className="side-resize"
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize sidebar"
            title="Drag to resize. Double-click to reset."
            onPointerDown={startResize}
            onDoubleClick={() => setSide((s) => ({ ...s, width: SIDE_DEFAULT }))}
          />
        )}
        <main className="main">
          {active && (
            <ConflictBar
              path={active}
              notes={notes}
              onOpen={(p) => void show(p)}
              onNotice={setNotice}
              onBeforeChange={async () => {
                await flush();
                await refresh();
              }}
            />
          )}
          {active ? (
            <NoteEditor
              key={session}
              path={active}
              register={registerEditor}
              onSaveState={onSaveState}
              onNotice={setNotice}
              onOpenWikilink={(target) => void openWikilink(target)}
              notes={notes}
              focus={focus}
              onRename={(title) => void rename(active, title)}
              onWords={setWords}
            />
          ) : (
            <EmptyState
              recent={recentNotes}
              onNew={() => void newNote()}
              onSearch={() => setSearching(true)}
              onOpen={(p) => void show(p)}
            />
          )}
          <footer className="status">
            <span className="root" title={root}>
              {isMobile ? '' : isPreview ? 'Browser preview, nothing is saved' : root}
            </span>
            {notice && <span className="notice">{notice}</span>}
            {!isMobile && active && words !== null && (
              <span className="stat">
                {words.toLocaleString()} {words === 1 ? 'word' : 'words'}
              </span>
            )}
            {!isMobile && active && modified !== null && (
              <span className="stat" title={new Date(modified).toLocaleString()}>
                Edited {ago(modified)}
              </span>
            )}
            {syncSummary(syncState) && (
              <button
                className={`sync-chip ${syncSummary(syncState)!.tone}`}
                onClick={() => setSyncOpen(true)}
                title={syncState!.peers.map((p) => p.name).join(', ')}
              >
                <span className="sync-dot" aria-hidden />
                {syncSummary(syncState)!.text}
              </button>
            )}
            <span className={`save ${save.state}`} title={save.message}>
              {save.state === 'saved' ? 'Saved' : save.state === 'saving' ? 'Saving…' : 'Not saved'}
            </span>
          </footer>
        </main>
      </div>
      {keysOpen && <Shortcuts onClose={closeKeys} />}
      {updatesOpen && (
        <Updates known={update} onClose={closeUpdates} onBeforeInstall={() => editorRef.current?.close() ?? Promise.resolve()} />
      )}
      {syncOpen && <SyncPanel onClose={closeSync} />}
      {welcome && <Welcome onClose={() => setWelcome(false)} onSync={() => setSyncOpen(true)} />}
      {searching && <QuickSearch onOpen={(p) => void show(p)} onClose={() => setSearching(false)} />}
    </div>
  );
}
