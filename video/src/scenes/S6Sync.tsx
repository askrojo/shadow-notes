import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { Menu, Trash2, Wifi, Plus } from 'lucide-react';
import { light as p, fontFamily } from '../theme';
import { prog, enter, useT } from '../motion';
import { Headline } from '../ui/Headline';
import { Phone } from '../ui/Phone';
import { AppWindow, Row } from '../ui/AppWindow';
import { H1, Para } from '../ui/Blocks';

const NEW = 'Hook idea: safe choices';
const OLD = 'Old draft, ignore';
const NOTES = [
  { t: 'Pricing psychology quotes', s: 'People don’t buy the cheapest plan…', tag: 'Inbox', time: '9:12 AM' },
  { t: OLD, s: 'Pricing pages are about…', tag: 'Inbox', time: 'Yesterday' },
  { t: 'Hooks that stop the scroll', s: 'youtube.com · video and link', tag: 'Inbox', time: 'Yesterday' },
  { t: 'Landing page I loved', s: 'Crossed-out price, one clear plan', tag: 'Swipe file', time: 'Mon' },
  { t: 'Thumbnail references', s: 'Faces, big words, one colour', tag: 'Swipe file', time: 'Mon' },
];

// Scene 6: a note made on the PC appears on the phone; a swipe-delete on the phone leaves the PC too.
export const S6Sync: React.FC = () => {
  const f = useT();
  const madePc = prog(f, 14, 10);
  const pulse1 = prog(f, 26, 18); // PC -> phone
  const onPhone = prog(f, 44, 10);
  const swipe = interpolate(f, [62, 74], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const goneP = prog(f, 76, 8);
  const pulse2 = prog(f, 80, 18); // phone -> PC
  const goneC = prog(f, 98, 8);

  const pcRows: Row[] = [
    { name: 'Inbox', kind: 'folder', open: true },
    ...(madePc > 0 ? [{ name: NEW, kind: 'note' as const, depth: 1, active: true, style: { opacity: madePc, height: 32 * madePc, overflow: 'hidden' } }] : []),
    { name: 'Pricing psychology quotes', kind: 'note', depth: 1 },
    { name: OLD, kind: 'note', depth: 1, style: { opacity: 1 - goneC, height: 32 * (1 - goneC), overflow: 'hidden' } },
    { name: 'Hooks that stop the scroll', kind: 'note', depth: 1 },
    { name: 'Swipe file', kind: 'folder', open: true },
    { name: 'Landing page I loved', kind: 'note', depth: 1 },
    { name: 'Thumbnail references', kind: 'note', depth: 1 },
  ];

  const dot = (t: number, rev: boolean) => {
    const x = interpolate(rev ? 1 - t : t, [0, 1], [1290, 1440]);
    const y = 352;
    return { left: x, top: y, opacity: Math.sin(Math.min(1, Math.max(0, t)) * Math.PI) };
  };

  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <Headline p={p} title="Phone and PC, always in sync." sub="Over your own Wi-Fi · Deletes sync too" />

      {/* PC */}
      <div style={{ position: 'absolute', left: 700, top: 190, ...enter(f, 0, undefined, 30) }}>
        <div style={{ zoom: 0.78 }}>
          <AppWindow p={p} rows={pcRows} tab={madePc > 0 ? NEW : 'Pricing psychology quotes'} width={760} height={820} status={goneC > 0 ? 'Synced just now · on this Wi-Fi' : 'Saved'}>
            {madePc > 0 ? (
              <div style={{ opacity: madePc }}>
                <H1 p={p}>{NEW}</H1>
                <Para p={p}>Open with the regret, not the price.</Para>
              </div>
            ) : null}
          </AppWindow>
        </div>
      </div>

      {/* Wi-Fi link: a dashed line from PC to phone, the Wi-Fi badge above it */}
      <div style={{ position: 'absolute', left: 1290, top: 352, width: 160, borderTop: `3px dashed ${p.line}`, ...enter(f, 6) }} />
      <div style={{ position: 'absolute', left: 1324, top: 236, ...enter(f, 6) }}>
        <div style={{ width: 92, height: 92, borderRadius: 46, background: '#fff', boxShadow: '0 10px 30px rgba(0,0,0,0.1), 0 0 0 1px #e4e4e0', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
          <Wifi size={44} color={p.accent} strokeWidth={2} />
        </div>
      </div>
      {[dot(pulse1, false), dot(pulse2, true)].map((d, i) => (
        <div key={i} style={{ position: 'absolute', ...d, width: 18, height: 18, borderRadius: 9, background: p.accent, boxShadow: '0 0 0 6px rgba(227,66,52,0.18)', marginTop: -9 }} />
      ))}

      {/* Phone */}
      <div style={{ position: 'absolute', left: 1460, top: 170, ...enter(f, 4, undefined, 30) }}>
        <div style={{ zoom: 0.9 }}>
          <Phone>
            <div style={{ padding: '10px 16px 0' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 12, background: p.panel, borderRadius: 24, padding: '11px 16px', fontSize: 14, color: p.muted }}>
                <Menu size={18} color={p.text} /> Search notes
              </div>
              <div style={{ display: 'flex', gap: 8, margin: '14px 0 10px', fontSize: 13 }}>
                {['All', 'Inbox', 'Swipe file'].map((c, i) => (
                  <span key={c} style={{ padding: '5px 12px', borderRadius: 16, background: i ? p.panel : p.text, color: i ? p.text : '#fff', fontWeight: 500 }}>{c}</span>
                ))}
              </div>
              <div style={{ fontSize: 11, letterSpacing: '0.08em', color: p.muted, margin: '6px 0 4px' }}>TODAY</div>
            </div>
            <div style={{ height: onPhone * 76, opacity: onPhone, overflow: 'hidden' }}>
              <PhoneRow t={NEW} s="Open with the regret, not the price." tag="Inbox" time="Just now" fresh />
            </div>
            {NOTES.map((n) => {
              const isOld = n.t === OLD;
              return (
                <div key={n.t} style={{ position: 'relative', height: isOld ? 76 * (1 - goneP) : 76, overflow: 'hidden', opacity: isOld ? 1 - goneP : 1 }}>
                  {isOld ? (
                    <div style={{ position: 'absolute', inset: 0, background: p.accent, display: 'flex', alignItems: 'center', paddingLeft: 22, gap: 8, color: '#fff', fontWeight: 600, fontSize: 14 }}>
                      <Trash2 size={18} color="#fff" /> Delete
                    </div>
                  ) : null}
                  <div style={{ position: 'relative', background: '#fff', transform: isOld ? `translateX(${swipe * 360}px)` : 'none' }}>
                    <PhoneRow {...n} />
                  </div>
                </div>
              );
            })}
            <div style={{ position: 'absolute', right: 20, bottom: 36, background: p.accent, color: '#fff', borderRadius: 16, padding: '12px 18px', display: 'flex', alignItems: 'center', gap: 6, fontWeight: 600, fontSize: 14, boxShadow: '0 8px 20px rgba(227,66,52,0.35)' }}>
              <Plus size={16} color="#fff" /> Note
            </div>
            {/* finger */}
            <div style={{ position: 'absolute', left: interpolate(swipe, [0, 1], [60, 330]), top: 34 + 110 + 76 * (onPhone > 0 ? 2 : 1) - 38, width: 40, height: 40, borderRadius: 20, background: 'rgba(28,28,28,0.18)', border: '2px solid rgba(255,255,255,0.8)', opacity: f > 58 && f < 78 ? 1 : 0 }} />
          </Phone>
        </div>
      </div>
    </AbsoluteFill>
  );
};

const PhoneRow: React.FC<{ t: string; s: string; tag: string; time: string; fresh?: boolean }> = ({ t, s, tag, time, fresh }) => (
  <div style={{ padding: '10px 16px', height: 76, borderBottom: `1px solid ${p.line}`, background: fresh ? p.accentSoft : '#fff' }}>
    <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 15, fontWeight: 600 }}>
      <span>{t}</span><span style={{ fontSize: 11.5, color: p.muted, fontWeight: 400 }}>{time}</span>
    </div>
    <div style={{ fontSize: 13, color: p.muted, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{s}</div>
    <span style={{ fontSize: 10.5, background: p.panel, borderRadius: 4, padding: '1px 6px', color: p.muted }}>{tag}</span>
  </div>
);
