import { describe, expect, it } from 'vitest';
import { groupOf, layoutItems, matchFolders, notesIn, recentFolders, sessionFolders, topFolders, visibleItems, widthClass, ROW_H, ROW_TAG_H, HEADER_H } from './layout';

const now = new Date(2026, 11, 2, 15, 0).getTime(); // Wed 2 Dec 2026, 15:00
const at = (d: number, h = 12) => new Date(2026, 11, 2 - d, h).getTime();
const row = (path: string, modified: number) => ({ path, modified, size: 1, preview: null });

describe('phone Home layout', () => {
  it('picks the layout by window width (W4)', () => {
    expect([599, 600, 839, 840, 1280].map(widthClass)).toEqual(['compact', 'medium', 'medium', 'expanded', 'expanded']);
  });

  it('groups by Today, Yesterday, This week, then month', () => {
    expect(groupOf(at(0, 0), now)).toBe('Today');
    expect(groupOf(at(1, 23), now)).toBe('Yesterday');
    expect(groupOf(at(6), now)).toBe('This week');
    expect(groupOf(at(7), now)).toBe('November');
    expect(groupOf(new Date(2025, 11, 1).getTime(), now)).toBe('December 2025');
  });

  it('lists newest first, without the agent files, by folder', () => {
    const notes = [row('a.md', at(3)), row('AGENTS.md', at(0)), row('Work/b.md', at(1)), row('Work/Sub/c.md', at(0)), row('Workshop/d.md', at(0))];
    expect(notesIn(notes, '').map((n) => n.path)).toEqual(['Work/Sub/c.md', 'Workshop/d.md', 'Work/b.md', 'a.md']);
    expect(notesIn(notes, 'Work').map((n) => n.path)).toEqual(['Work/Sub/c.md', 'Work/b.md']);
  });

  it('counts notes per top folder, Inbox first, hides empty picture folders', () => {
    const notes = [row('Work/a.md', 0), row('Work/Sub/b.md', 0), row('Inbox/c.md', 0)];
    expect(topFolders(notes, ['Attachments', 'Ideas', 'Inbox', 'Work', 'Work/Sub'])).toEqual([
      { path: 'Inbox', name: 'Inbox', count: 1, last: 0 },
      { path: 'Ideas', name: 'Ideas', count: 0, last: 0 },
      { path: 'Work', name: 'Work', count: 2, last: 0 },
    ]);
  });

  it('shows the recently used folders when there are many, A to Z, and the one on screen', () => {
    const names = Array.from({ length: 20 }, (_, i) => `F${String(i).padStart(2, '0')}`);
    // F00 has the newest note, F01 the next, and so on; F19 is empty.
    const notes = names.slice(0, 19).map((n, i) => row(`${n}/a.md`, at(i)));
    const all = topFolders([...notes, row('Inbox/x.md', at(0))], ['Inbox', ...names]);
    const paths = (l: { path: string }[]) => l.map((f) => f.path);
    expect(paths(recentFolders(all, {}, 4))).toEqual(['F00', 'F01', 'F02', 'F03']);
    // Picked just now (from All folders): it is recent too, and the list stays A to Z.
    expect(paths(recentFolders(all, { F19: at(0, 23) }, 4))).toEqual(['F00', 'F01', 'F02', 'F19']);
    // The folder on screen is always shown.
    expect(paths(recentFolders(all, {}, 4, 'F10'))).toEqual(['F00', 'F01', 'F02', 'F10']);
    // All of them when they fit; Inbox never counts.
    expect(paths(recentFolders(all.slice(0, 4), {}, 4))).toEqual(['F00', 'F01', 'F02']);
    expect(paths(matchFolders(all, 'f1 9'))).toEqual(['F19']);
    expect(matchFolders(all, '').length).toBe(21);
  });

  it('keeps the chips in one order while the app is open: new ones only go at the end', () => {
    const names = Array.from({ length: 20 }, (_, i) => `F${String(i).padStart(2, '0')}`);
    const notes = names.slice(0, 19).map((n, i) => row(`${n}/a.md`, at(i)));
    const all = topFolders([...notes, row('Inbox/x.md', at(0))], ['Inbox', ...names]);
    const first = sessionFolders(null, all, {}, 4);
    expect(first).toEqual(['F00', 'F01', 'F02', 'F03']);
    // Picking a chip, or a note written in F03 making it newest, changes nothing.
    expect(sessionFolders(first, all, { F02: at(0, 23) }, 4)).toBe(first);
    const newer = all.map((f) => (f.path === 'F03' ? { ...f, last: at(0, 23) } : f));
    expect(sessionFolders(first, newer, {}, 4)).toBe(first);
    // A folder opened from All folders goes at the end, and stays after you leave it.
    const more = sessionFolders(first, all, { F15: at(0, 23) }, 4, 'F15');
    expect(more).toEqual(['F00', 'F01', 'F02', 'F03', 'F15']);
    expect(sessionFolders(more, all, {}, 4, '')).toBe(more);
    // A deleted folder keeps its place (the app shows only folders that exist), so
    // Undo brings its chip back where it was.
    const gone = all.filter((f) => f.path !== 'F01');
    expect(sessionFolders(more, gone, {}, 4)).toBe(more);
    expect(sessionFolders(more, all, {}, 4)).toBe(more);
    // With few folders, a new one is added at the end, not in A to Z order.
    const few = topFolders([row('Work/a.md', at(0))], ['Inbox', 'Work', 'Ideas']);
    const start = sessionFolders(null, few, {}, 4);
    expect(start).toEqual(['Ideas', 'Work']);
    const plus = topFolders([row('Work/a.md', at(0))], ['Inbox', 'Work', 'Ideas', 'Art']);
    expect(sessionFolders(start, plus, {}, 4, 'Art')).toEqual(['Ideas', 'Work', 'Art']);
  });

  it('lays out 2,000 notes and draws only the ones near the screen', () => {
    const notes = Array.from({ length: 2000 }, (_, i) => row(`Work/n${i}.md`, now - i * 3_600_000));
    const { items, height } = layoutItems(notes, now, true);
    const rows = items.filter((i) => i.kind === 'row').length;
    const headers = items.length - rows;
    expect(rows).toBe(2000);
    expect(height).toBe(rows * ROW_TAG_H + headers * HEADER_H);
    const seen = visibleItems(items, 50_000, 900);
    expect(seen.length).toBeLessThan(30);
    expect(seen[0].top).toBeLessThanOrEqual(50_000 - 400 + ROW_TAG_H);
    expect(layoutItems(notes.slice(0, 3), now, false).items.filter((i) => i.kind === 'row').every((i) => i.height === ROW_H)).toBe(true);
  });
});

describe('search and Trash helpers (M6)', () => {
  it('marks every search word, any case, merging overlaps', async () => {
    const { highlight } = await import('./layout');
    expect(highlight('Move Launch to Friday', 'launch')).toEqual([
      { text: 'Move ', hit: false },
      { text: 'Launch', hit: true },
      { text: ' to Friday', hit: false },
    ]);
    expect(highlight('launchpad', 'launch pad').map((p) => p.hit)).toEqual([true]);
    expect(highlight('abc', '')).toEqual([{ text: 'abc', hit: false }]);
    expect(highlight('a.b', '.')).toEqual([
      { text: 'a', hit: false },
      { text: '.', hit: true },
      { text: 'b', hit: false },
    ]);
  });

  it('counts the days Trash keeps something, and the results', async () => {
    const { daysLeft, countNotes } = await import('./layout');
    const day = 86_400_000;
    expect(daysLeft(now, now)).toBe('30 days left');
    expect(daysLeft(now - 29.5 * day, now)).toBe('1 day left');
    expect(daysLeft(now - 31 * day, now)).toBe('Goes today');
    expect([0, 1, 3, 50].map((n) => countNotes(n))).toEqual(['0 notes', '1 note', '3 notes', '50 or more notes']);
  });
});
