import React from 'react';
import { Play, ExternalLink, FolderOpen } from 'lucide-react';
import { Palette } from '../theme';

export const H1: React.FC<{ p: Palette; children: React.ReactNode; style?: React.CSSProperties }> = ({ p, children, style }) => (
  <div style={{ fontSize: 26, fontWeight: 700, letterSpacing: '-0.01em', marginBottom: 12, color: p.text, ...style }}>{children}</div>
);

export const Para: React.FC<{ p: Palette; children: React.ReactNode; style?: React.CSSProperties }> = ({ p, children, style }) => (
  <div style={{ fontSize: 15.5, lineHeight: 1.6, color: p.text, margin: '0 0 12px', ...style }}>{children}</div>
);

// A saved highlight: the quote, marked, with its source link under it.
export const Highlight: React.FC<{ p: Palette; quote: string; source: string; style?: React.CSSProperties }> = ({ p, quote, source, style }) => (
  <div style={{ margin: '0 0 14px', ...style }}>
    <div style={{ borderLeft: `3px solid ${p.line}`, paddingLeft: 14, fontSize: 15.5, lineHeight: 1.6 }}>
      <mark style={{ background: p.hl, color: p.text, padding: '1px 2px', borderRadius: 2 }}>{quote}</mark>
    </div>
    <div style={{ fontSize: 13, color: p.muted, marginTop: 6, paddingLeft: 17 }}>
      Source: <span style={{ color: p.accent, textDecoration: 'underline' }}>{source}</span>
    </div>
  </div>
);

// Sample picture: a warm abstract moodboard tile (drawn, no stock photo).
export const Picture: React.FC<{ w: number; h: number; style?: React.CSSProperties }> = ({ w, h, style }) => (
  <div style={{ width: w, height: h, borderRadius: 8, overflow: 'hidden', position: 'relative', margin: '0 0 14px', background: 'linear-gradient(135deg,#f6d6bd 0%,#f0b29a 45%,#d97a6c 100%)', ...style }}>
    <div style={{ position: 'absolute', left: '8%', top: '12%', width: '34%', height: '76%', borderRadius: 10, background: '#fff7ef', boxShadow: '0 10px 30px rgba(0,0,0,0.12)', padding: '12px 14px' }}>
      <div style={{ height: 10, width: '70%', background: '#1c1c1c', borderRadius: 3, marginBottom: 8 }} />
      <div style={{ height: 6, width: '90%', background: '#c9b9ac', borderRadius: 3, marginBottom: 5 }} />
      <div style={{ height: 6, width: '80%', background: '#c9b9ac', borderRadius: 3, marginBottom: 10 }} />
      <div style={{ display: 'flex', alignItems: 'baseline', gap: 8 }}><span style={{ fontSize: 28, fontWeight: 700, color: '#e34234', lineHeight: 1 }}>$29</span><span style={{ fontSize: 13, color: '#8a7a70', textDecoration: 'line-through' }}>$49</span></div>
    </div>
    <div style={{ position: 'absolute', right: '9%', top: '22%', width: '36%', height: '50%', borderRadius: '50%', background: 'radial-gradient(circle at 35% 35%, #fff2c4, #f0a35e 70%)', opacity: 0.9 }} />
  </div>
);

// PDF file card, open: a page preview shown inline.
export const PdfCard: React.FC<{ p: Palette; name: string; open?: number; ph?: number; style?: React.CSSProperties }> = ({ p, name, open = 1, ph = 150, style }) => (
  <div style={{ border: `1px solid ${p.line}`, background: p.panel, borderRadius: 12, overflow: 'hidden', margin: '0 0 14px', ...style }}>
    <div style={{ display: 'flex', alignItems: 'center', gap: 14, padding: '12px 14px' }}>
      <div style={{ width: 40, height: 46, borderRadius: 6, background: '#d64535', color: '#fff', fontSize: 11, fontWeight: 700, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>PDF</div>
      <div style={{ flex: 1 }}>
        <div style={{ fontWeight: 600, fontSize: 14.5 }}>{name}</div>
        <div style={{ fontSize: 12.5, color: p.muted }}>PDF · 4 pages · open</div>
      </div>
      <div style={{ border: `1px solid ${p.line}`, background: p.bg, borderRadius: 8, fontSize: 12.5, padding: '4px 10px', color: p.muted, display: 'flex', gap: 6, alignItems: 'center' }}>
        <FolderOpen size={13} color={p.muted} /> Show in folder
      </div>
    </div>
    <div style={{ height: ph * open, overflow: 'hidden', background: p.hover, display: 'flex', justifyContent: 'center', paddingTop: 14 }}>
      <div style={{ width: 300, height: 200, background: '#fff', borderRadius: 3, boxShadow: '0 2px 10px rgba(0,0,0,0.1)', padding: '18px 22px' }}>
        <div style={{ fontSize: 12, fontWeight: 700, color: '#1c1c1c', marginBottom: 8 }}>Pricing that converts</div>
        {[92, 100, 86, 96, 70, 0, 88, 94].map((w, i) => (
          <div key={i} style={{ height: 5, width: `${w}%`, background: w ? '#d9d9d4' : 'transparent', borderRadius: 2, marginBottom: 6 }} />
        ))}
      </div>
    </div>
  </div>
);

// YouTube link card that plays inside the note.
export const VideoCard: React.FC<{ p: Palette; title: string; playing: number; t?: number; h?: number; style?: React.CSSProperties }> = ({ p, title, playing, t = 0, h = 230, style }) => (
  <div style={{ border: `1px solid ${p.line}`, borderRadius: 12, overflow: 'hidden', margin: '0 0 14px', background: p.panel, ...style }}>
    <div style={{ position: 'relative', height: h, background: 'linear-gradient(120deg,#2b2d42 0%,#3d405b 50%,#81667a 100%)' }}>
      {/* a simple "talk" scene */}
      <div style={{ position: 'absolute', left: '42%', bottom: 0, width: 110, height: 150, borderRadius: '55px 55px 0 0', background: '#f2cc8f', opacity: 0.85, transform: `translateX(${Math.sin(t / 9) * 3}px)` }} />
      <div style={{ position: 'absolute', left: '44.5%', bottom: 132, width: 64, height: 64, borderRadius: 32, background: '#f4d9b4' }} />
      <div style={{ position: 'absolute', left: 24, top: 22, color: '#fff', fontSize: 20, fontWeight: 700, maxWidth: 260, lineHeight: 1.2 }}>Hooks that stop the scroll</div>
      <div style={{ position: 'absolute', inset: 0, display: 'flex', alignItems: 'center', justifyContent: 'center', opacity: 1 - playing }}>
        <div style={{ width: 64, height: 44, borderRadius: 12, background: '#e62117', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
          <Play size={22} color="#fff" fill="#fff" />
        </div>
      </div>
      <div style={{ position: 'absolute', left: 0, right: 0, bottom: 0, height: 4, background: 'rgba(255,255,255,0.25)', opacity: playing }}>
        <div style={{ height: 4, width: `${Math.min(100, 8 + t * 0.6)}%`, background: '#e62117' }} />
      </div>
    </div>
    <div style={{ padding: '10px 14px', display: 'flex', alignItems: 'center', gap: 8 }}>
      <div style={{ flex: 1 }}>
        <div style={{ fontWeight: 600, fontSize: 14 }}>{title}</div>
        <div style={{ fontSize: 12.5, color: p.muted }}>youtube.com</div>
      </div>
      <ExternalLink size={14} color={p.muted} />
    </div>
  </div>
);
