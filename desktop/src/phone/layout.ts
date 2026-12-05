// The phone's Home without React: window-size classes, grouping by date, folder
// counts and the virtual list's geometry. Kept pure so vitest can cover it.

import type { HomeRow } from '../vault';

/**
 * Layout by window width (plan W4), never by device type, so split screen and
 * foldables get the right one: under 600dp one pane; 600-839dp one centred
 * column at most 640dp wide; 840dp and up the list and the note side by side.
 */
export type WidthClass = 'compact' | 'medium' | 'expanded';
export function widthClass(width: number): WidthClass {
  if (width >= 840) return 'expanded';
  if (width >= 600) return 'medium';
  return 'compact';
}

const DAY = 86_400_000;
const startOfDay = (t: number) => {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};

// One formatter each, made once: toLocaleString with options builds a new one on
// every call, which costs about a millisecond on an older WebView (2,000 notes, 2 s).
let fmts: Record<string, Intl.DateTimeFormat> | null = null;
const fmt = (k: 'month' | 'time' | 'weekday' | 'day' | 'dayYear') => {
  fmts ??= {
    month: new Intl.DateTimeFormat(undefined, { month: 'long' }),
    time: new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }),
    weekday: new Intl.DateTimeFormat(undefined, { weekday: 'short' }),
    day: new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' }),
    dayYear: new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', year: 'numeric' }),
  };
  return fmts[k];
};
const monthNames = new Map<number, string>();

/** The heading a note changed at `t` goes under: Today, Yesterday, This week, then months. */
export function groupOf(t: number, now: number): string {
  const today = startOfDay(now);
  if (t >= today) return 'Today';
  if (t >= today - DAY) return 'Yesterday';
  if (t >= today - 6 * DAY) return 'This week';
  const d = new Date(t);
  const m = d.getMonth();
  let month = monthNames.get(m);
  if (month === undefined) {
    month = fmt('month').format(d);
    monthNames.set(m, month);
  }
  return d.getFullYear() === new Date(now).getFullYear() ? month : `${month} ${d.getFullYear()}`;
}

/** The time on a row: "10:24" today and yesterday, "Mon" this week, then "Nov 3". */
export function rowTime(t: number, now: number): string {
  const today = startOfDay(now);
  const d = new Date(t);
  if (t >= today - DAY) return fmt('time').format(d);
  if (t >= today - 6 * DAY) return fmt('weekday').format(d);
  if (d.getFullYear() === new Date(now).getFullYear()) return fmt('day').format(d);
  return fmt('dayYear').format(d);
}

export const parentOf = (p: string) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');
export const titleOf = (p: string) => (p.split('/').pop() ?? p).replace(/\.md$/i, '');
export const topOf = (p: string) => p.split('/')[0];
export const isInbox = (folder: string) => /^inbox$/i.test(topOf(folder));
/** The agent instruction files at the top of the folder are not notes to list. */
export const isAgentFile = (p: string) => /^(AGENTS|CLAUDE)\.md$/i.test(p);
const isUnder = (p: string, dir: string) => p === dir || p.startsWith(dir + '/');

/** The notes Home lists: newest first, without the agent files; only those under `folder` if one is chosen. */
export function notesIn(notes: HomeRow[], folder: string): HomeRow[] {
  return notes
    .filter((n) => !isAgentFile(n.path) && (!folder || isUnder(parentOf(n.path), folder)))
    .sort((a, b) => b.modified - a.modified || a.path.localeCompare(b.path));
}

export type FolderInfo = { path: string; name: string; count: number; /** Its newest note's time (0: none). */ last: number };

/**
 * The top-level folders for the chips and the drawer, Inbox first, each with how
 * many notes it holds (subfolders included). A folder of pictures with no notes
 * (Attachments, assets) is left out.
 */
