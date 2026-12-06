import { useCurrentFrame } from 'remotion';
import { Easing, interpolate } from 'remotion';

const ease = Easing.bezier(0.22, 1, 0.36, 1); // calm ease-out, no overshoot

// 0 -> 1 between frame `start` and `start + dur`.
export const prog = (frame: number, start: number, dur = 15) =>
  interpolate(frame, [start, start + dur], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: ease });

// Fade and rise in at `start`, fade out at `end` (if given).
export const enter = (frame: number, start: number, end?: number, dist = 24) => {
  const i = prog(frame, start, 15);
  const o = end === undefined ? 0 : prog(frame, end, 10);
  return { opacity: i * (1 - o), transform: `translateY(${(1 - i) * dist - o * 12}px)` };
};

// Typed text revealed at `cps` characters per second.
export const typed = (text: string, frame: number, start: number, cps = 40) => {
  const n = Math.max(0, Math.floor(((frame - start) / 30) * cps));
  return text.slice(0, n);
};

// Scene time: the whole video runs at 2/3 speed (30 s of motion stretched to 45 s), so every action is easy to follow.
export const STRETCH = 1.5;
export const useT = () => useCurrentFrame() / STRETCH;
