import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { Bookmark, Image as ImageIcon, Search, Heart, StickyNote } from 'lucide-react';
import { light as p, fontFamily } from '../theme';
import { prog, enter, typed } from '../motion';
import { Headline } from '../ui/Headline';

const Card: React.FC<{ x: number; y: number; r: number; w: number; start: number; children: React.ReactNode }> = ({ x, y, r, w, start, children }) => {
  const f = useCurrentFrame();
  const drift = prog(f, start, 80);
  const e = enter(f, start, undefined, 30);
  return (
    <div style={{ position: 'absolute', left: x + drift * (x - 1260) * 0.08, top: y + drift * (y - 540) * 0.08, width: w, opacity: e.opacity, transform: `${e.transform} rotate(${r + drift * r * 0.4}deg)` }}>
      <div style={{ background: '#fff', borderRadius: 14, boxShadow: '0 18px 50px rgba(0,0,0,0.12), 0 0 0 1px #e4e4e0', padding: 16, fontFamily }}>{children}</div>
    </div>
  );
};

const Label: React.FC<{ icon: React.ReactNode; text: string }> = ({ icon, text }) => (
  <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13, color: p.muted, marginBottom: 10 }}>{icon}{text}</div>
);

// Scene 1: ideas saved in many places; a search finds nothing.
export const S1Scattered: React.FC = () => {
  const f = useCurrentFrame();
  const q = typed('that pricing quote', f, 34, 30);
  const none = prog(f, 62, 8);
  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <Headline p={p} title="Saved ideas, scattered everywhere?" />

      {/* Screenshots */}
      <Card x={790} y={150} r={-5} w={300} start={2}>
        <Label icon={<ImageIcon size={15} color={p.muted} />} text="Screenshots · 2,184" />
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 6 }}>
          {['#f0b29a', '#c9d6e8', '#e8e0c9', '#d9c9e8', '#c9e8d4', '#e8c9c9'].map((c, i) => (
            <div key={i} style={{ height: 76, borderRadius: 6, background: c }} />
          ))}
        </div>
      </Card>

      {/* Bookmarks */}
      <Card x={1170} y={110} r={4} w={330} start={8}>
        <Label icon={<Bookmark size={15} color={p.muted} />} text="Bookmarks · Read later" />
        {['Why the safe plan wins', '12 landing pages to steal from', 'Thumbnail ideas thread', 'Untitled', 'Untitled (2)'].map((t, i) => (
          <div key={i} style={{ fontSize: 14, padding: '6px 0', borderTop: i ? `1px solid ${p.line}` : 'none', color: i > 2 ? p.muted : p.text }}>{t}</div>
        ))}
      </Card>

      {/* Saved posts */}
      <Card x={1560} y={260} r={-3} w={270} start={14}>
        <Label icon={<Heart size={15} color={p.muted} />} text="Saved posts · 431" />
        {[0, 1].map((i) => (
          <div key={i} style={{ display: 'flex', gap: 10, marginBottom: 10 }}>
            <div style={{ width: 34, height: 34, borderRadius: 17, background: i ? '#c9d6e8' : '#f0d2b4', flex: 'none' }} />
            <div style={{ flex: 1 }}>
              <div style={{ height: 8, width: '80%', background: '#dcdcd8', borderRadius: 4, marginBottom: 6 }} />
              <div style={{ height: 8, width: '60%', background: '#ececea', borderRadius: 4 }} />
            </div>
          </div>
        ))}
      </Card>

      {/* Old notes app */}
      <Card x={900} y={560} r={3} w={320} start={20}>
        <Label icon={<StickyNote size={15} color={p.muted} />} text="Notes" />
        <div style={{ fontSize: 14, lineHeight: 1.6, color: p.text }}>quote about pricing??<br /><span style={{ color: p.muted }}>find the link later</span></div>
      </Card>

      {/* Search that finds nothing */}
      <div style={{ position: 'absolute', left: 1300, top: 640, width: 460, ...enter(f, 26) }}>
        <div style={{ background: '#fff', borderRadius: 14, boxShadow: '0 24px 60px rgba(0,0,0,0.16), 0 0 0 1px #e4e4e0', overflow: 'hidden' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 12, padding: '16px 18px', fontSize: 19 }}>
            <Search size={20} color={p.muted} />
            <span>{q}<span style={{ opacity: Math.floor(f / 8) % 2 ? 0 : 1, color: p.accent }}>|</span></span>
          </div>
          <div style={{ height: interpolate(none, [0, 1], [0, 56]), overflow: 'hidden', borderTop: `1px solid ${p.line}`, padding: '0 18px', display: 'flex', alignItems: 'center', fontSize: 16, color: p.muted, opacity: none }}>
            No results
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
