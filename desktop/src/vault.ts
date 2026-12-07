// Typed access to the Shadow folder. Inside the desktop app every call goes to the
// Rust side (src-tauri/src/vault.rs). In a plain browser (`npm run dev` without
// Tauri) it falls back to an in-memory folder so the UI can be worked on quickly.

import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { isAndroid } from './platform';
import { pickFolder, type FolderPick } from './android';

export type Entry = {
  name: string;
  path: string;
  kind: 'folder' | 'note';
  children?: Entry[];
};

/** A search match. `modified` (ms since 1970) where the search knows it (the phone app). */
export type Hit = { path: string; title: string; snippet: string; modified?: number };
export type Trashed = { id: string; original: string; kind: 'folder' | 'note'; deletedAt: number };

/** The result of a save. `conflict` means the file changed on disk since it was read, so nothing was written. */
export type Saved = { status: 'saved' } | { status: 'conflict'; disk: string };

/** What changed in the notes folder outside the app (or by the app itself; the editor tells them apart). */
export type Changes = {
  /** Notes and folders written, created or removed. */
  paths: string[];
  /** Moved or renamed, as [from, to]. */
  renamed: [string, string][];
  /** Something appeared, disappeared or moved. */
  structure: boolean;
  /** Something changed in the trash. */
  trash: boolean;
};

/** One note on the phone's Home: its path, when it changed, and a line of its text (null until read). */
export type HomeRow = { path: string; modified: number; size: number; preview: string | null };
/** What the phone's Home lists: every note and every folder (parents before children). */
export type HomeData = { notes: HomeRow[]; folders: string[] };

/** A file a note links to, found on disk. */
export type Found = {
  /** Full path on this computer. */
  path: string;
  /** Path inside the notes folder. */
  rel: string;
  size: number;
  /** Found by file name because the link no longer pointed at it. */
  moved: boolean;
  /** A real PDF (checked by its content), which may be shown inside the note. */
  pdf?: boolean;
};

/** What a link card shows. `image` is a data: URL or empty. */
export type Preview = { url: string; title: string; site: string; description: string; image: string };

/** Whether the browser extension can save into the notes folder. */
export type BrowserExtension = {
  /** Browsers that can reach the app ("Chrome", "Edge", "Brave"). */
  browsers: string[];
  /** The copy of the extension that came with the app, for "Load unpacked". */
  extensionFolder: string | null;
  /** The Chrome Web Store page, once the extension is listed there. */
  storeUrl: string | null;
};

/** Something that can open the notes folder: the file manager, a terminal, or an installed agent. */
/** What "Check for updates" found on GitHub. */
export type Update = { current: string; latest: string; available: boolean; url: string | null; size: number };

export interface Vault {
  info(): Promise<string>;
  tree(): Promise<Entry[]>;
  /** Every note with a line of its text, and every folder, for the phone's Home. */
  home(): Promise<HomeData>;
  /**
   * Calls `listener` when more of Home's preview lines have been read (they are
   * read after the list is on screen). Returns a function that stops it.
   */
  onHomePreviews(listener: () => void): () => void;
  read(path: string): Promise<string>;
  /** When a note was last written, in milliseconds since 1970. */
  modified(path: string): Promise<number>;
  /**
   * Saves a note. With `expected` (the text the app last read or wrote), nothing is
   * written if the file holds something else by now, and that text comes back.
   */
  write(path: string, content: string, expected?: string): Promise<Saved>;
  /** Puts `content` in the trash as a deleted copy of the note at `path`. */
  trashCopy(path: string, content: string): Promise<void>;
  /** Calls `listener` whenever something changes in the notes folder. Returns a function that stops it. */
  onChange(listener: (changes: Changes) => void): () => void;
  createNote(folder: string, title: string): Promise<string>;
  createFolder(parent: string, name: string): Promise<string>;
  rename(path: string, name: string): Promise<string>;
  /** Moves a note or folder into `folder` ("" is the top) and returns its new path. */
  move(path: string, folder: string): Promise<string>;
  search(query: string): Promise<Hit[]>;
  /** Moves a note or folder to the trash. */
  remove(path: string): Promise<void>;
  trash(): Promise<Trashed[]>;
  /** Puts a trashed item back where it was and returns its path. */
  restore(id: string): Promise<string>;
  deleteForever(id: string): Promise<void>;
  emptyTrash(): Promise<void>;
  /** Removes a note with nothing written in it, or an empty folder. False if it was kept. */
  discard(path: string): Promise<boolean>;
  /**
   * The phone's Settings › Change folder: Android's folder picker, then the app
   * starts again on the new folder (so 'changed' may never come back there).
   */
  changeFolder(): Promise<FolderPick>;
  /** Asks GitHub whether a newer version has been released. */
  checkUpdate(): Promise<Update>;
  /** Downloads and starts the installer from `url`; the app closes and reopens upgraded. */
  installUpdate(): Promise<void>;
  /** Copies a file into Attachments/<year>-<month>/ and returns its path in the notes folder. */
  saveAttachment(name: string, bytes: Uint8Array): Promise<string>;
  /** Saves a picture on the system clipboard as `name`; null when there is none. */
  pasteImage(name: string): Promise<string | null>;
  /** The file the note at `note` links to as `target`, or null. */
  findAttachment(note: string, target: string): Promise<Found | null>;
  /** A URL the window can show a found file with. */
  fileUrl(found: Found): string;
  /** Opens an attached file in its usual app, or shows it in File Explorer. */
  openAttachment(rel: string, reveal?: boolean): Promise<void>;
  /** Title, site and picture of a web page, for a link card. */
  linkPreview(url: string): Promise<Preview>;
  /** Whether saving from the browser is set up. */
  browserExtension(): Promise<BrowserExtension>;
  /** Sets up saving from the browser again. */
  connectBrowsers(): Promise<void>;
  /** Shows the extension's folder in File Explorer. */
  showExtensionFolder(): Promise<void>;
}

