import React from 'react';
import { AbsoluteFill, interpolate, Easing } from 'remotion';
import { Bookmark, Check, Cloud, FileText, Image as ImageIcon, MessageCircle, Search, StickyNote, Wifi, ArrowDown } from 'lucide-react';
import { light as p, fontFamily } from '../theme';
import { Phone } from '../ui/Phone';
import { Logo } from '../ui/Logo';
import { Highlight, Picture, PdfCard, VideoCard } from '../ui/Blocks';
import { QUOTE_PRICING, QUOTE_SOURCE, DRAFT_BODY } from '../content';
import { BEATS, CAPTIONS, END, ramp, rise, useS } from './timing';

// Layout: Instagram covers about the top 220 px and bottom 380 px, and the right 120 px near the bottom.
// Pictures live in y 240-1230, captions in y 1290-1500.
const CAP_TOP = 1290;

// A beat is on screen from its start to the next beat's start, with a short cross-fade.
const Beat: React.FC<{ from: number; to: number; children: React.ReactNode }> = ({ from, to, children }) => {
  const s = useS();
  if (s < from - 0.01 || s > to + 0.3) return null;
  const o = Math.min(from === 0 ? 1 : ramp(s, from, 0.25), 1 - ramp(s, to, 0.25));
  return <AbsoluteFill style={{ opacity: o }}>{children}</AbsoluteFill>;
};

const Captions: React.FC = () => {
  const s = useS();
  const c = CAPTIONS.find((x) => s >= x.start && s < x.end);
  if (!c) return null;
  const out = 1 - ramp(s, c.end - 0.12, 0.12);
  return (
    <div style={{ position: 'absolute', left: 80, right: 80, top: CAP_TOP, textAlign: 'center', fontFamily, fontSize: 66, fontWeight: 700, lineHeight: 1.16, letterSpacing: '-0.02em', color: p.text, opacity: out }}>
      {c.parts.filter((pt) => s >= pt.at).map((pt, i) => {
        const r = ramp(s, pt.at, 0.18);
        return (
          <span key={i} style={{ opacity: r, color: pt.hl ? p.accent : p.text, display: 'inline', position: 'relative', top: (1 - r) * 14 }}>{pt.text}</span>
        );
      })}
    </div>
  );
};

// ---------- Beat 1: a camera roll scrolls faster and faster, then a search finds nothing ----------
const TILE = ['#f0b29a', '#c9d6e8', '#e8e0c9', '#d9c9e8', '#c9e8d4', '#e8c9c9', '#cfe3e8', '#f2d9a6', '#d4d4f0'];
const Hook: React.FC = () => {
  const s = useS();
  const scroll = interpolate(s, [0, 1.9], [0, 3400], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: Easing.in(Easing.cubic) });
  const search = rise(s, 1.95, 40, 0.3);
  const none = ramp(s, 2.45, 0.25);
  const typedN = Math.max(0, Math.min(4, Math.floor((s - 2.05) * 14)));
  return (
    <AbsoluteFill style={{ background: p.stage }}>
      <div style={{ position: 'absolute', left: 540 - 218, top: 250 }}>
        <div style={{ zoom: 1.15 }}>
          <Phone>
            <div style={{ padding: '6px 16px 10px', fontFamily }}>
              <div style={{ fontSize: 22, fontWeight: 700 }}>Recents</div>
              <div style={{ fontSize: 12.5, color: p.muted }}>2,184 screenshots</div>
            </div>
            <div style={{ position: 'absolute', top: 92, left: 0, right: 0, bottom: 0, overflow: 'hidden' }}>
              <div style={{ transform: `translateY(${-scroll}px)`, display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 3 }}>
                {Array.from({ length: 108 }).map((_, i) => (
                  <div key={i} style={{ height: 118, background: TILE[(i * 7) % TILE.length], position: 'relative' }}>
                    <div style={{ position: 'absolute', left: 10, right: 18, top: 14, height: 7, borderRadius: 3, background: 'rgba(0,0,0,0.22)' }} />
                    <div style={{ position: 'absolute', left: 10, right: 34, top: 28, height: 6, borderRadius: 3, background: 'rgba(0,0,0,0.12)' }} />
                    <div style={{ position: 'absolute', left: 10, right: 46, top: 40, height: 6, borderRadius: 3, background: 'rgba(0,0,0,0.12)' }} />
                  </div>
                ))}
              </div>
            </div>
          </Phone>
        </div>
      </div>
      {/* Search that finds nothing */}
      <div style={{ position: 'absolute', left: 150, right: 150, top: 560, ...search }}>
        <div style={{ background: '#fff', borderRadius: 20, boxShadow: '0 30px 80px rgba(0,0,0,0.25), 0 0 0 1px #e4e4e0', overflow: 'hidden', fontFamily }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 16, padding: '24px 28px', fontSize: 34 }}>
            <Search size={34} color={p.muted} />
            <span>{'hook'.slice(0, typedN)}<span style={{ color: p.accent }}>|</span></span>
          </div>
          <div style={{ height: none * 84, overflow: 'hidden', borderTop: `1px solid ${p.line}`, padding: '0 28px', display: 'flex', alignItems: 'center', fontSize: 28, color: p.muted, opacity: none }}>
            No results
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};

