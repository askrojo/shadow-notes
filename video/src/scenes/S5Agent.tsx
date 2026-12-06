import React from 'react';
import { AbsoluteFill, useCurrentFrame } from 'remotion';
import { Check } from 'lucide-react';
import { light as p, fontFamily } from '../theme';
import { prog, enter, typed, useT } from '../motion';
import { Headline } from '../ui/Headline';
import { AppWindow, Row } from '../ui/AppWindow';
import { H1, Para, Highlight } from '../ui/Blocks';
import { AGENT_PROMPT, DRAFT_BODY, DRAFT_TITLE, ROWS_BASE, QUOTE_PRICING, QUOTE_SOURCE } from '../content';

const READS = [
  { at: 62, row: 'Pricing psychology quotes', path: 'Inbox/Pricing psychology quotes.md' },
  { at: 74, row: 'Landing page I loved', path: 'Swipe file/Landing page I loved.md' },
  { at: 86, row: 'Hooks that stop the scroll', path: 'Inbox/Hooks that stop the scroll.md' },
];
const WROTE = 104;

// Scene 5: the agent reads saved notes and writes a LinkedIn post draft into the folder.
export const S5Agent: React.FC = () => {
  const f = useT();
  const glowOf = (name: string) => {
    const r = READS.find((x) => x.row === name);
    if (!r) return 0;
    return prog(f, r.at, 6) * (1 - prog(f, WROTE + 30, 20) * 0.6);
  };
  const wrote = f >= WROTE;
  const rows: Row[] = [];
  for (const r of ROWS_BASE) {
    if (r.name === 'Pricing') {
      rows.push({ ...r, open: wrote });
      if (wrote) rows.push({ name: DRAFT_TITLE, kind: 'note', depth: 2, active: true, changed: true, style: { height: 32 * prog(f, WROTE, 10), opacity: prog(f, WROTE + 2, 8), overflow: 'hidden' } });
    } else rows.push({ ...r, glow: glowOf(r.name), active: !wrote && r.name === 'Pricing psychology quotes' });
  }
  const term = enter(f, 8, undefined, 30);
  const promptText = typed(AGENT_PROMPT, f, 20, 48);
  const caret = Math.floor(f / 8) % 2 === 0 && f < 60;

  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <Headline p={p} title="Your agent turns saves into posts." sub="Codex · Claude Code · Antigravity · Set up once" end={170} />
      <div style={{ position: 'absolute', left: 700, top: 120, ...enter(f, 0, undefined, 30) }}>
        <AppWindow p={p} rows={rows} tab={wrote ? DRAFT_TITLE : 'Pricing psychology quotes'} width={1000} height={760} status={wrote ? 'Changed by your agent · just now' : 'Saved'}>
          <div style={{ position: 'absolute', inset: '26px 48px 0', opacity: 1 - prog(f, WROTE - 2, 6) }}>
            <H1 p={p}>Pricing psychology quotes</H1>
            <Highlight p={p} quote={QUOTE_PRICING} source={QUOTE_SOURCE} />
          </div>
          {wrote ? (
            <div>
              <H1 p={p} style={enter(f, WROTE + 4)}>{DRAFT_TITLE}</H1>
              {DRAFT_BODY.map((l, i) => (
                <Para key={i} p={p} style={{ ...enter(f, WROTE + 10 + i * 6, undefined, 10), maxWidth: 560, fontWeight: i === 0 ? 600 : 400 }}>{l}</Para>
              ))}
            </div>
          ) : null}
        </AppWindow>
      </div>

      {/* Agent terminal */}
      <div style={{ position: 'absolute', left: 1330, top: 610, width: 520, ...term }}>
        <div style={{ background: '#161616', color: '#e8e8e4', borderRadius: 12, overflow: 'hidden', boxShadow: '0 30px 80px rgba(0,0,0,0.30)', fontSize: 15 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, padding: '12px 16px', borderBottom: '1px solid #2c2c2b', fontSize: 13, color: '#9a9a95' }}>
            <span style={{ width: 9, height: 9, borderRadius: 5, background: '#e34234' }} />
            Your agent, in your Shadow folder
          </div>
          <div style={{ padding: '16px 18px 18px', fontFamily: "'JetBrains Mono', ui-monospace, Menlo, Consolas, monospace", fontSize: 14.5, lineHeight: 1.7, minHeight: 210 }}>
            <div><span style={{ color: '#f0796d' }}>&gt;</span> {promptText}{caret ? <span style={{ background: '#e8e8e4', marginLeft: 1 }}>&nbsp;</span> : null}</div>
            {READS.map((r) => (
              <div key={r.path} style={{ ...enter(f, r.at - 2, undefined, 6), color: '#9a9a95' }}>Reading <span style={{ color: '#e8e8e4' }}>{r.path}</span></div>
            ))}
            <div style={{ ...enter(f, WROTE - 2, undefined, 6), display: 'flex', gap: 8, alignItems: 'center', marginTop: 4 }}>
              <Check size={15} color="#7fd18b" strokeWidth={3} /> Wrote <span style={{ color: '#fff', fontWeight: 600 }}>LinkedIn ideas/Pricing/Post draft.md</span>
            </div>
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
