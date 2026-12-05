import React from 'react';
import { useCurrentFrame } from 'remotion';
import { enter } from '../motion';
import { fontFamily, Palette } from '../theme';

// One headline + optional sub-line, always in the same spot (left column, upper third).
export const Headline: React.FC<{ p: Palette; title: string; sub?: string; start?: number; end?: number; width?: number }> = ({ p, title, sub, start = 4, end, width = 560 }) => {
  const f = useCurrentFrame();
  return (
    <div style={{ position: 'absolute', left: 120, top: 250, width, fontFamily }}>
      <div style={{ ...enter(f, start, end), fontSize: 68, fontWeight: 650 as React.CSSProperties['fontWeight'], lineHeight: 1.08, letterSpacing: '-0.02em', color: p.text }}>{title}</div>
      {sub ? (
        <div style={{ ...enter(f, start + 10, end), marginTop: 28, fontSize: 28, lineHeight: 1.45, color: p.muted }}>
          {sub.split(' · ').map((s, i) => (
            <div key={i} style={{ display: 'flex', alignItems: 'center', gap: 14 }}>
              <span style={{ width: 8, height: 8, borderRadius: 4, background: p.accent, flex: 'none' }} />
              {s}
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
};
