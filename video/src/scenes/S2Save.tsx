import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { Check, Copy, Search, Printer } from 'lucide-react';
import { light as p, fontFamily } from '../theme';
import { prog, enter } from '../motion';
import { Headline } from '../ui/Headline';
import { Phone } from '../ui/Phone';
import { Logo } from '../ui/Logo';
import { QUOTE_PRICING, QUOTE_SOURCE } from '../content';

// Scene 2: right-click "Save to Shadow" in the browser, share on Android. Both land in Inbox.
export const S2Save: React.FC = () => {
  const f = useCurrentFrame();
  const sel = prog(f, 18, 18); // selection sweep
  const menu = prog(f, 38, 8);
  const hover = f >= 46;
  const savedBrowser = prog(f, 54, 10);
  const sheet = prog(f, 26, 14);
  const tap = f >= 48;
  const savedPhone = prog(f, 56, 12);
  const out = prog(f, 100, 14);

  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <Headline p={p} title="Save anything in one click." sub="Right-click on Windows · Share on Android · Chrome extension coming soon" end={108} />

      {/* Browser */}
      <div style={{ position: 'absolute', left: 760, top: 170, opacity: 1 - out }}><div style={enter(f, 6)}>
        <div style={{ width: 650, height: 560, background: '#fff', borderRadius: 12, overflow: 'hidden', boxShadow: '0 30px 80px rgba(0,0,0,0.14), 0 0 0 1px #e4e4e0', position: 'relative' }}>
          <div style={{ height: 44, background: '#efefec', display: 'flex', alignItems: 'center', gap: 8, padding: '0 14px' }}>
            {['#e4e4e0', '#e4e4e0', '#e4e4e0'].map((c, i) => <span key={i} style={{ width: 11, height: 11, borderRadius: 6, background: c }} />)}
            <div style={{ marginLeft: 14, flex: 1, height: 28, background: '#fff', borderRadius: 14, display: 'flex', alignItems: 'center', padding: '0 14px', fontSize: 13, color: '#6b6b68' }}>{QUOTE_SOURCE}</div>
          </div>
          <div style={{ padding: '34px 44px', color: '#1c1c1c' }}>
            <div style={{ fontSize: 13, color: '#6b6b68', marginBottom: 8 }}>Field notes on pricing</div>
            <div style={{ fontSize: 30, fontWeight: 700, lineHeight: 1.2, marginBottom: 22, letterSpacing: '-0.01em' }}>Why the safe plan wins</div>
            <div style={{ fontSize: 17, lineHeight: 1.7, color: '#3a3a38' }}>
              <p style={{ margin: '0 0 14px' }}>We tested three pricing pages over six months. The pattern was the same every time.</p>
              <p style={{ margin: '0 0 14px', position: 'relative' }}>
                <span style={{ background: `linear-gradient(90deg, #b9d3ff ${sel * 100}%, transparent ${sel * 100}%)` }}>{QUOTE_PRICING}</span>
              </p>
              <p style={{ margin: 0, color: '#8a8a86' }}>That is why the middle plan, with the clearest promise, sold twice as well as the rest.</p>
            </div>
          </div>
          {/* Context menu */}
          <div style={{ position: 'absolute', left: 340, top: 360, width: 250, background: '#fff', borderRadius: 10, boxShadow: '0 12px 40px rgba(0,0,0,0.18), 0 0 0 1px #e4e4e0', padding: 6, fontSize: 14.5, opacity: menu * (1 - savedBrowser * 0.0), transform: `scale(${0.96 + menu * 0.04})`, transformOrigin: 'top left' }}>
            {[{ i: <Copy size={15} color="#6b6b68" />, t: 'Copy' }, { i: <Search size={15} color="#6b6b68" />, t: 'Search the web' }, { i: <Printer size={15} color="#6b6b68" />, t: 'Print' }].map((m, k) => (
              <div key={k} style={{ display: 'flex', gap: 10, alignItems: 'center', padding: '7px 10px', color: '#1c1c1c' }}>{m.i}{m.t}</div>
            ))}
            <div style={{ height: 1, background: '#e4e4e0', margin: '4px 0' }} />
            <div style={{ display: 'flex', gap: 10, alignItems: 'center', padding: '8px 10px', borderRadius: 6, background: hover ? '#fdeceb' : 'transparent', color: hover ? '#c4352a' : '#1c1c1c', fontWeight: 600 }}>
              <Logo size={16} /> Save to Shadow
            </div>
          </div>
          {/* cursor */}
          <svg width="22" height="22" viewBox="0 0 24 24" style={{ position: 'absolute', left: interpolate(f, [10, 36, 44, 50], [260, 350, 350, 410], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }), top: interpolate(f, [10, 36, 44, 50], [440, 348, 348, 508], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }) }}>
            <path d="M4 2l16 9-7 2-3 7z" fill="#1c1c1c" stroke="#fff" strokeWidth="1.5" />
          </svg>
          {/* toast */}
          <div style={{ position: 'absolute', left: 22, bottom: 22, background: '#fff', borderRadius: 10, padding: '10px 14px', boxShadow: '0 10px 30px rgba(0,0,0,0.16), 0 0 0 1px #e4e4e0', display: 'flex', gap: 10, alignItems: 'center', fontSize: 14, opacity: savedBrowser, transform: `translateY(${(1 - savedBrowser) * 12}px)` }}>
            <span style={{ width: 22, height: 22, borderRadius: 11, background: '#e34234', display: 'flex', alignItems: 'center', justifyContent: 'center' }}><Check size={14} color="#fff" strokeWidth={3} /></span>
            <div><div style={{ fontWeight: 600 }}>Saved to Inbox</div><div style={{ fontSize: 12, color: '#6b6b68' }}>with a link back to the page</div></div>
          </div>
        </div>
      </div></div>

      {/* Phone: share a video to shadow notes */}
      <div style={{ position: 'absolute', left: 1440, top: 250, opacity: 1 - out }}><div style={enter(f, 14, undefined, 40)}>
        <Phone bg="#0f0f10" dark>
          <div style={{ position: 'absolute', top: 34, left: 0, right: 0, height: 210, background: 'linear-gradient(120deg,#2b2d42 0%,#3d405b 50%,#81667a 100%)' }}>
            <div style={{ position: 'absolute', left: 16, top: 18, color: '#fff', fontSize: 17, fontWeight: 700, width: 200, lineHeight: 1.2 }}>Hooks that stop the scroll</div>
            <div style={{ position: 'absolute', left: 140, bottom: 0, width: 80, height: 110, borderRadius: '40px 40px 0 0', background: '#f2cc8f', opacity: 0.85 }} />
            <div style={{ position: 'absolute', left: 156, bottom: 96, width: 48, height: 48, borderRadius: 24, background: '#f4d9b4' }} />
          </div>
          <div style={{ position: 'absolute', top: 260, left: 16, right: 16 }}>
            {[80, 60, 70].map((w, i) => <div key={i} style={{ height: 9, width: `${w}%`, borderRadius: 5, background: '#2a2a2a', marginBottom: 12 }} />)}
          </div>
          {/* Share sheet */}
          <div style={{ position: 'absolute', left: 0, right: 0, bottom: 0, height: 330, background: '#fff', color: '#1c1c1c', borderRadius: '26px 26px 0 0', padding: '14px 20px', transform: `translateY(${(1 - sheet) * 340}px)` }}>
            <div style={{ width: 36, height: 4, borderRadius: 2, background: '#d6d6d2', margin: '0 auto 18px' }} />
            <div style={{ fontSize: 15, fontWeight: 600, marginBottom: 20 }}>Share</div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              {['Messages', 'shadow', 'Mail', 'Copy'].map((n) => (
                <div key={n} style={{ width: 70, display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 8, fontSize: 12 }}>
                  <div style={{ width: 54, height: 54, borderRadius: 16, background: n === 'shadow' ? '#1c1c1c' : '#ececea', display: 'flex', alignItems: 'center', justifyContent: 'center', boxShadow: n === 'shadow' && tap ? '0 0 0 4px rgba(227,66,52,0.35)' : 'none', transform: n === 'shadow' && tap && f < 52 ? 'scale(0.92)' : 'none' }}>
                    {n === 'shadow' ? <Logo size={40} tile={false} /> : null}
                  </div>
                  <span style={{ fontWeight: n === 'shadow' ? 600 : 400 }}>{n}</span>
                </div>
              ))}
            </div>
            {/* Saved sheet replaces share sheet */}
            <div style={{ position: 'absolute', inset: 0, background: '#fff', borderRadius: '26px 26px 0 0', padding: '18px 22px', opacity: savedPhone }}>
              <div style={{ width: 36, height: 4, borderRadius: 2, background: '#d6d6d2', margin: '0 auto 22px' }} />
              <div style={{ display: 'flex', gap: 12, alignItems: 'center', fontSize: 18, fontWeight: 700, marginBottom: 18 }}>
                <span style={{ width: 30, height: 30, borderRadius: 15, background: '#e34234', display: 'flex', alignItems: 'center', justifyContent: 'center' }}><Check size={18} color="#fff" strokeWidth={3} /></span>
                Saved to Inbox
              </div>
              <div style={{ background: '#f6f6f4', borderRadius: 14, padding: '12px 14px', marginBottom: 18 }}>
                <div style={{ fontWeight: 600, fontSize: 15 }}>Hooks that stop the scroll</div>
                <div style={{ color: '#6b6b68', fontSize: 13 }}>youtube.com · video and link</div>
              </div>
              <div style={{ display: 'flex', gap: 10 }}>
                <div style={{ flex: 1, textAlign: 'center', padding: '12px 0', borderRadius: 24, background: '#ececea', fontWeight: 600 }}>Undo</div>
                <div style={{ flex: 1, textAlign: 'center', padding: '12px 0', borderRadius: 24, background: '#1c1c1c', color: '#fff', fontWeight: 600 }}>Open</div>
              </div>
            </div>
          </div>
        </Phone>
      </div></div>
    </AbsoluteFill>
  );
};
