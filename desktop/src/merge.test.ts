import { describe, it, expect } from 'vitest';
import { merge3 } from './merge';

const base = '# Plan\n\nIntro paragraph.\n\n- one\n- two\n\nClosing words.\n';

describe('merging edits on screen with an agent edit on disk', () => {
  it('combines changes to different paragraphs', () => {
    const mine = base.replace('Intro paragraph.', 'Intro paragraph, edited by me.');
    const theirs = base.replace('Closing words.', 'Closing words, edited by the agent.');
    expect(merge3(base, mine, theirs)).toBe(
      '# Plan\n\nIntro paragraph, edited by me.\n\n- one\n- two\n\nClosing words, edited by the agent.\n',
    );
  });

  it('keeps lines the agent added and lines I added in other places', () => {
    const mine = base.replace('- two\n', '- two\n- three\n');
    const theirs = base + '\nAdded by the agent.\n';
    expect(merge3(base, mine, theirs)).toBe(
      '# Plan\n\nIntro paragraph.\n\n- one\n- two\n- three\n\nClosing words.\n\nAdded by the agent.\n',
    );
  });

  it('takes a line once when both made the same change', () => {
    const both = base.replace('- one', '- uno');
    expect(merge3(base, both, both)).toBe(both);
    const mine = both.replace('Intro', 'Opening');
    expect(merge3(base, mine, both)).toBe(mine);
  });

  it('gives up when both changed the same paragraph differently', () => {
    const mine = base.replace('Intro paragraph.', 'My intro.');
    const theirs = base.replace('Intro paragraph.', 'Agent intro.');
    expect(merge3(base, mine, theirs)).toBeNull();
  });

  it('gives up when both inserted at the same place', () => {
    const mine = base.replace('- two\n', '- two\n- mine\n');
    const theirs = base.replace('- two\n', '- two\n- theirs\n');
    expect(merge3(base, mine, theirs)).toBeNull();
  });

  it('handles a deletion on one side and an edit elsewhere', () => {
    const mine = base.replace('Intro paragraph.\n\n', '');
    const theirs = base.replace('- two', '- 2');
    expect(merge3(base, mine, theirs)).toBe('# Plan\n\n- one\n- 2\n\nClosing words.\n');
  });

  it('copes with empty notes and missing final newlines', () => {
    expect(merge3('', 'mine', '')).toBe('mine');
    expect(merge3('', '', 'theirs')).toBe('theirs');
    expect(merge3('a\nb', 'A\nb', 'a\nB')).toBe('A\nB');
  });
});
