// The phone and tablet app (plan M4): Home (a list of notes grouped by date, with
// folder chips), the drawer (opened only from ☰), and the note. Under 600dp one
// pane; 600-839dp one centred column; 840dp and up the list and the note side by
// side (plan W4, mockup 11).
//
// Back closes what is on top first: a sheet, search, the drawer, a panel, then
// (one pane) the open note. On Home, and always in two panes, it leaves the app;
// it never clears the note in the right pane.

import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ArrowLeft, Folder, FolderPlus, Inbox, Menu, NotebookText, Plus, RefreshCw, RotateCcw, Settings, Trash2 } from 'lucide-react';
import { vault, type HomeData, type HomeRow, type Trashed } from '../vault';
import { onBack, onShare, onLeave, saveShare, reportFirstRow, reportUi, haptic, mark } from '../android';
import { sync, syncSummary, type SyncStatus } from '../sync';
import type { EditorHandle, SaveState } from '../NoteEditor';
import { ago } from '../time';
import {
  layoutItems,
  notesIn,
  parentOf,
  rowTime,
  titleOf,
  topFolders,
  visibleItems,
  widthClass,
  isInbox,
  type FolderInfo,
  type Item,
} from './layout';

const NoteEditor = lazy(() => import('../NoteEditor').then((m) => ({ default: m.NoteEditor })));
const QuickSearch = lazy(() => import('../QuickSearch').then((m) => ({ default: m.QuickSearch })));
const SyncPanel = lazy(() => import('../SyncPanel').then((m) => ({ default: m.SyncPanel })));