// ---------- Beat 2: four places your ideas end up ----------
const Place: React.FC<{ x: number; y: number; r: number; at: number; icon: React.ReactNode; title: string; children: React.ReactNode }> = ({ x, y, r, at, icon, title, children }) => {
  const s = useS();
  const e = ramp(s, at, 0.3);
  const scatter = ramp(s, 7.85, 1.6);
  const dx = (x + 210 - 540) * 0.22 * scatter;
  const dy = (y + 190 - 700) * 0.18 * scatter;
  return (
    <div style={{ position: 'absolute', left: x + dx, top: y + dy - (1 - e) * 60, width: 420, opacity: e, transform: `rotate(${r + r * 1.6 * scatter}deg)` }}>
      <div style={{ background: '#fff', borderRadius: 26, boxShadow: '0 24px 60px rgba(0,0,0,0.13), 0 0 0 1px #e4e4e0', padding: 28, fontFamily, height: 340 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 14, fontSize: 28, fontWeight: 700, marginBottom: 20 }}>{icon}{title}</div>
        {children}
      </div>
    </div>
  );
};
const Line: React.FC<{ w: string; c?: string }> = ({ w, c = '#dcdcd8' }) => <div style={{ height: 14, width: w, background: c, borderRadius: 7, marginBottom: 14 }} />;
const Scattered: React.FC = () => (
  <AbsoluteFill style={{ background: p.stage }}>
    <Place x={80} y={290} r={-4} at={3.3} icon={<ImageIcon size={32} color={p.accent} />} title="Screenshots">
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 8 }}>
        {TILE.slice(0, 6).map((c, i) => <div key={i} style={{ height: 96, borderRadius: 10, background: c }} />)}
      </div>
    </Place>
    <Place x={580} y={330} r={3} at={4.18} icon={<Bookmark size={32} color={p.accent} />} title="Bookmarks">
      {['Why the safe plan wins', 'Landing pages to steal', 'Untitled', 'Untitled (2)'].map((t, i) => (
        <div key={t} style={{ fontSize: 23, padding: '9px 0', borderTop: i ? `1px solid ${p.line}` : 'none', color: i > 1 ? p.muted : p.text }}>{t}</div>
      ))}
    </Place>
    <Place x={90} y={760} r={3} at={5.33} icon={<StickyNote size={32} color={p.accent} />} title="Notes">
      <div style={{ fontSize: 26, lineHeight: 1.55 }}>that hook about pricing??<br /><span style={{ color: p.muted }}>find the link later</span></div>
    </Place>
    <Place x={570} y={800} r={-3} at={6.0} icon={<MessageCircle size={32} color={p.accent} />} title="Messages to me">
      {[0.82, 0.6, 0.72].map((w, i) => (
        <div key={i} style={{ display: 'flex', justifyContent: 'flex-end', marginBottom: 12 }}>
          <div style={{ width: `${w * 100}%`, height: 50, borderRadius: 18, background: i === 1 ? '#dcf2d4' : '#e8f0fb' }} />
        </div>
      ))}
    </Place>
  </AbsoluteFill>
);

