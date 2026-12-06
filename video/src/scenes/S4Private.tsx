import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { Cloud, FileText, Folder, Lock } from 'lucide-react';
import { light as p, fontFamily } from '../theme';
import { prog, enter } from '../motion';
import { Headline } from '../ui/Headline';
import { Phone } from '../ui/Phone';

const FILES = ['Hooks that stop the scroll.md', 'Landing page I loved.md'];
const NEW = 'Pricing psychology quotes.md';

const FileList: React.FC<{ arrive: number; size: number }> = ({ arrive, size }) => (
  <div style={{ fontSize: size, fontFamily }}>
    <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 600, marginBottom: size * 0.6 }}>
      <Folder size={size * 1.15} color={p.accent} /> Shadow
    </div>
    <div style={{ height: arrive * size * 2, opacity: arrive, overflow: 'hidden' }}>
      <Row name={NEW} size={size} hl />
    </div>
    {FILES.map((n) => <Row key={n} name={n} size={size} />)}
  </div>
);

const Row: React.FC<{ name: string; size: number; hl?: boolean }> = ({ name, size, hl }) => (
  <div style={{ display: 'flex', alignItems: 'center', gap: 8, height: size * 2, padding: '0 8px', marginLeft: size, borderRadius: 6, background: hl ? p.accentSoft : 'transparent', color: hl ? '#c4352a' : p.text, fontWeight: hl ? 600 : 400, whiteSpace: 'nowrap' }}>
    <FileText size={size} color={hl ? '#c4352a' : p.muted} /> {name}
  </div>
);

const LockBadge: React.FC<{ s: number }> = ({ s }) => (
  <div style={{ width: 46, height: 46, borderRadius: 23, background: p.text, display: 'flex', alignItems: 'center', justifyContent: 'center', opacity: s, transform: `scale(${0.7 + s * 0.3})`, boxShadow: '0 8px 20px rgba(0,0,0,0.2)' }}>
    <Lock size={22} color="#fff" />
  </div>
);

// Scene 4: the note becomes a file on your own laptop and phone. No cloud, no cap.
export const S4Private: React.FC = () => {
  const f = useCurrentFrame();
  const card = enter(f, 0, undefined, 20);
  const fold = prog(f, 16, 14); // card -> file chip
  const split = prog(f, 30, 22); // file chip travels into both devices
  const devices = enter(f, 24, undefined, 30);
  const arrive = prog(f, 46, 12);
  const cloud = prog(f, 58, 10);
  const slash = prog(f, 64, 8);
  const locks = prog(f, 70, 10);
  const bar = prog(f, 78, 20);

  const chipX = (side: number) => interpolate(split, [0, 1], [1220, side ? 1590 : 1010]);
  const chipY = (side: number) => interpolate(split, [0, 1], [430, side ? 345 : 415]);

  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <Headline p={p} title="Stays on your devices. No cloud." sub="No account · Your storage is the only limit" />

      {/* Cloud, crossed out */}
      <div style={{ position: 'absolute', left: 1220, top: 120, width: 120, height: 90, opacity: cloud, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <Cloud size={96} color="#b9b9b4" strokeWidth={1.5} />
        <div style={{ position: 'absolute', width: 140 * slash, height: 6, borderRadius: 3, background: p.accent, transform: 'rotate(-30deg)' }} />
      </div>

      {/* Laptop */}
      <div style={{ position: 'absolute', left: 760, top: 330, ...devices }}>
        <div style={{ width: 560, height: 350, background: '#1c1c1c', borderRadius: '18px 18px 0 0', padding: 14 }}>
          <div style={{ width: '100%', height: '100%', background: '#fff', borderRadius: 6, padding: '24px 28px' }}>
            <FileList arrive={arrive} size={17} />
          </div>
        </div>
        <div style={{ width: 640, height: 22, marginLeft: -40, background: '#d6d6d2', borderRadius: '0 0 16px 16px' }} />
        <div style={{ marginTop: 26, width: 560, opacity: bar }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 18, color: p.muted, marginBottom: 8 }}>
            <span>Notes storage</span><span style={{ color: p.text, fontWeight: 600 }}>Your whole drive</span>
          </div>
          <div style={{ height: 10, borderRadius: 5, background: p.line, overflow: 'hidden' }}>
            <div style={{ width: `${bar * 100}%`, height: '100%', background: p.accent }} />
          </div>
        </div>
        <div style={{ position: 'absolute', right: -14, top: -16 }}><LockBadge s={locks} /></div>
      </div>

      {/* Phone */}
      <div style={{ position: 'absolute', left: 1440, top: 250, ...devices }}>
        <div style={{ transform: 'scale(0.82)', transformOrigin: 'top left' }}>
          <Phone>
            <div style={{ padding: '30px 22px' }}><FileList arrive={arrive} size={16} /></div>
          </Phone>
        </div>
        <div style={{ position: 'absolute', right: 54, top: -16 }}><LockBadge s={locks} /></div>
      </div>

      {/* The note card folding into a file, then a copy flying to each device */}
      {split < 1 ? (
        <>
          {[0, 1].map((side) => (
            <div key={side} style={{ position: 'absolute', left: chipX(side), top: chipY(side), transform: 'translate(-50%,-50%)', opacity: card.opacity * (side === 1 ? Math.min(1, split * 4) : 1) * (1 - arrive) }}>
              <div style={{ width: interpolate(fold, [0, 1], [460, 300]), height: interpolate(fold, [0, 1], [200, 54]), background: '#fff', borderRadius: 12, boxShadow: '0 20px 50px rgba(0,0,0,0.16), 0 0 0 1px #e4e4e0', overflow: 'hidden', padding: interpolate(fold, [0, 1], [22, 14]), display: 'flex', flexDirection: 'column', justifyContent: 'center' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 10, fontWeight: 600, fontSize: interpolate(fold, [0, 1], [22, 16]) }}>
                  <FileText size={18} color={p.accent} />
                  {fold > 0.5 ? NEW : 'Pricing psychology quotes'}
                </div>
                <div style={{ opacity: 1 - fold * 2, display: fold > 0.5 ? 'none' : 'block', marginTop: 12, fontSize: 15, color: p.muted, lineHeight: 1.5 }}>
                  People don’t buy the cheapest plan. They buy the plan that makes the decision feel safe.
                </div>
              </div>
            </div>
          ))}
        </>
      ) : null}
    </AbsoluteFill>
  );
};
