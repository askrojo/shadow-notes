import { describe, expect, it } from 'vitest';
import { ago, countWords } from './time';

describe('countWords', () => {
  it('counts words, not punctuation or markdown', () => {
    expect(countWords('')).toBe(0);
    expect(countWords('Hello, world!')).toBe(2);
    expect(countWords("It's a well-known e.g. case — 42 times")).toBe(7);
    expect(countWords('# Title\n\n- [ ] one\n- two')).toBe(3);
    expect(countWords('नमस्ते दुनिया')).toBe(2);
  });
});

describe('ago', () => {
  const now = new Date(2026, 11, 1, 15, 0).getTime();
  it('says how long ago', () => {
    expect(ago(now - 20_000, now)).toBe('just now');
    expect(ago(now - 5 * 60_000, now)).toBe('5 min ago');
    expect(ago(now - 3 * 3_600_000, now)).toBe('3 h ago');
    expect(ago(now - 20 * 3_600_000, now)).toBe('yesterday');
    expect(ago(now - 3 * 86_400_000, now)).toBe('3 days ago');
  });
});