// ---------- Beat 3: share to shadow notes, then the note holds everything ----------
const Save: React.FC = () => {
  const s = useS();
  const sheet = ramp(s, 11.0, 0.4);
  const tap = s >= 11.85;
  const saved = ramp(s, 12.25, 0.3);
  const note = ramp(s, 13.25, 0.3);
  const block = (a: number) => rise(s, a, 24, 0.3);
  const all = ramp(s, 16.95, 0.35);
  return (
    <AbsoluteFill style={{ background: p.stage }}>
      <div style={{ position: 'absolute', left: 540 - 218, top: 250 }}>
        <div style={{ zoom: 1.15 }}>
          <Phone bg="#0f0f10" dark>
            {/* The video someone wants to keep */}
            <div style={{ position: 'absolute', top: 34, left: 0, right: 0, height: 210, background: 'linear-gradient(120deg,#2b2d42 0%,#3d405b 50%,#81667a 100%)' }}>
              <div style={{ position: 'absolute', left: 16, top: 18, color: '#fff', fontSize: 17, fontWeight: 700, width: 200, lineHeight: 1.2, fontFamily }}>Hooks that stop the scroll</div>
              <div style={{ position: 'absolute', left: 140, bottom: 0, width: 80, height: 110, borderRadius: '40px 40px 0 0', background: '#f2cc8f', opacity: 0.85 }} />
              <div style={{ position: 'absolute', left: 156, bottom: 96, width: 48, height: 48, borderRadius: 24, background: '#f4d9b4' }} />
            </div>
            <div style={{ position: 'absolute', top: 260, left: 16, right: 16 }}>
              {[80, 60, 70].map((w, i) => <div key={i} style={{ height: 9, width: `${w}%`, borderRadius: 5, background: '#2a2a2a', marginBottom: 12 }} />)}
            </div>
            {/* Share sheet, then the saved sheet */}
            <div style={{ position: 'absolute', left: 0, right: 0, bottom: 0, height: 330, background: '#fff', color: '#1c1c1c', borderRadius: '26px 26px 0 0', padding: '14px 20px', transform: `translateY(${(1 - sheet) * 340}px)`, fontFamily }}>
              <div style={{ width: 36, height: 4, borderRadius: 2, background: '#d6d6d2', margin: '0 auto 18px' }} />
              <div style={{ fontSize: 15, fontWeight: 600, marginBottom: 20 }}>Share</div>
              <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                {['Messages', 'shadow', 'Mail', 'Copy'].map((n) => (
                  <div key={n} style={{ width: 70, display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 8, fontSize: 12 }}>
                    <div style={{ width: 54, height: 54, borderRadius: 16, background: n === 'shadow' ? '#1c1c1c' : '#ececea', display: 'flex', alignItems: 'center', justifyContent: 'center', boxShadow: n === 'shadow' && tap ? '0 0 0 5px rgba(227,66,52,0.4)' : 'none' }}>
                      {n === 'shadow' ? <Logo size={40} tile={false} /> : null}
                    </div>
                    <span style={{ fontWeight: n === 'shadow' ? 600 : 400 }}>{n}</span>
                  </div>
                ))}
              </div>
              <div style={{ position: 'absolute', inset: 0, background: '#fff', borderRadius: '26px 26px 0 0', padding: '18px 22px', opacity: saved }}>
                <div style={{ width: 36, height: 4, borderRadius: 2, background: '#d6d6d2', margin: '0 auto 22px' }} />
                <div style={{ display: 'flex', gap: 12, alignItems: 'center', fontSize: 18, fontWeight: 700, marginBottom: 18 }}>
                  <span style={{ width: 30, height: 30, borderRadius: 15, background: '#e34234', display: 'flex', alignItems: 'center', justifyContent: 'center' }}><Check size={18} color="#fff" strokeWidth={3} /></span>
                  Saved to Inbox
                </div>
                <div style={{ background: '#f6f6f4', borderRadius: 14, padding: '12px 14px', marginBottom: 18 }}>
                  <div style={{ fontWeight: 600, fontSize: 15 }}>Hooks that stop the scroll</div>
                  <div style={{ color: '#6b6b68', fontSize: 13 }}>youtube.com · video and link</div>
                </div>
              </div>
            </div>
            {/* The note: text, image, video, PDF */}
            <div style={{ position: 'absolute', top: 34, left: 0, right: 0, bottom: 0, background: '#fff', color: p.text, opacity: note, padding: '14px 16px', fontFamily, overflow: 'hidden' }}>
              <div style={{ fontSize: 12, color: p.muted, marginBottom: 4 }}>Inbox</div>
              <div style={{ fontSize: 22, fontWeight: 700, letterSpacing: '-0.01em', marginBottom: 12 }}>Pricing psychology quotes</div>
              <div style={block(13.5)}><Highlight p={p} quote={QUOTE_PRICING} source={QUOTE_SOURCE} /></div>
              <div style={block(14.13)}><Picture w={328} h={104} /></div>
              <div style={block(15.0)}><VideoCard p={p} title="Hooks that stop the scroll" playing={0} h={112} /></div>
              <div style={block(15.82)}><PdfCard p={p} name="Pricing that converts.pdf" open={0} /></div>
            </div>
          </Phone>
        </div>
      </div>
      {/* "All in one note" */}
      <div style={{ position: 'absolute', left: 540 - 218 - 14, top: 250 - 14, width: 437 + 28, height: 920 + 28, borderRadius: 72, border: `6px solid ${p.accent}`, opacity: all }} />
    </AbsoluteFill>
  );
};