const tauriVault: Vault = {
  info: () => invoke('vault_info'),
  tree: () => invoke('list_tree'),
  home: () => invoke('home_list'),
  onHomePreviews: (listener) => {
    let stop: (() => void) | null = null;
    let stopped = false;
    void listen('home-previews', () => listener()).then((un) => (stopped ? un() : (stop = un)));
    return () => {
      stopped = true;
      stop?.();
    };
  },
  read: (path) => invoke('read_note', { path }),
  modified: (path) => invoke('note_modified', { path }),
  write: (path, content, expected) => invoke('write_note', { path, content, expected: expected ?? null }),
  trashCopy: (path, content) => invoke('trash_copy', { path, content }),
  onChange: (listener) => {
    let stop: (() => void) | null = null;
    let stopped = false;
    void listen<Changes>('vault-changed', (e) => listener(e.payload)).then((un) => (stopped ? un() : (stop = un)));
    return () => {
      stopped = true;
      stop?.();
    };
  },
  createNote: (folder, title) => invoke('create_note', { folder, title }),
  createFolder: (parent, name) => invoke('create_folder', { parent, name }),
  rename: (path, name) => invoke('rename_entry', { path, name }),
  move: (path, folder) => invoke('move_entry', { path, folder }),
  search: (query) => invoke('search_notes', { query }),
  remove: (path) => invoke('delete_entry', { path }),
  trash: () => invoke('list_trash'),
  restore: (id) => invoke('restore_entry', { id }),
  deleteForever: (id) => invoke('delete_forever', { id }),
  emptyTrash: () => invoke('empty_trash'),
  discard: (path) => invoke('discard_entry', { path }),
  changeFolder: () => pickFolder(),
  checkUpdate: () => invoke('check_update'),
  installUpdate: () => invoke('install_update'),
  // Android's WebView IPC carries JSON only: the bytes go as base64 there.
  saveAttachment: (name, bytes) =>
    isAndroid
      ? invoke('save_attachment', { name, data: base64Of(bytes) })
      : invoke('save_attachment', bytes, { headers: { 'x-file-name': encodeURIComponent(name) } }),
  pasteImage: (name) => invoke('paste_image', { name }),
  findAttachment: (note, target) => invoke('find_attachment', { note, target }),
  // On Android the picked folder has no file path: the file comes through the
  // app's shadow:// scheme, read through the notes folder (plan C7).
  fileUrl: (found) => (isAndroid ? shadowUrl(found.rel) : convertFileSrc(found.path)),
  openAttachment: (rel, reveal = false) => invoke('open_attachment', { rel, reveal }),
  linkPreview: (url) => invoke('link_preview', { url }),
  browserExtension: () => invoke('browser_extension'),
  connectBrowsers: () => invoke('connect_browsers'),
  showExtensionFolder: () => invoke('show_extension_folder'),
};

/** Stands in for an agent editing the folder, in the browser preview and in tests. */
export type FakeAgent = {
  read(path: string): string | undefined;
  write(path: string, content: string): void;
  remove(path: string): void;
  rename(from: string, to: string): void;
  /** Every note's path, sorted (for tests: what is in the folder). */
  list(): string[];
};

