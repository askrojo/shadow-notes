import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { FileText } from 'lucide-react';
import { light, dark, Palette, fontFamily } from '../theme';
import { prog, useT } from '../motion';
import { Headline } from '../ui/Headline';
import { AppWindow, Row } from '../ui/AppWindow';
import { H1, Highlight } from '../ui/Blocks';
import { QUOTE_PRICING, QUOTE_SOURCE } from '../content';

const MOVED = 'Hooks that stop the scroll';
const WX = 740, WY = 140, ROW0 = 150, RH = 32, SIDE_X = 8;

const Layer: React.FC<{ p: Palette; f: number }> = ({ p, f }) => {
  const drag = interpolate(f, [6, 26], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: (t) => 1 - Math.pow(1 - t, 3) });
  const dropped = f >= 27;
  const hover = f >= 16 && !dropped;
  const rows: Row[] = [
    { name: 'Inbox', kind: 'folder', open: true },
    { name: 'Pricing psychology quotes', kind: 'note', depth: 1, active: true },
    { name: MOVED, kind: 'note', depth: 1, style: { opacity: f >= 6 ? 0.35 * (1 - prog(f, 26, 6)) : 1, height: 32 * (1 - prog(f, 26, 8)), overflow: 'hidden' } },
    { name: 'LinkedIn ideas', kind: 'folder', open: true, glow: hover ? 1 : 0 },
    { name: 'Pricing', kind: 'folder', depth: 1 },
    { name: MOVED, kind: 'note', depth: 1, glow: dropped ? 1 - prog(f, 32, 14) : 0, style: { opacity: prog(f, 27, 6), height: 32 * prog(f, 26, 8), overflow: 'hidden' } },
    { name: 'Video ideas', kind: 'folder' },
    { name: 'Reading', kind: 'folder' },
  ];
  const gy = interpolate(drag, [0, 1], [ROW0 + RH * 2, ROW0 + RH * 3]) + 4;
  const gx = interpolate(drag, [0, 1], [SIDE_X + 26, SIDE_X + 60]);
  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <Headline p={p} title="Drag to organise. Light or dark." start={0} />
      <div style={{ position: 'absolute', left: WX, top: WY }}>
        <AppWindow p={p} rows={rows} tab="Pricing psychology quotes" width={1060} height={800}>
          <H1 p={p}>Pricing psychology quotes</H1>
          <Highlight p={p} quote={QUOTE_PRICING} source={QUOTE_SOURCE} />
        </AppWindow>
        {f >= 6 && f < 31 ? (
          <div style={{ position: 'absolute', left: gx, top: gy, display: 'flex', alignItems: 'center', gap: 8, background: p.bg, color: p.text, borderRadius: 6, padding: '4px 12px', fontSize: 13.5, boxShadow: `0 10px 26px ${p.shadow}, 0 0 0 1px ${p.line}`, transform: 'rotate(-2deg)', opacity: 1 - prog(f, 26, 4) }}>
            <FileText size={14} color={p.muted} /> {MOVED}
          </div>
        ) : null}
      </div>
    </AbsoluteFill>
  );
};

// Scene 7: drag a note into another folder, then flip to dark.
export const S7Organise: React.FC = () => {
  const f = useT();
  const d = prog(f, 42, 16);
  return (
    <AbsoluteFill>
      <Layer p={light} f={f} />
      <AbsoluteFill style={{ opacity: d, clipPath: `circle(${d * 150}% at 100% 0%)` }}>
        <Layer p={dark} f={f} />
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
