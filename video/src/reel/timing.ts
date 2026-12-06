import { Easing, interpolate, useCurrentFrame } from 'remotion';

// Instagram reel, 1080 x 1920, 30 fps. All times are seconds on the voiceover clock
// (public/reel/voiceover.wav starts at frame 0). Phrase times come from the pauses in Rohit's recording.
export const REEL = { fps: 30, width: 1080, height: 1920, seconds: 41 };

export const BEATS = {
  hook: 0,
  scattered: 3.3,
  save: 10.8,
  local: 18.7,
  agent: 23.9,
  sync: 29.35,
  end: 35.5,
} as const;

export const useS = () => useCurrentFrame() / REEL.fps;

const ease = Easing.bezier(0.22, 1, 0.36, 1);

// 0 -> 1 between second `a` and `a + d`.
export const ramp = (s: number, a: number, d = 0.35) =>
  interpolate(s, [a, a + d], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: ease });

// Fade and rise in at `a`.
export const rise = (s: number, a: number, dist = 30, d = 0.35) => {
  const i = ramp(s, a, d);
  return { opacity: i, transform: `translateY(${(1 - i) * dist}px)` };
};

// One caption: parts appear at their own times; the caption holds until `end`.
export type Part = { at: number; text: string; hl?: boolean };
export type Caption = { start: number; end: number; parts: Part[] };

export const CAPTIONS: Caption[] = [
  { start: 0.2, end: 1.95, parts: [{ at: 0.2, text: 'You saved that ' }, { at: 0.2, text: 'hook', hl: true }, { at: 0.2, text: ' last week.' }] },
  { start: 1.95, end: 3.3, parts: [{ at: 1.95, text: 'Where is it ' }, { at: 1.95, text: 'now?', hl: true }] },
  { start: 3.3, end: 7.85, parts: [
    { at: 3.3, text: 'Screenshots. ' }, { at: 4.18, text: 'Bookmarks. ' }, { at: 5.33, text: 'Notes. ' }, { at: 6.0, text: 'Messages to yourself.' },
  ] },
  { start: 7.85, end: 10.8, parts: [{ at: 7.85, text: 'Your best ideas are ' }, { at: 7.85, text: 'everywhere.', hl: true }] },
  { start: 10.8, end: 13.5, parts: [{ at: 10.8, text: 'Now ' }, { at: 10.8, text: 'one\u00a0tap', hl: true }, { at: 10.8, text: ' saves it to shadow notes.' }] },
  { start: 13.5, end: 16.95, parts: [
    { at: 13.5, text: 'Text, ' }, { at: 14.13, text: 'images, ' }, { at: 15.0, text: 'videos, ' }, { at: 15.82, text: 'PDFs.' },
  ] },
  { start: 16.95, end: 18.7, parts: [{ at: 16.95, text: 'All in ' }, { at: 16.95, text: 'one\u00a0note.', hl: true }] },
  { start: 18.7, end: 21.6, parts: [{ at: 18.7, text: 'It never leaves your phone ' }, { at: 20.4, text: 'or your laptop.' }] },
  { start: 21.6, end: 23.9, parts: [{ at: 21.6, text: 'No cloud. ', hl: true }, { at: 22.56, text: 'No account.', hl: true }] },
  { start: 23.9, end: 26.45, parts: [{ at: 23.9, text: 'Point Claude Code or Codex ' }, { at: 25.5, text: 'at the folder,' }] },
  { start: 26.45, end: 29.35, parts: [{ at: 26.45, text: 'and your saves become ' }, { at: 27.72, text: 'your\u00a0next\u00a0post.', hl: true }] },
  { start: 29.35, end: 35.5, parts: [{ at: 29.35, text: 'Your phone and PC ' }, { at: 31.07, text: 'stay ' }, { at: 31.07, text: 'in\u00a0sync', hl: true }, { at: 31.07, text: ' over your own Wi-Fi.' }] },
];

// Moments the end card reacts to.
export const END = { name: 35.56, free: 36.61, bio: 38.49 };