export function topFolders(notes: HomeRow[], folders: string[]): FolderInfo[] {
  const counts = new Map<string, number>();
  const lasts = new Map<string, number>();
  for (const n of notes) {
    const dir = parentOf(n.path);
    if (!dir) continue;
    const top = topOf(dir);
    counts.set(top, (counts.get(top) ?? 0) + 1);
    lasts.set(top, Math.max(lasts.get(top) ?? 0, n.modified));
  }
  const tops = [...new Set(folders.map(topOf))].filter(
    (f) => !(/^(attachments|assets)$/i.test(f) && !counts.get(f)),
  );
  return tops
    .map((path) => ({ path, name: path, count: counts.get(path) ?? 0, last: lasts.get(path) ?? 0 }))
    .sort((a, b) => Number(isInbox(b.path)) - Number(isInbox(a.path)) || a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
}

/** How many folders the chips and the drawer show before "All folders" (Rohit's pick: recent ones). */
export const CHIP_FOLDERS = 4;
export const DRAWER_FOLDERS = 5;

/**
 * The folders besides Inbox worth showing when there is room for `n`: the ones used
 * most recently (a note written in it, or picked in the app, `picks`: path -> ms),
 * and always `keep` (the folder on screen). Listed A to Z, so they don't jump about
 * as notes change. All of them when they fit.
 */
export function recentFolders(folders: FolderInfo[], picks: Record<string, number>, n: number, keep = ''): FolderInfo[] {
  const others = folders.filter((f) => !isInbox(f.path));
  if (others.length <= n) return others;
  const score = (f: FolderInfo) => Math.max(f.last, picks[f.path] ?? 0);
  const byRecent = [...others].sort((a, b) => score(b) - score(a) || a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
  const top = byRecent.slice(0, n);
  const kept = keep && byRecent.find((f) => f.path === keep);
  if (kept && !top.includes(kept)) top[n - 1] = kept;
  const chosen = new Set(top.map((f) => f.path));
  return others.filter((f) => chosen.has(f.path));
}

/**
 * The folders the chips (or the drawer) show, as paths, kept in the same order for
 * the whole time the app is open so nothing jumps about while you switch: picked
 * once from [`recentFolders`] when the notes first load (`prev` null), then only
 * changed by adding at the end, never by reordering. A folder opened from All
 * folders or just made (`keep`) is added at the end; a new folder is too while
 * there is room for `n`. A deleted one stays in the list (the caller shows only
 * folders that exist), so it comes back in its place. The next start picks afresh.
 */
export function sessionFolders(prev: string[] | null, folders: FolderInfo[], picks: Record<string, number>, n: number, keep = ''): string[] {
  if (!prev) return recentFolders(folders, picks, n, keep).map((f) => f.path);
  const others = folders.filter((f) => !isInbox(f.path));
  const exists = new Set(others.map((f) => f.path));
  // A folder that is gone keeps its place (hidden by the caller), so Undo after a
  // delete puts its chip back where it was.
  const out = [...prev];
  if (keep && exists.has(keep) && !out.includes(keep)) out.push(keep);
  const shown = out.filter((p) => exists.has(p)).length;
  if (shown < n) {
    const have = new Set(out);
    const score = (f: FolderInfo) => Math.max(f.last, picks[f.path] ?? 0);
    const extra = others.filter((f) => !have.has(f.path)).sort((a, b) => score(b) - score(a) || a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
    for (const f of extra.slice(0, n - shown)) out.push(f.path);
  }
  return out.length === prev.length && out.every((p, i) => p === prev[i]) ? prev : out;
}

/** Folders whose name has every word of `query` (the All folders search). */
export function matchFolders(folders: FolderInfo[], query: string): FolderInfo[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return folders.filter((f) => words.every((w) => f.name.toLowerCase().includes(w)));
}

// The virtual list. Every item has a fixed height, so the list knows where each
// one is without measuring, and only the ones near the screen are drawn.
export const HEADER_H = 40;
export const ROW_H = 76;
export const ROW_TAG_H = 100;

export type Item =
  | { kind: 'header'; key: string; label: string; top: number; height: number }
  | { kind: 'row'; key: string; row: HomeRow; tag: string | null; top: number; height: number };

/** Headings and rows, top to bottom. `tags`: show each note's folder on it (the All view). */
export function layoutItems(rows: HomeRow[], now: number, tags: boolean): { items: Item[]; height: number } {
  const items: Item[] = [];
  let top = 0;
  let group = '';
  for (const row of rows) {
    const g = groupOf(row.modified, now);
    if (g !== group) {
      group = g;
      items.push({ kind: 'header', key: `h:${g}`, label: g, top, height: HEADER_H });
      top += HEADER_H;
    }
    const folder = parentOf(row.path);
    const tag = tags && folder ? folder.split('/').pop()! : null;
    const height = tag ? ROW_TAG_H : ROW_H;
    items.push({ kind: 'row', key: row.path, row, tag, top, height });
    top += height;
  }
  return { items, height: top };
}

/** The items within `overscan` pixels of the visible part (binary search: 2,000 notes stay cheap). */
export function visibleItems(items: Item[], scrollTop: number, viewHeight: number, overscan = 400): Item[] {
  const from = scrollTop - overscan;
  const to = scrollTop + viewHeight + overscan;
  let lo = 0;
  let hi = items.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (items[mid].top + items[mid].height < from) lo = mid + 1;
    else hi = mid;
  }
  const out: Item[] = [];
  for (let i = lo; i < items.length && items[i].top <= to; i++) out.push(items[i]);
  return out;
}

/**
 * `text` cut into pieces, `hit` where a search word is (any case), for <mark>
 * highlighting. Overlapping words merge into one mark.
 */
export function highlight(text: string, query: string): { text: string; hit: boolean }[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const lower = text.toLowerCase();
  // Lowercasing can change a string's length (rarely): then nothing is marked.
  if (!words.length || lower.length !== text.length) return [{ text, hit: false }];
  const on = new Array<boolean>(text.length).fill(false);
  for (const w of words) {
    for (let i = lower.indexOf(w); i >= 0; i = lower.indexOf(w, i + 1)) on.fill(true, i, i + w.length);
  }
  const out: { text: string; hit: boolean }[] = [];
  for (let i = 0; i < text.length; ) {
    let j = i;
    while (j < text.length && on[j] === on[i]) j++;
    out.push({ text: text.slice(i, j), hit: on[i] });
    i = j;
  }
  return out.length ? out : [{ text, hit: false }];
}

/** Days Trash keeps a note before it goes for good (shadow-core `trash::purge`). */
export const TRASH_DAYS = 30;

/** "29 days left", "1 day left", "Goes today" for something deleted at `deletedAt`. */
export function daysLeft(deletedAt: number, now: number): string {
  const left = TRASH_DAYS - Math.floor(Math.max(0, now - deletedAt) / DAY);
  if (left <= 0) return 'Goes today';
  return left === 1 ? '1 day left' : `${left} days left`;
}

/** "3 notes", "1 note", "50 or more notes" (search stops at 50). */
export function countNotes(n: number, limit = 50): string {
  if (n >= limit) return `${limit} or more notes`;
  return n === 1 ? '1 note' : `${n} notes`;
}

/**
 * A short fingerprint of what the saved first screen shows (All notes and the chips
 * the next start will have): when it changes, the saved picture is out of date.
 */
export function shellSignature(notes: HomeRow[], chips: string[]): string {
  let h = 0x811c9dc5;
  const add = (t: string) => {
    for (let i = 0; i < t.length; i++) h = Math.imul(h ^ t.charCodeAt(i), 0x01000193);
  };
  for (const n of notes) add(`${n.path}\u0000${n.modified}\u0000${n.preview ?? ''}\u0001`);
  add(chips.join('\u0002'));
  return `${notes.length}:${(h >>> 0).toString(36)}`;
}
