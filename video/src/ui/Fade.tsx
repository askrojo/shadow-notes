import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';

// Soft scene change: content fades in over the first frames and out over the last.
export const Fade: React.FC<{ dur: number; children: React.ReactNode; inF?: number; outF?: number }> = ({ dur, children, inF = 6, outF = 8 }) => {
  const f = useCurrentFrame();
  const o = Math.min(
    inF ? interpolate(f, [0, inF], [0, 1], { extrapolateRight: 'clamp' }) : 1,
    outF ? interpolate(f, [dur - outF, dur], [1, 0], { extrapolateLeft: 'clamp' }) : 1,
  );
  return <AbsoluteFill style={{ opacity: o }}>{children}</AbsoluteFill>;
};