// ---------- Beat 4: the note becomes a file on your phone and laptop. No cloud, no account ----------
const FileChip: React.FC<{ size?: number }> = ({ size = 26 }) => (
  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 12, background: '#fff', borderRadius: 16, padding: '16px 22px', boxShadow: '0 18px 44px rgba(0,0,0,0.18), 0 0 0 1px #e4e4e0', fontSize: size, fontWeight: 600, fontFamily, whiteSpace: 'nowrap' }}>
    <FileText size={size + 4} color={p.accent} /> Pricing psychology quotes.md
  </div>
);
const MiniList: React.FC<{ arrive: number; size: number }> = ({ arrive, size }) => (
  <div style={{ fontFamily, fontSize: size }}>
    <div style={{ fontWeight: 700, marginBottom: size * 0.7 }}>Inbox</div>
    <div style={{ height: arrive * size * 2.2, opacity: arrive, overflow: 'hidden' }}>
      <div style={{ height: size * 2.2, display: 'flex', alignItems: 'center', gap: 8, background: p.accentSoft, color: '#c4352a', fontWeight: 600, borderRadius: 8, padding: '0 10px', whiteSpace: 'nowrap' }}>
        <FileText size={size} color="#c4352a" /> Pricing psychology quotes.md
      </div>
    </div>
    {['Hooks that stop the scroll.md', 'Landing page I loved.md'].map((n) => (
      <div key={n} style={{ height: size * 2.2, display: 'flex', alignItems: 'center', gap: 8, padding: '0 10px', whiteSpace: 'nowrap', color: p.text }}>
        <FileText size={size} color={p.muted} /> {n}
      </div>
    ))}
  </div>
);
const Laptop: React.FC<{ w: number; children: React.ReactNode }> = ({ w, children }) => (
  <div>
    <div style={{ width: w, height: w * 0.62, background: '#1c1c1c', borderRadius: '22px 22px 0 0', padding: 16 }}>
      <div style={{ width: '100%', height: '100%', background: '#fff', borderRadius: 8, padding: '26px 26px', overflow: 'hidden' }}>{children}</div>
    </div>
    <div style={{ width: w + 70, height: 26, marginLeft: -35, background: '#d6d6d2', borderRadius: '0 0 18px 18px' }} />
  </div>
);
const Local: React.FC = () => {
  const s = useS();
  const fly = ramp(s, 19.9, 0.6); // to the laptop, as the voice says "laptop"
  const toPhone = ramp(s, 19.35, 0.6); // to the phone first
  const atPhone = ramp(s, 20.0, 0.3);
  const atLaptop = ramp(s, 20.6, 0.3);
  const cloud = ramp(s, 21.6, 0.3);
  const slash = ramp(s, 21.85, 0.25);
  const acct = ramp(s, 22.56, 0.3);
  const acctSlash = ramp(s, 22.8, 0.25);
  // Chip starts big at the top, then two copies fly into the laptop (left) and the phone (right).
  const chip = (tx: number, ty: number, t: number) => ({
    left: interpolate(t, [0, 1], [540, tx]), top: interpolate(t, [0, 1], [430, ty]), opacity: (1 - (tx > 600 ? atPhone : atLaptop)) * ramp(s, 18.7, 0.3),
  });
  return (
    <AbsoluteFill style={{ background: p.stage }}>
      {[chip(345, 900, fly), chip(865, 690, toPhone)].map((c, i) => (
        <div key={i} style={{ position: 'absolute', ...c, transform: 'translate(-50%,-50%)', zIndex: 3 }}><FileChip size={interpolate(i ? toPhone : fly, [0, 1], [28, 18])} /></div>
      ))}
      <div style={{ position: 'absolute', left: 50, top: 760, ...rise(s, 18.8, 30) }}>
        <Laptop w={590}><MiniList arrive={atLaptop} size={23} /></Laptop>
      </div>
      <div style={{ position: 'absolute', left: 690, top: 520, ...rise(s, 18.9, 30) }}>
        <div style={{ zoom: 0.92 }}>
          <Phone><div style={{ padding: '18px 12px' }}><MiniList arrive={atPhone} size={19} /></div></Phone>
        </div>
      </div>
      {/* No cloud. No account. */}
      <div style={{ position: 'absolute', left: 90, top: 270, width: 400, height: 260, display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', opacity: cloud, fontFamily }}>
        <Cloud size={190} color="#a9a9a4" strokeWidth={1.4} />
        <div style={{ position: 'absolute', width: 290 * slash, height: 12, borderRadius: 5, background: p.accent, transform: 'rotate(-28deg)' }} />
      </div>
      <div style={{ position: 'absolute', left: 560, top: 335, opacity: acct, fontFamily }}>
        <div style={{ position: 'relative', background: '#fff', border: `2px solid ${p.line}`, borderRadius: 50, padding: '30px 60px', fontSize: 50, fontWeight: 600, color: '#8a8a86' }}>
          Sign up
          <div style={{ position: 'absolute', left: -10, right: -10, top: '50%', marginTop: -5, height: 10, borderRadius: 5, background: p.accent, transform: `scaleX(${acctSlash})`, transformOrigin: 'left center' }} />
        </div>
      </div>
    </AbsoluteFill>
  );
};

// ---------- Beat 5: your AI reads the folder and writes your next post ----------
const AGENT_PROMPT = 'Draft my next post from my pricing saves';
const Agent: React.FC = () => {
  const s = useS();
  const n = Math.max(0, Math.floor((s - 24.1) * 34));
  const reads = ['Inbox/Pricing psychology quotes.md', 'Swipe file/Landing page I loved.md', 'Inbox/Hooks that stop the scroll.md'];
  const wrote = 27.6;
  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <div style={{ position: 'absolute', left: 70, right: 70, top: 260, ...rise(s, 23.9, 30) }}>
        <div style={{ background: '#161616', color: '#e8e8e4', borderRadius: 24, overflow: 'hidden', boxShadow: '0 30px 80px rgba(0,0,0,0.3)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 12, padding: '18px 26px', borderBottom: '1px solid #2c2c2b', fontSize: 22, color: '#9a9a95' }}>
            <span style={{ width: 14, height: 14, borderRadius: 7, background: '#e34234' }} /> Claude Code · in your Shadow folder
          </div>
          <div style={{ padding: '22px 28px 26px', fontFamily: "ui-monospace, Menlo, Consolas, monospace", fontSize: 25, lineHeight: 1.6, minHeight: 250 }}>
            <div><span style={{ color: '#f0796d' }}>&gt;</span> {AGENT_PROMPT.slice(0, n)}{s < 25.5 && Math.floor(s * 3) % 2 === 0 ? <span style={{ background: '#e8e8e4' }}>&nbsp;</span> : null}</div>
            {reads.map((r, i) => (
              <div key={r} style={{ ...rise(s, 25.55 + i * 0.4, 8, 0.2), color: '#9a9a95', whiteSpace: 'nowrap' }}>Reading <span style={{ color: '#e8e8e4' }}>{r}</span></div>
            ))}
            <div style={{ ...rise(s, wrote - 0.1, 8, 0.2), display: 'flex', gap: 10, alignItems: 'center' }}>
              <Check size={24} color="#7fd18b" strokeWidth={3} /> Wrote <span style={{ color: '#fff', fontWeight: 600 }}>Post draft.md</span>
            </div>
          </div>
        </div>
      </div>
      <div style={{ position: 'absolute', left: 110, right: 110, top: 730, ...rise(s, wrote, 40, 0.4) }}>
        <div style={{ background: '#fff', borderRadius: 24, padding: '30px 34px', boxShadow: '0 24px 60px rgba(0,0,0,0.13), 0 0 0 1px #e4e4e0', minHeight: 440 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, fontSize: 18, color: p.changed, marginBottom: 10 }}>
            <span style={{ width: 10, height: 10, borderRadius: 5, background: p.changed }} /> Written by your AI · just now
          </div>
          <div style={{ fontSize: 34, fontWeight: 700, letterSpacing: '-0.01em', marginBottom: 16 }}>Post draft</div>
          {DRAFT_BODY.slice(0, 5).map((l, i) => (
            <div key={i} style={{ ...rise(s, wrote + 0.25 + i * 0.28, 10, 0.25), fontSize: 23, lineHeight: 1.5, marginBottom: 10, fontWeight: i === 0 ? 600 : 400 }}>{l}</div>
          ))}
        </div>
      </div>
    </AbsoluteFill>
  );
};

// ---------- Beat 6: a note made on the PC shows up on the phone over your own Wi-Fi ----------
const NEW = 'Hook idea: safe choices';
const SyncRow: React.FC<{ t: string; fresh?: boolean; size: number; style?: React.CSSProperties }> = ({ t, fresh, size, style }) => (
  <div style={{ height: size * 2.3, display: 'flex', alignItems: 'center', gap: 8, padding: '0 10px', borderRadius: 8, whiteSpace: 'nowrap', overflow: 'hidden', background: fresh ? p.accentSoft : 'transparent', color: fresh ? '#c4352a' : p.text, fontWeight: fresh ? 600 : 400, fontSize: size, ...style }}>
    <FileText size={size} color={fresh ? '#c4352a' : p.muted} /> {t}
  </div>
);
const SYNC_ROWS = ['Pricing psychology quotes', 'Hooks that stop the scroll', 'Landing page I loved'];
const Sync: React.FC = () => {
  const s = useS();
  const madePc = ramp(s, 29.6, 0.35);
  const dot = ramp(s, 31.1, 0.8);
  const onPhone = ramp(s, 31.85, 0.35);
  const synced = ramp(s, 32.6, 0.3);
  const list = (made: number, size: number) => (
    <div style={{ fontFamily }}>
      <div style={{ fontWeight: 700, fontSize: size, marginBottom: size * 0.6 }}>Inbox</div>
      <div style={{ height: made * size * 2.3, opacity: made, overflow: 'hidden' }}><SyncRow t={NEW} fresh size={size} /></div>
      {SYNC_ROWS.map((r) => <SyncRow key={r} t={r} size={size} />)}
    </div>
  );
  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <div style={{ position: 'absolute', left: 50, top: 680, ...rise(s, 29.35, 30) }}>
        <Laptop w={590}>{list(madePc, 23)}</Laptop>
      </div>
      <div style={{ position: 'absolute', left: 690, top: 500, ...rise(s, 29.45, 30) }}>
        <div style={{ zoom: 0.92 }}>
          <Phone><div style={{ padding: '18px 12px' }}>{list(onPhone, 21)}</div></Phone>
        </div>
      </div>
      {/* Wi-Fi badge and the path the note travels */}
      <svg width="1080" height="1920" style={{ position: 'absolute', left: 0, top: 0, opacity: ramp(s, 29.5, 0.35) }}><path d="M345 665 Q 600 380 860 485" fill="none" stroke="#d6d6d2" strokeWidth="5" strokeDasharray="12 12" /></svg>
      <div style={{ position: 'absolute', left: 540 - 62, top: 290, ...rise(s, 29.5, 20) }}>
        <div style={{ width: 124, height: 124, borderRadius: 62, background: '#fff', boxShadow: '0 14px 40px rgba(0,0,0,0.12), 0 0 0 1px #e4e4e0', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
          <Wifi size={62} color={p.accent} strokeWidth={2.2} />
        </div>
      </div>
      {(() => {
        // along the dashed path: (345,665) via (600,380) to (860,485)
        const t = dot;
        const x = (1 - t) * (1 - t) * 345 + 2 * (1 - t) * t * 600 + t * t * 860;
        const y = (1 - t) * (1 - t) * 665 + 2 * (1 - t) * t * 380 + t * t * 485;
        return <div style={{ position: 'absolute', left: x - 14, top: y - 14, width: 28, height: 28, borderRadius: 14, background: p.accent, boxShadow: '0 0 0 9px rgba(227,66,52,0.18)', opacity: Math.sin(Math.min(1, t) * Math.PI) }} />;
      })()}
      <div style={{ position: 'absolute', left: 15, width: 660, top: 1110, display: 'flex', justifyContent: 'center', opacity: synced }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 12, background: '#fff', borderRadius: 30, padding: '12px 26px', fontSize: 26, color: p.text, boxShadow: '0 0 0 1px #e4e4e0' }}>
          <Check size={26} color="#3c9a4b" strokeWidth={3} /> Synced just now · no cloud
        </div>
      </div>
    </AbsoluteFill>
  );
};

// ---------- Beat 7: end card ----------
const End: React.FC = () => {
  const s = useS();
  const mark = ramp(s, END.name, 0.4);
  const free = rise(s, END.free, 24);
  const bio = rise(s, END.bio, 24);
  return (
    <AbsoluteFill style={{ background: p.bg, fontFamily, alignItems: 'center' }}>
      <div style={{ position: 'absolute', top: 560, display: 'flex', flexDirection: 'column', alignItems: 'center', opacity: mark }}>
        <Logo size={190} />
        <div style={{ marginTop: 40, fontSize: 112, fontWeight: 700, letterSpacing: '-0.035em', color: p.text }}>shadow notes</div>
      </div>
      <div style={{ position: 'absolute', top: 990, display: 'flex', flexDirection: 'column', alignItems: 'center', ...free }}>
        <div style={{ fontSize: 48, fontWeight: 600, color: p.text }}>Free and open source</div>
        <div style={{ display: 'flex', gap: 20, alignItems: 'center', marginTop: 16, fontSize: 36, color: p.muted }}>
          Windows <span style={{ width: 9, height: 9, borderRadius: 5, background: p.accent }} /> Android
        </div>
      </div>
      <div style={{ position: 'absolute', top: 1260, display: 'flex', flexDirection: 'column', alignItems: 'center', ...bio }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 14, background: p.accent, color: '#fff', borderRadius: 48, padding: '24px 48px', fontSize: 46, fontWeight: 700 }}>
          Link in bio <ArrowDown size={44} color="#fff" strokeWidth={3} />
        </div>
        <div style={{ marginTop: 22, fontSize: 30, color: p.muted }}>shadownotes.co</div>
      </div>
    </AbsoluteFill>
  );
};

export const Reel: React.FC = () => (
  <AbsoluteFill style={{ background: p.stage }}>
    <Beat from={BEATS.hook} to={BEATS.scattered}><Hook /></Beat>
    <Beat from={BEATS.scattered} to={BEATS.save}><Scattered /></Beat>
    <Beat from={BEATS.save} to={BEATS.local}><Save /></Beat>
    <Beat from={BEATS.local} to={BEATS.agent}><Local /></Beat>
    <Beat from={BEATS.agent} to={BEATS.sync}><Agent /></Beat>
    <Beat from={BEATS.sync} to={BEATS.end}><Sync /></Beat>
    <Beat from={BEATS.end} to={99}><End /></Beat>
    <Captions />
  </AbsoluteFill>
);