/** In-memory stand-in with the same naming rules as the Rust side (simplified). */
export function memoryVault(
  seed: Record<string, string> = {},
  options: { modified?: Record<string, number>; folders?: string[]; label?: string } = {},
): Vault & { agent: FakeAgent } {
  let label = options.label ?? '(in-memory preview: nothing is saved to disk)';
  const files = new Map<string, string>(Object.entries(seed));
  // When each note was last written. The seed notes count as written an hour ago.
  const mtimes = new Map<string, number>(Object.entries(options.modified ?? {}));
  const started = Date.now() - 3_600_000;
  const listeners = new Set<(c: Changes) => void>();
  const notify = (c: Partial<Changes>) =>
    listeners.forEach((l) => l({ paths: [], renamed: [], structure: false, trash: false, ...c }));
  // Like the folder watch in the app, which also reports the app's own changes a moment later.
  const echo = (c: Partial<Changes>) => void setTimeout(() => notify(c), 150);
  const folders = new Set<string>(options.folders ?? ['Inbox']);
  const blobs = new Map<string, { url: string; size: number }>();
  const trashed = new Map<string, Trashed>();
  for (const p of files.keys()) {
    const parts = p.split('/');
    for (let i = 1; i < parts.length; i++) folders.add(parts.slice(0, i).join('/'));
  }
  const join = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
  const exists = (p: string) => files.has(p) || folders.has(p);
  const unique = (dir: string, base: string, ext: string) => {
    let p = join(dir, base + ext);
    for (let n = 2; exists(p); n++) p = join(dir, `${base} ${n}${ext}`);
    return p;
  };
  const clean = (s: string) => s.replace(/[<>:"/\\|?*]/g, '-').trim().replace(/^\.+|[. ]+$/g, '');
  const build = (dir: string): Entry[] => {
    const inDir = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf('/'))) === dir;
    const out: Entry[] = [
      ...[...folders].filter(inDir).map((p) => ({ name: p.split('/').pop()!, path: p, kind: 'folder' as const, children: build(p) })),
      ...[...files.keys()].filter(inDir).map((p) => ({ name: p.split('/').pop()!, path: p, kind: 'note' as const })),
    ];
    return out.sort((a, b) => (a.kind === b.kind ? a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }) : a.kind === 'folder' ? -1 : 1));
  };
  const move = (from: string, to: string) => {
    for (const [p, c] of [...files])
      if (p === from || p.startsWith(from + '/')) {
        files.delete(p);
        files.set(to + p.slice(from.length), c);
        if (mtimes.has(p)) {
          mtimes.set(to + p.slice(from.length), mtimes.get(p)!);
          mtimes.delete(p);
        }
      }
    for (const p of [...folders]) if (p === from || p.startsWith(from + '/')) { folders.delete(p); folders.add(to + p.slice(from.length)); }
  };
  return {
    info: async () => label,
    tree: async () => build(''),
    home: async () => ({
      notes: [...files.keys()]
        .filter((p) => !p.startsWith('.') && /\.md$/i.test(p))
        .map((p) => ({ path: p, modified: mtimes.get(p) ?? started, size: files.get(p)!.length, preview: previewOf(files.get(p)!, titleOf(p)) })),
      folders: [...folders].filter((f) => !f.startsWith('.')).sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' })),
    }),
    onHomePreviews: () => () => {},
    read: async (p) => {
      if (!files.has(p)) throw new Error(`not found: ${p}`);
      return files.get(p)!;
    },
    modified: async (p) => mtimes.get(p) ?? started,
    write: async (p, c, expected) => {
      if (expected !== undefined && files.has(p) && files.get(p) !== expected) return { status: 'conflict', disk: files.get(p)! };
      const isNew = !files.has(p);
      files.set(p, c);
      mtimes.set(p, Date.now());
      echo({ paths: [p], structure: isNew });
      return { status: 'saved' };
    },
    trashCopy: async (p, c) => {
      const id = `${Date.now()}/${p.split('/').pop()}`;
      trashed.set(id, { id, original: p, kind: 'note', deletedAt: Date.now() });
      files.set(`.trash/${id}`, c);
      echo({ trash: true });
    },
    onChange: (l) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    agent: {
      read: (p) => files.get(p),
      list: () => [...files.keys()].sort(),
      write: (p, c) => {
        const isNew = !files.has(p);
        files.set(p, c);
        for (let d = parentOf(p); d; d = parentOf(d)) folders.add(d);
        notify({ paths: [p], structure: isNew });
      },
      remove: (p) => {
        files.delete(p);
        notify({ paths: [p], structure: true });
      },
      rename: (from, to) => {
        move(from, to);
        notify({ renamed: [[from, to]], structure: true });
      },
    },
    createNote: async (dir, title) => {
      const p = unique(dir, clean(title).replace(/\.md$/i, '') || 'Untitled', '.md');
      files.set(p, '');
      echo({ paths: [p], structure: true });
      return p;
    },
    createFolder: async (parent, name) => {
      const p = unique(parent, clean(name) || 'New folder', '');
      folders.add(p);
      echo({ paths: [p], structure: true });
      return p;
    },
    rename: async (p, name) => {
      let n = clean(name);
      if (!n) throw new Error('name is empty');
      if (files.has(p) && !/\.md$/i.test(n)) n += '.md';
      const to = join(p.slice(0, Math.max(0, p.lastIndexOf('/'))), n);
      if (to === p) return p;
      if (exists(to)) throw new Error(`"${n}" already exists`);
      move(p, to);
      echo({ renamed: [[p, to]], structure: true });
      return to;
    },
    move: async (p, folder) => {
      if (folder === p || folder.startsWith(p + '/')) throw new Error('cannot move a folder into itself');
      const to = join(folder, p.split('/').pop()!);
      if (to === p) return p;
      if (exists(to)) throw new Error(`"${p.split('/').pop()}" already exists there`);
      move(p, to);
      echo({ renamed: [[p, to]], structure: true });
      return to;
    },
    // Like shadow-core's search index: every word in the title or the text, title
    // matches first, then the newest; a snippet around the first match.
    search: async (q) => {
      const words = q.toLowerCase().split(/\s+/).filter(Boolean);
      if (!words.length) return [];
      const hits: (Hit & { inTitle: boolean })[] = [];
      for (const [path, text] of files) {
        if (path.startsWith('.') || !/\.md$/i.test(path)) continue;
        const title = titleOf(path);
        const lt = title.toLowerCase();
        const plain = searchText(text, title);
        const lx = plain.toLowerCase();
        const inTitle = words.every((w) => lt.includes(w));
        if (!inTitle && !words.every((w) => lt.includes(w) || lx.includes(w))) continue;
        hits.push({ path, title, snippet: snippetOf(plain, words), modified: mtimes.get(path) ?? started, inTitle });
      }
      hits.sort((a, b) => Number(b.inTitle) - Number(a.inTitle) || b.modified! - a.modified! || a.path.localeCompare(b.path));
      return hits.slice(0, 50).map(({ inTitle: _i, ...h }) => h);
    },
    remove: async (p) => {
      if (isInboxFolder(p) && folders.has(p)) throw new Error("Inbox can't be deleted");
      const id = `${Date.now()}/${p.split('/').pop()}`;
      trashed.set(id, { id, original: p, kind: files.has(p) ? 'note' : 'folder', deletedAt: Date.now() });
      move(p, `.trash/${id}`);
      echo({ paths: [p], structure: true, trash: true });
    },
    trash: async () => [...trashed.values()].sort((a, b) => b.deletedAt - a.deletedAt),
    restore: async (id) => {
      const t = trashed.get(id);
      if (!t) throw new Error('not in the trash');
      const dir = parentOf(t.original);
      for (let d = dir; d; d = parentOf(d)) folders.add(d);
      const name = titleOf(t.original);
      const to = exists(t.original) ? unique(dir, name, t.kind === 'note' ? '.md' : '') : t.original;
      move(`.trash/${id}`, to);
      trashed.delete(id);
      echo({ paths: [to], structure: true, trash: true });
      return to;
    },
    deleteForever: async (id) => {
      trashed.delete(id);
      for (const p of [...files.keys()]) if (p.startsWith(`.trash/${id}`)) files.delete(p);
      for (const p of [...folders]) if (p.startsWith(`.trash/${id}`)) folders.delete(p);
    },
    emptyTrash: async () => {
      for (const id of [...trashed.keys()]) {
        trashed.delete(id);
        for (const p of [...files.keys()]) if (p.startsWith(`.trash/${id}`)) files.delete(p);
        for (const p of [...folders]) if (p.startsWith(`.trash/${id}`)) folders.delete(p);
      }
    },
    discard: async (p) => {
      if (p === 'Inbox') return false;
      if (files.has(p)) {
        if (files.get(p)!.trim()) return false;
        files.delete(p);
        return true;
      }
      if (folders.has(p)) {
        const inside = (q: string) => q.startsWith(p + '/');
        if ([...files.keys()].some(inside) || [...folders].some(inside)) return false;
        folders.delete(p);
        return true;
      }
      return false;
    },
    // Settings › Change folder in the browser preview: the picker is pretend.
    // `window.__shadowPick` = 'cancelled' or 'same' makes it say so (tests).
    changeFolder: async () => {
      const how = (window as unknown as { __shadowPick?: FolderPick }).__shadowPick ?? 'changed';
      if (how !== 'changed') return how;
      files.clear();
      mtimes.clear();
      folders.clear();
      trashed.clear();
      const now = Date.now();
      const picked: [string, string, number][] = [
        ['Inbox/From the PC.md', 'Notes that were already in this folder\n', now - 600_000],
        ['Garden/Seeds to order.md', 'Tomatoes, basil, marigolds\n', now - 86_400_000 * 2],
      ];
      folders.add('Inbox');
      for (const [p, t, m] of picked) {
        files.set(p, t);
        mtimes.set(p, m);
        for (let d = parentOf(p); d; d = parentOf(d)) folders.add(d);
      }
      label = 'Documents/Synced notes';
      notify({ structure: true, trash: true });
      return 'changed';
    },
    checkUpdate: async () => {
      await new Promise((r) => setTimeout(r, 600));
      // Tests set window.__shadowUpdate to a newer version to see an update offered.
      const latest = (window as unknown as { __shadowUpdate?: string }).__shadowUpdate;
      if (latest) return { current: '1.1.0', latest, available: true, url: `https://github.com/askrojo/shadow-notes/releases/download/v${latest}/shadow-notes.apk`, size: 1 };
      return { current: '1.1.0', latest: '1.1.0', available: false, url: null, size: 0 };
    },
    installUpdate: async () => {
      throw new Error('The browser preview cannot install updates.');
    },
    saveAttachment: async (name, bytes) => {
      const now = new Date();
      const dir = `Attachments/${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}`;
      const clean = name.replace(/[<>:"/\\|?*]/g, '-').trim() || 'Attachment';
      const dot = clean.lastIndexOf('.');
      const [base, ext] = dot > 0 ? [clean.slice(0, dot), clean.slice(dot)] : [clean, ''];
      let p = `${dir}/${base}${ext}`;
      for (let n = 2; blobs.has(p); n++) p = `${dir}/${base} ${n}${ext}`;
      blobs.set(p, { url: URL.createObjectURL(new Blob([bytes as BlobPart])), size: bytes.length });
      return p;
    },
    findAttachment: async (note, target) => {
      const rel = joinLink(parentOf(note), target);
      const hit = rel && blobs.get(rel);
      if (rel && hit) return { path: hit.url, rel, size: hit.size, moved: false, pdf: /\.pdf$/i.test(rel) };
      const name = decodeTarget(target).split('/').pop() ?? '';
      for (const [p, b] of blobs) if (p.split('/').pop() === name) return { path: b.url, rel: p, size: b.size, moved: true, pdf: /\.pdf$/i.test(p) };
      return null;
    },
    fileUrl: (found) => found.path,
    pasteImage: async () => null,
    openAttachment: async () => {
      throw new Error('The browser preview cannot open files.');
    },
    linkPreview: async (url) => {
      const u = new URL(url);
      return { url, title: `A page on ${u.hostname}`, site: u.hostname.replace(/^www\./, ''), description: 'Link cards show the page title and picture in the app.', image: '' };
    },
    browserExtension: async () => ({ browsers: ['Chrome', 'Edge'], extensionFolder: 'C:\\Users\\you\\AppData\\Local\\shadow notes\\extension', storeUrl: 'https://chromewebstore.google.com/detail/save-to-shadow/bncglcbmoijckdeljokkgcnbelgggjfo' }),
    connectBrowsers: async () => {},
    showExtensionFolder: async () => {
      throw new Error('The browser preview has no folder to show.');
    },
  };
}

const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

const preview = inTauri ? null : previewVault();

/** The browser preview's folder. `?seed=empty` starts with no notes, `?seed=demo` with Home's sample notes. */
function previewVault() {
  const seed = typeof location !== 'undefined' ? new URLSearchParams(location.search).get('seed') : null;
  if (seed === 'empty') return memoryVault({}, { folders: ['Inbox'] });
  if (seed === 'demo') return demoVault();
  if (seed === 'many') return manyVault();
  if (seed === 'folders') return foldersVault();
  return memoryVault({
      'Welcome.md':
        '# Welcome to shadow notes\n\nThis is a preview running in the browser. Nothing here is saved.\n\n- [x] Notes are plain `.md` files\n- [ ] Highlights land in **Inbox**\n\nOpen your coding agent in your notes folder and ask it to tidy things up.\n',
      'Ideas/Pricing.md': '## Pricing notes\n\n1. Keep it free\n2. Open source\n',
      'AGENTS.md': '# Notes for agents\n\nThese are plain markdown notes. Tidy Inbox into folders.\n',
      'CLAUDE.md': '@AGENTS.md\n',
    });
}

/** Sample notes for the phone's Home, spread over the last weeks (the browser preview and its tests). */
export function demoVault(now = Date.now()): ReturnType<typeof memoryVault> {
  const day = 86_400_000;
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  const at = (daysAgo: number, h: number, m: number) => midnight.getTime() - daysAgo * day + (h * 60 + m) * 60_000;
  const notes: [string, string, number][] = [
    ['Personal/Groceries.md', '- [ ] Milk\n- [ ] Eggs\n- [ ] Coffee beans\n- [ ] Basil\n', at(0, 10, 24)],
    ['Inbox/How to price a SaaS product.md', 'youtube.com · Saved from YouTube\n\nhttps://youtube.com/watch?v=x\n', at(0, 9, 2)],
    ['Work/Client call Ramme site.md', 'Move launch to Friday. Hero copy needs another pass.\n', at(1, 18, 40)],
    ['Ideas/Book ideas.md', 'The one about quiet tools that last\n', at(1, 11, 15)],
    ['Welcome to shadow notes.md', '# Welcome to shadow notes\n\nYour notes are plain files in Documents/Shadow.\n', at(3, 9, 0)],
    ['Inbox/Podcast to try.md', 'Recommended by Sam\n', at(4, 20, 5)],
    ['Work/Roadmap.md', '## Q1\n\n1. Android app\n2. Sync\n', at(12, 14, 30)],
    ['Recipes/Dal.md', 'Lentils, cumin, ghee, turmeric\n', at(40, 19, 0)],
    ['Work/Old plan.md', 'Kept for reference\n', at(70, 8, 0)],
  ];
  return memoryVault(Object.fromEntries(notes.map(([p, t]) => [p, t])), {
    modified: Object.fromEntries(notes.map(([p, , m]) => [p, m])),
    folders: ['Inbox', 'Work', 'Ideas', 'Personal', 'Recipes', 'Empty folder'],
  });
}

/** The demo notes and 20 folders more (Rohit's many-folders case), some of them empty. */
export function foldersVault(now = Date.now()): ReturnType<typeof memoryVault> {
  const names = ['Admin', 'Books', 'Clients', 'Courses', 'Design', 'Finance', 'Fitness', 'Garden', 'Health', 'Home', 'Journal', 'Learning', 'Meetings', 'Movies', 'Music', 'Projects', 'Quotes', 'Research', 'Travel', 'Writing'];
  const files: Record<string, string> = { 'Inbox/Podcast to try.md': 'Recommended by Sam\n' };
  const modified: Record<string, number> = { 'Inbox/Podcast to try.md': now - 3_600_000 };
  names.forEach((n, i) => {
    if (i % 3 === 2) return; // every third folder is empty
    files[`${n}/Note in ${n}.md`] = `Something about ${n.toLowerCase()}\n`;
    modified[`${n}/Note in ${n}.md`] = now - (i + 1) * 7_200_000;
  });
  return memoryVault(files, { modified, folders: ['Inbox', ...names] });
}

/** 2,000 notes, as the device test makes them: for timing Home in the browser. */
export function manyVault(now = Date.now()): ReturnType<typeof memoryVault> {
  const dirs = ['Inbox', 'Work', 'Ideas', ''];
  const files: Record<string, string> = {};
  const modified: Record<string, number> = {};
  for (let i = 0; i < 2000; i++) {
    const p = `${dirs[i % 4] ? dirs[i % 4] + '/' : ''}Note ${i}.md`;
    files[p] = `# Note ${i}\n\nLine ${i} of a generated note, with a few words to show.\n`;
    modified[p] = now - i * 1_800_000;
  }
  return memoryVault(files, { modified, folders: ['Inbox', 'Work', 'Ideas'] });
}

/** A note's text as plain words for search, like shadow-core's `search::text_of` (simplified). */
export function searchText(text: string, title: string): string {
  const lines = text
    .replace(/^---\n[\s\S]*?\n---\n/, '')
    .split('\n')
    .map((l) =>
      l
        .trim()
        .replace(/^(#+|>|[-*+]|\d+[.)])\s+/, '')
        .replace(/^\[[ xX]\]\s*/, '')
        .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
        .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
        .replace(/[*_`~]|==/g, '')
        .trim(),
    )
    .filter((l) => l && !/^(```|~~~)/.test(l));
  const norm = (x: string) => x.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
  if (lines.length && norm(lines[0]) === norm(title)) lines.shift();
  return lines.join('\n');
}

/** The words around the first match, like shadow-core's `search::snippet`. */
export function snippetOf(text: string, words: string[]): string {
  const chars = [...text.replace(/\n/g, '·')];
  const lower = chars.map((c) => c.toLowerCase()[0] ?? c);
  let at = -1;
  for (const w of words) {
    const wc = [...w];
    for (let i = 0; i + wc.length <= lower.length; i++) {
      if (wc.every((c, j) => lower[i + j] === c)) {
        if (at < 0 || i < at) at = i;
        break;
      }
    }
  }
  let start = at > 32 ? at - 32 : 0;
  while (start > 0 && start < at && !/\s/.test(chars[start - 1])) start++;
  const end = Math.min(chars.length, start + 120);
  let out = chars.slice(start, end).join('').replace(/·/g, ' · ').split(/\s+/).filter(Boolean).join(' ');
  if (start > 0) out = '…' + out;
  if (end < chars.length) out += '…';
  return out;
}

/** A line of a note's text for Home, like shadow-core's `home::preview` (simplified). */
export function previewOf(text: string, title: string): string {
  const norm = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
  const out: string[] = [];
  let first = true;
  for (const raw of text.split('\n')) {
    const line = raw.trim();
    if (!line) continue;
    const clean = line
      .replace(/^(?:[#>]+|[-*+] |\[[ xX]\]|\d+[.)] )+\s*/g, '')
      .replace(/^(?:\[[ xX]\]\s*)/, '')
      .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
      .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
      .replace(/==|[*_`~]/g, '')
      .replace(/\s+/g, ' ')
      .trim();
    if (!clean) continue;
    if (first && line.startsWith('#') && norm(clean) === norm(title)) {
      first = false;
      continue;
    }
    first = false;
    out.push(clean);
    if (out.join(', ').length >= 140) break;
  }
  let s = '';
  for (const part of out) s += s ? (/[.!?:;]$/.test(s) ? ' ' : ', ') + part : part;
  return s.length > 140 ? s.slice(0, 140).trimEnd() + '…' : s;
}

// Paths the app itself changed in the last few seconds. The folder watch reports
// those changes too, a moment later; this tells them apart from an agent's.
const OWN_MS = 3000;
const own = new Map<string, number>();
function markOwn(...paths: (string | null | undefined)[]) {
  const now = Date.now();
  for (const [p, t] of own) if (now - t > OWN_MS) own.delete(p);
  for (const p of paths) if (p) own.set(p, now);
}

/** True if the app itself changed `path` (or a folder holding it) a moment ago. */
export function changedByApp(path: string): boolean {
  const now = Date.now();
  for (let p = path; p; p = parentOf(p)) {
    const t = own.get(p);
    if (t !== undefined && now - t <= OWN_MS) return true;
  }
  return false;
}

/** Notes every path a call changes, before and after it runs. */
function tracked(v: Vault): Vault {
  const after = async <T,>(run: Promise<T>, ...paths: string[]): Promise<T> => {
    markOwn(...paths);
    const out = await run;
    markOwn(...paths, typeof out === 'string' ? out : null);
    return out;
  };
  const join = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
  return {
    ...v,
    write: (p, c, e) => after(v.write(p, c, e), p),
    createNote: (f, t) => after(v.createNote(f, t)),
    createFolder: (f, n) => after(v.createFolder(f, n)),
    rename: (p, n) => after(v.rename(p, n), p),
    move: (p, f) => after(v.move(p, f), p, join(f, p.split('/').pop() ?? p)),
    remove: (p) => after(v.remove(p), p),
    restore: (id) => after(v.restore(id)),
    discard: (p) => after(v.discard(p), p),
    saveAttachment: (n, b) => after(v.saveAttachment(n, b)),
    pasteImage: (n) => after(v.pasteImage(n)),
  };
}

export const vault: Vault = tracked(preview ?? tauriVault);

// In the browser preview, `shadowAgent.write("Welcome.md", "…")` in the console
// plays the part of an agent editing the folder.
if (preview && typeof window !== 'undefined') (window as unknown as { shadowAgent: FakeAgent }).shadowAgent = preview.agent;

export const isPreview = !inTauri;

/** A file in the notes folder through the app's shadow:// scheme (lib.rs shadow_protocol). */
export function shadowUrl(rel: string): string {
  const path = rel.split('/').map(encodeURIComponent).join('/');
  return `${isAndroid ? 'http://shadow.localhost' : 'shadow://localhost'}/asset/${path}`;
}

/** A link target as a path: without `<>`, with `%20` and the like decoded. */
export function decodeTarget(target: string): string {
  let t = target.trim();
  if (t.startsWith('<') && t.endsWith('>')) t = t.slice(1, -1);
  try {
    t = decodeURIComponent(t);
  } catch {
    /* leave it as written */
  }
  return t.replace(/\\/g, '/');
}

/** True for a link to a website, an email, an anchor or an absolute path. */
export function isExternal(target: string): boolean {
  const t = target.trim().replace(/^</, '');
  if (!t || t.startsWith('/') || t.startsWith('#')) return true;
  const colon = t.indexOf(':');
  return colon >= 0 && !t.slice(0, colon).includes('/');
}

/** `dir` joined with a relative link, `.` and `..` worked out; null if it leaves the notes folder. */
export function joinLink(dir: string, target: string): string | null {
  if (isExternal(target)) return null;
  const parts = dir.split('/').filter(Boolean);
  for (const p of decodeTarget(target).split('/')) {
    if (!p || p === '.') continue;
    if (p === '..') {
      if (!parts.length) return null;
      parts.pop();
    } else parts.push(p);
  }
  return parts.length ? parts.join('/') : null;
}

/** The link a note in `fromDir` writes for a file at `rel`; `<…>` when it has spaces. */
export function linkTo(fromDir: string, rel: string): string {
  const from = fromDir.split('/').filter(Boolean);
  const to = rel.split('/').filter(Boolean);
  let common = 0;
  while (common < from.length && common < to.length && from[common] === to[common]) common++;
  const link = [...Array(from.length - common).fill('..'), ...to.slice(common)].join('/');
  return /[\s()<>]/.test(link) ? `<${link.replace(/</g, '%3C').replace(/>/g, '%3E')}>` : link;
}

export function parentOf(path: string): string {
  const i = path.lastIndexOf('/');
  return i < 0 ? '' : path.slice(0, i);
}

/** The Inbox at the top of the notes folder. Shared pages and highlights land there, so it can't be deleted. */
export const isInboxFolder = (path: string) => /^inbox\/?$/i.test(path);

export function titleOf(path: string): string {
  return (path.split('/').pop() ?? path).replace(/\.md$/i, '');
}

let revealed = false;

/**
 * The desktop window starts hidden (see tauri.conf.json). Call this once the first
 * screen has rendered. Safe to call often.
 */
export function revealWindow(): void {
  if (revealed || !inTauri) return;
  revealed = true;
  // Not requestAnimationFrame: browsers pause it while the window is hidden.
  window.setTimeout(async () => {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    const win = getCurrentWindow();
    await win.show();
    await win.setFocus();
  }, 0);
}

/**
 * The link as it should be opened, or null if it should not be opened at all.
 * Only web and mail links leave the app: a note can hold any link text (an agent
 * or a pasted page may have written it), and other kinds such as `file:`,
 * `ms-msdt:` or `search-ms:` can start programs on Windows.
 */
export function safeLink(href: string): string | null {
  const text = href.trim();
  // Control characters and spaces have no business in a link; browsers drop some
  // of them silently, which can change where the link goes.
  if (!text || /[\u0000-\u0020\u007f]/.test(text)) return null;
  let url: URL;
  try {
    url = new URL(text);
  } catch {
    return null;
  }
  if (url.protocol === 'mailto:') {
    // Some mail apps also take fields such as attach= that pick up files from the
    // computer; only the usual fields are kept.
    const fields = url.search
      .slice(1)
      .split('&')
      .filter((pair) => {
        try {
          return MAIL_FIELDS.has(decodeURIComponent(pair.split('=')[0]).toLowerCase());
        } catch {
          return false;
        }
      });
    url.search = fields.length ? `?${fields.join('&')}` : '';
  } else if (!(url.protocol === 'https:' || url.protocol === 'http:') || !HOST.test(url.hostname)) {
    return null;
  }
  // Characters a link may not hold as they are (RFC 3986). A quote in particular
  // could end the link early where Windows hands it to the browser or mail app.
  return url.href.replace(/["<>\\^`{|}]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);
}

const MAIL_FIELDS = new Set(['to', 'cc', 'bcc', 'subject', 'body']);
/** A host name or an IP address, as the URL parser leaves it (lower case, punycode). */
const HOST = /^(?:[a-z0-9_-]+\.)*[a-z0-9_-]+\.?$|^\[[0-9a-f:.]+\]$/i;

/** Opens a web or mail link in the default browser or mail app. Anything else is ignored. */
export async function openLink(href: string): Promise<void> {
  const url = safeLink(href);
  if (!url) return;
  if (inTauri) {
    const { openUrl } = await import('@tauri-apps/plugin-opener');
    await openUrl(url);
  } else {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}

/** Bytes as base64, in chunks so a big picture doesn't overflow the call stack. */
function base64Of(bytes: Uint8Array): string {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
