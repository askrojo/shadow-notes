import React from 'react';
import { AbsoluteFill, useCurrentFrame } from 'remotion';
import { light as p, fontFamily } from '../theme';
import { prog, enter } from '../motion';
import { Logo } from '../ui/Logo';

// Scene 8: end card.
export const S8End: React.FC = () => {
  const f = useCurrentFrame();
  const mark = prog(f, 0, 18);
  const items = ['Free and open source', 'Windows', 'Android'];
  return (
    <AbsoluteFill style={{ background: p.bg, fontFamily, alignItems: 'center', justifyContent: 'center' }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 34, opacity: mark, transform: `scale(${0.94 + mark * 0.06})` }}>
        <Logo size={132} />
        <div style={{ fontSize: 112, fontWeight: 700, letterSpacing: '-0.035em', color: p.text }}>shadow notes</div>
      </div>
      <div style={{ ...enter(f, 16), display: 'flex', gap: 22, marginTop: 52, fontSize: 32, color: p.muted, alignItems: 'center' }}>
        {items.map((t, i) => (
          <React.Fragment key={t}>
            {i ? <span style={{ width: 7, height: 7, borderRadius: 4, background: p.accent }} /> : null}
            <span style={{ color: i === 0 ? p.text : p.muted, fontWeight: i === 0 ? 600 : 400 }}>{t}</span>
          </React.Fragment>
        ))}
      </div>
      <div style={{ ...enter(f, 26), marginTop: 30, fontSize: 34, fontWeight: 600, color: p.accent }}>shadownotes.co</div>
    </AbsoluteFill>
  );
};
