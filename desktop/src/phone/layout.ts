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

export type FolderInfo = { path: string; name: string; count: number };

/**
 * The top-level folders for the chips and the drawer, Inbox first, each with how
 * many notes it holds (subfolders included). A folder of pictures with no notes
 * (Attachments, assets) is left out.
 */
export function topFolders(notes: HomeRow[], folders: string[]): FolderInfo[] {
  const counts = new Map<string, number>();
  for (const n of notes) {
    const dir = parentOf(n.path);
    if (dir) counts.set(topOf(dir), (counts.get(topOf(dir)) ?? 0) + 1);
  }
  const tops = [...new Set(folders.map(topOf))].filter(
    (f) => !(/^(attachments|assets)$/i.test(f) && !counts.get(f)),
  );
  return tops
    .map((path) => ({ path, name: path, count: counts.get(path) ?? 0 }))
    .sort((a, b) => Number(isInbox(b.path)) - Number(isInbox(a.path)) || a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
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
