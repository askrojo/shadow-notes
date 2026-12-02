import { describe, expect, it } from 'vitest';
import { conflictOf } from './ConflictBar';

describe('conflict copies from sync', () => {
  it('finds the note a copy belongs to and the device it came from', () => {
    expect(conflictOf('Ideas/Plan (conflict, Pixel 8).md')).toEqual({ original: 'Ideas/Plan.md', device: 'Pixel 8' });
    expect(conflictOf('Plan (conflict 2, Rohit’s PC).md')).toEqual({ original: 'Plan.md', device: 'Rohit’s PC' });
    expect(conflictOf('Plan.md')).toBeNull();
    expect(conflictOf('Conflict resolution.md')).toBeNull();
  });
});