type Open = { path: string; focus: 'title' | 'body'; session: number };
type Snack = { id: number; text: string; undo?: () => void };
type Sheet = { kind: 'newFolder' } | { kind: 'deleteFolder'; folder: FolderInfo } | { kind: 'emptyTrash' };
type Panel = 'trash' | 'settings' | 'sync';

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
  const [searching, setSearching] = useState(false);
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [snack, setSnack] = useState<Snack | null>(null);
  /** Notes and folders just sent to the Trash, hidden before the listing catches up. */
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [save, setSave] = useState<SaveState>('saved');
  const [syncState, setSyncState] = useState<SyncStatus | null>(null);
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
  const folders = useMemo(() => (data ? topFolders(notes, data.folders.filter((f) => !hidden.has(f) && ![...hidden].some((h) => f.startsWith(h + '/')))) : []), [data, notes, hidden]);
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
        if (shell) {
          shell.remove();
          mark('saved first screen replaced');
        }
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

  const openNote = async (path: string, focus: 'title' | 'body' = 'body') => {
    setDrawer(false);
    setSearching(false);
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
    await tidy(before);
    void refresh();
  };

  const newNote = async () => {
    setDrawer(false);
    try {
      const path = await vault.createNote(filter, 'Untitled');
      fresh.current.add(path);
      void refresh();
      await openNote(path, 'title');
    } catch (e) {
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
      setFilter(path);
      setDrawer(false);
    } catch (e) {
      say(`Couldn't make the folder: ${String(e)}`);
    }
  };

  // ---- Android: shares, Back, and what the tests read ----
  const shareRef = useRef<(s: Parameters<Parameters<typeof onShare>[0]>[0]) => void>(() => {});
  shareRef.current = (shared) => {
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
      };
      const json = JSON.stringify(state);
      if (json !== last) {
        last = json;
        reportUi(state);
      }
      // The rows can be drawn a moment after the listing arrives: report again when they are.
      if (!row.at && data?.notes.length && screen === 'home' && ++tries < 20) t = window.setTimeout(send, 500);
      // With a note open, the cursor and text change without a render here: keep reporting.
      else if (open) t = window.setTimeout(send, 400);
    };
    t = window.setTimeout(send, 250);
    return () => window.clearTimeout(t);
  }, [drawer, screen, wc, open, sheet, data, save, short]);

  // Keeps a copy of Home's markup for the next cold start (public/shell.js), when
  // Home shows the top of the full list with nothing over it.
  useEffect(() => {
    if (!data || screen !== 'home' || drawer || sheet || snack || filter || open) return;
    const t = window.setTimeout(() => {
      const el = rootRef.current;
      const list = el?.querySelector('[data-test=list]');
      if (!el || !list || list.scrollTop > 0 || el.querySelector('.ph-sheet, .ph-snack, .open[data-test=drawer]')) return;
      try {
        const rows = el.querySelectorAll('.ph-row').length;
        // Style attributes as data-s: public/shell.js sets them back (the page's policy drops them in markup).
        const copy = el.cloneNode(true) as HTMLElement;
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
        if (html.length < 400_000) localStorage.setItem('shadow.shell', JSON.stringify({ v: 1, w: window.innerWidth, rows, notes: data.notes.length, html }));
      } catch {
        /* storage full or off: the next start just waits for the app */
      }
    }, 1000);
    return () => window.clearTimeout(t);
  }, [data, screen, drawer, sheet, snack, filter, open, wc]);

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
        <div className="ph-chips" role="tablist" aria-label="Folders">
          <button role="tab" aria-selected={!filter} className={`ph-chip${!filter ? ' on' : ''}`} onClick={() => setFilter('')}>
            All
          </button>
          {folders.map((f) => (
            <button
              key={f.path}
              role="tab"
              aria-selected={filter === f.path}
              className={`ph-chip${filter === f.path ? ' on' : ''}`}
              onClick={() => setFilter(filter === f.path ? '' : f.path)}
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
        <div className="ph-empty" data-test="empty">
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
        <NoteList rows={shown} now={now} tags={!filter} selected={twoPane ? open?.path ?? null : null} onOpen={(p) => void openNote(p)} onTrash={(p) => void trashNote(p)} />
      )}
      <button className={`ph-fab${snack ? ' lifted' : ''}`} onClick={() => void newNote()} aria-label="New note">
        <Plus />
        Note
      </button>
    </div>
  );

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
      </header>
      <Suspense fallback={<div className="empty" />}>
        <NoteEditor
          key={open.session}
          path={open.path}
          register={(h) => (editorRef.current = h)}
          onSaveState={(s) => setSave(s)}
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
    <div className={`ph mobile ph-${wc}${short ? ' ph-short' : ''}`} ref={rootRef}>
      {/* One tree for both layouts, the note always in the second slot: when the
          window turns between one pane and two (a phone on its side, split screen),
          the open note stays mounted, with its cursor, scroll and undo (plan W7). */}
      <div className={twoPane ? 'ph-two' : 'ph-col'}>
        {twoPane || !open ? <section className={twoPane ? 'ph-pane-list' : 'ph-solo'}>{home}</section> : null}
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

      {panel === 'trash' && <TrashPanel onClose={() => setPanel(null)} onChanged={() => void refresh()} onEmpty={() => setSheet({ kind: 'emptyTrash' })} say={say} />}
      {panel === 'settings' && <SettingsPanel onClose={() => setPanel(null)} />}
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
        {folders.filter((f) => isInbox(f.path)).map((f) => (
          <FolderItem key={f.path} f={f} on={filter === f.path} icon={<Inbox />} onPick={() => (setFilter(f.path), setDrawer(false))} onDelete={() => setSheet({ kind: 'deleteFolder', folder: f })} />
        ))}
        <div className="ph-dsub">Folders</div>
        {folders.filter((f) => !isInbox(f.path)).map((f) => (
          <FolderItem key={f.path} f={f} on={filter === f.path} icon={<Folder />} onPick={() => (setFilter(f.path), setDrawer(false))} onDelete={() => setSheet({ kind: 'deleteFolder', folder: f })} />
        ))}
        <button className="ph-di muted" onClick={() => setSheet({ kind: 'newFolder' })}>
          <FolderPlus />
          New folder
        </button>
        <div className="ph-sep" />
        <button className="ph-di" onClick={() => (setPanel('trash'), setDrawer(false))}>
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
        <button className="ph-di" onClick={() => (setPanel('settings'), setDrawer(false))}>
          <Settings />
          Settings
        </button>
        <p className="ph-dhint">Press and hold a folder to delete it.</p>
      </nav>

      {sheet && (
        <>
          <div className="ph-scrim on sheet" onClick={() => setSheet(null)} aria-hidden />
          <div className="ph-sheet" role="dialog" aria-modal>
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
            {sheet.kind === 'emptyTrash' && (
              <>
                <b>Empty Trash?</b>
                <p>Everything in Trash is deleted for good.</p>
                <div className="ph-row2">
                  <button className="ph-btn ghost" onClick={() => setSheet(null)}>
                    Cancel
                  </button>
                  <button
                    className="ph-btn danger"
                    onClick={() => {
                      setSheet(null);
                      void vault.emptyTrash().then(
                        () => window.dispatchEvent(new Event('shadow-trash')),
                        (e) => say(String(e)),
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

      {searching && (
        <Suspense fallback={null}>
          <QuickSearch onOpen={(p) => void openNote(p)} onClose={() => setSearching(false)} />
        </Suspense>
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

function FolderItem({ f, on, icon, onPick, onDelete }: { f: FolderInfo; on: boolean; icon: React.ReactNode; onPick: () => void; onDelete: () => void }) {
  const timer = useRef<number | undefined>(undefined);
  const held = useRef(false);
  const start = () => {
    held.current = false;
    timer.current = window.setTimeout(() => {
      held.current = true;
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
  rows,
  now,
  tags,
  selected,
  onOpen,
  onTrash,
}: {
  rows: HomeRow[];
  now: number;
  tags: boolean;
  selected: string | null;
  onOpen: (path: string) => void;
  onTrash: (path: string) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 800 });
  const { items, height } = useMemo(() => layoutItems(rows, now, tags), [rows, now, tags]);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    let frame = 0;
    const on = () => {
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
  }, []);
  const visible = visibleItems(items, view.top, view.height);
  return (
    <div className="ph-list" ref={box} role="list" data-test="list">
      <div style={{ height: height + 96, position: 'relative' }}>
        {visible.map((it) =>
          it.kind === 'header' ? (
            <div key={it.key} className="ph-group" style={{ top: it.top, height: it.height }} role="presentation">
              {it.label}
            </div>
          ) : (
            <NoteRow key={it.key} item={it} now={now} selected={selected === it.row.path} onOpen={onOpen} onTrash={onTrash} />
          ),
        )}
      </div>
    </div>
  );
}

/** A note on Home. Swipe it left to send it to Trash. */
function NoteRow({
  item,
  now,
  selected,
  onOpen,
  onTrash,
}: {
  item: Extract<Item, { kind: 'row' }>;
  now: number;
  selected: boolean;
  onOpen: (path: string) => void;
  onTrash: (path: string) => void;
}) {
  const { row, tag } = item;
  const el = useRef<HTMLDivElement>(null);
  const start = useRef<{ x: number; y: number; id: number; swiping: boolean } | null>(null);
  const moved = useRef(false);
  const [dx, setDx] = useState(0);
  const [gone, setGone] = useState(false);
  const reset = () => {
    start.current = null;
    setDx(0);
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
        style={{ transform: gone ? 'translateX(-110%)' : dx ? `translateX(${dx}px)` : undefined }}
        tabIndex={0}
        role="button"
        aria-label={`${titleOf(row.path)}${tag ? `, in ${tag}` : ''}`}
        data-path={row.path}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          moved.current = false;
          start.current = { x: e.clientX, y: e.clientY, id: e.pointerId, swiping: false };
        }}
        onPointerMove={(e) => {
          const s = start.current;
          if (!s) return;
          const ddx = e.clientX - s.x;
          const ddy = e.clientY - s.y;
          if (!s.swiping) {
            if (Math.abs(ddx) > 10 || Math.abs(ddy) > 10) moved.current = true;
            if (ddx < -12 && Math.abs(ddx) > Math.abs(ddy) * 1.5) {
              s.swiping = true;
              el.current?.setPointerCapture(e.pointerId);
            } else if (Math.abs(ddy) > 12 || ddx > 12) {
              start.current = null;
              return;
            } else return;
          }
          setDx(Math.min(0, ddx));
        }}
        onPointerUp={() => {
          const s = start.current;
          if (s?.swiping) {
            const w = el.current?.offsetWidth ?? 360;
            if (dx < -w * 0.35) {
              setGone(true);
              window.setTimeout(() => onTrash(row.path), 160);
            } else setDx(0);
            start.current = null;
            return;
          }
          start.current = null;
        }}
        onPointerCancel={reset}
        onClick={() => {
          if (moved.current || gone) return;
          onOpen(row.path);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') onOpen(row.path);
          if (e.key === 'Delete') onTrash(row.path);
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

function TrashPanel({ onClose, onChanged, onEmpty, say }: { onClose: () => void; onChanged: () => void; onEmpty: () => void; say: (t: string) => void }) {
  const [items, setItems] = useState<Trashed[] | null>(null);
  const load = useCallback(() => void vault.trash().then(setItems, () => setItems([])), []);
  useEffect(() => {
    load();
    window.addEventListener('shadow-trash', load);
    return () => window.removeEventListener('shadow-trash', load);
  }, [load]);
  return (
    <div className="ph-panel" role="dialog" aria-label="Trash">
      <header className="ph-ebar">
        <button className="ph-icon" aria-label="Back" onClick={onClose}>
          <ArrowLeft />
        </button>
        <span className="ph-ptitle">Trash</span>
        {!!items?.length && (
          <button className="ph-link" onClick={onEmpty}>
            Empty
          </button>
        )}
      </header>
      {items && !items.length ? (
        <div className="ph-empty">
          <b>Trash is empty</b>
          <span>Notes you delete stay here for 30 days.</span>
        </div>
      ) : (
        <div className="ph-plist">
          {items?.map((t) => (
            <div key={t.id} className="ph-trow">
              <div>
                <b>{titleOf(t.original)}</b>
                <small>
                  {parentOf(t.original) || 'Notes'} · deleted {ago(t.deletedAt)}
                </small>
              </div>
              <button
                className="ph-icon"
                aria-label={`Restore ${titleOf(t.original)}`}
                onClick={() =>
                  void vault.restore(t.id).then(
                    () => {
                      load();
                      onChanged();
                      say(`Restored “${titleOf(t.original)}”.`);
                    },
                    (e) => say(String(e)),
                  )
                }
              >
                <RotateCcw />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function SettingsPanel({ onClose }: { onClose: () => void }) {
  const [where, setWhere] = useState('');
  useEffect(() => void vault.info().then(setWhere, () => undefined), []);
  return (
    <div className="ph-panel" role="dialog" aria-label="Settings">
      <header className="ph-ebar">
        <button className="ph-icon" aria-label="Back" onClick={onClose}>
          <ArrowLeft />
        </button>
        <span className="ph-ptitle">Settings</span>
      </header>
      <div className="ph-plist">
        <div className="ph-trow">
          <div>
            <b>Notes folder</b>
            <small>{where || '…'}</small>
          </div>
        </div>
      </div>
    </div>
  );
}
