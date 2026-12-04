import { describe, expect, it } from 'vitest';
import { groupOf, layoutItems, notesIn, topFolders, visibleItems, widthClass, ROW_H, ROW_TAG_H, HEADER_H } from './layout';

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
      { path: 'Inbox', name: 'Inbox', count: 1 },
      { path: 'Ideas', name: 'Ideas', count: 0 },
      { path: 'Work', name: 'Work', count: 2 },
    ]);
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
