import React from 'react';
import { fontFamily } from '../theme';

// A neutral Android phone frame. Content is laid out at 360 x 780 logical px.
export const Phone: React.FC<{ children: React.ReactNode; bg?: string; dark?: boolean; style?: React.CSSProperties }> = ({ children, bg = '#fff', dark = false, style }) => (
  <div style={{ width: 380, height: 800, borderRadius: 52, background: '#111', padding: 10, boxShadow: '0 40px 90px rgba(0,0,0,0.28)', fontFamily, ...style }}>
    <div style={{ width: 360, height: 780, borderRadius: 43, overflow: 'hidden', background: bg, position: 'relative', color: dark ? '#e8e8e4' : '#1c1c1c' }}>
      <div style={{ height: 34, display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '0 26px', fontSize: 13, fontWeight: 600, position: 'relative', zIndex: 5 }}>
        <span>9:41</span>
        <span style={{ width: 12, height: 12, borderRadius: 6, background: '#000', position: 'absolute', left: '50%', marginLeft: -6 }} />
        <span style={{ display: 'flex', gap: 4, alignItems: 'center' }}>
          <span style={{ width: 14, height: 9, borderRadius: 2, border: `1.5px solid currentColor` }} />
        </span>
      </div>
      {children}
      <div style={{ position: 'absolute', bottom: 8, left: '50%', marginLeft: -55, width: 110, height: 4, borderRadius: 2, background: dark ? '#e8e8e4' : '#1c1c1c', opacity: 0.6, zIndex: 5 }} />
    </div>
  </div>
);
