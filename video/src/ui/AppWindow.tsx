import React from 'react';
import {
  Bold, ChevronDown, ChevronRight, Code, FilePlus, FileText, Folder, FolderOpen, FolderPlus, Highlighter,
  Italic, Link, List, ListChecks, ListOrdered, Minus, Paperclip, Plus, Quote, Redo2, Search, Settings,
  Square, Strikethrough, Trash2, Undo2, X, Bot, SquareTerminal,
} from 'lucide-react';
import { fontFamily, Palette } from '../theme';
import { Logo } from './Logo';

export type Row = {
  name: string;
  kind: 'folder' | 'note';
  depth?: number;
  open?: boolean;
  active?: boolean;
  changed?: boolean; // blue dot: an agent changed it
  glow?: number; // 0..1 accent highlight (used as "reference" light-up)
  style?: React.CSSProperties;
};

export const AppWindow: React.FC<{
  p: Palette;
  rows: Row[];
  tab: string;
  width?: number;
  height?: number;
  children?: React.ReactNode;
  overlay?: React.ReactNode;
  status?: string;
}> = ({ p, rows, tab, width = 1000, height = 720, children, overlay, status = 'Saved' }) => {
  const icon = { size: 16, strokeWidth: 1.75, color: p.muted } as const;
  return (
    <div
      style={{
        width, height, background: p.bg, color: p.text, fontFamily, fontSize: 14, lineHeight: 1.5,
        borderRadius: 12, overflow: 'hidden', display: 'flex', flexDirection: 'column', position: 'relative',
        boxShadow: `0 30px 80px ${p.shadow}, 0 0 0 1px ${p.line}`,
      }}
    >
      {/* Title bar */}
      <div style={{ height: 42, display: 'flex', background: p.panel, borderBottom: `1px solid ${p.line}`, flex: 'none' }}>
        <div style={{ width: 260, display: 'flex', alignItems: 'center', gap: 10, padding: '0 14px', borderRight: `1px solid ${p.line}`, fontWeight: 600, fontSize: 13.5 }}>
          <Logo size={18} /> shadow notes
        </div>
        <div style={{ flex: 1, display: 'flex', alignItems: 'flex-end', padding: '0 10px', gap: 6 }}>
          <div style={{ background: p.bg, border: `1px solid ${p.line}`, borderBottom: 'none', borderRadius: '8px 8px 0 0', padding: '6px 12px', display: 'flex', alignItems: 'center', gap: 10, fontSize: 13 }}>
            {tab} <X size={12} color={p.muted} />
          </div>
          <div style={{ padding: '0 0 8px 6px' }}><Plus {...icon} size={14} /></div>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 26, padding: '0 20px' }}>
          <Minus {...icon} size={14} /><Square {...icon} size={12} /><X {...icon} size={14} />
        </div>
      </div>
      <div style={{ flex: 1, display: 'flex', minHeight: 0 }}>
        {/* Sidebar */}
        <div style={{ width: 260, background: p.panel, borderRight: `1px solid ${p.line}`, display: 'flex', flexDirection: 'column', flex: 'none' }}>
          <div style={{ padding: '18px 14px 14px', display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, border: `1px solid ${p.line}`, background: p.bg, borderRadius: 8, padding: '7px 10px', color: p.muted, fontSize: 13 }}>
              <Search {...icon} size={14} /> <span style={{ flex: 1 }}>Search</span> <span style={{ fontSize: 12 }}>Ctrl P</span>
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <div style={{ flex: 1, display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 6, border: `1px solid ${p.accent}`, color: p.accent, borderRadius: 8, padding: '6px 0', fontSize: 13 }}>
                <FilePlus size={14} strokeWidth={1.75} color={p.accent} /> New note
              </div>
              <div style={{ flex: 1, display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 6, border: `1px solid ${p.line}`, borderRadius: 8, padding: '6px 0', fontSize: 13 }}>
                <FolderPlus {...icon} size={14} color={p.text} /> New folder
              </div>
            </div>
          </div>
          <div style={{ flex: 1, padding: '2px 8px', position: 'relative' }}>
            {rows.map((r, i) => {
              const d = r.depth ?? 0;
              const glow = r.glow ?? 0;
              const bg = r.active ? p.active : glow > 0 ? `rgba(227,66,52,${0.14 * glow})` : 'transparent';
              return (
                <div key={i} style={{ display: 'flex', alignItems: 'center', gap: 7, height: 32, borderRadius: 6, padding: `0 8px 0 ${8 + d * 18}px`, background: bg, boxShadow: glow > 0 ? `inset 0 0 0 1px rgba(227,66,52,${0.5 * glow})` : 'none', fontWeight: r.active ? 600 : 400, fontSize: 13.5, ...r.style }}>
                  {r.kind === 'folder' ? (
                    <>
                      {r.open ? <ChevronDown {...icon} size={13} /> : <ChevronRight {...icon} size={13} />}
                      {r.open ? <FolderOpen size={15} strokeWidth={1.75} color={p.accent} /> : <Folder size={15} strokeWidth={1.75} color={p.accent} />}
                    </>
                  ) : (
                    <span style={{ paddingLeft: 20, display: 'flex' }}><FileText {...icon} size={14} /></span>
                  )}
                  <span style={{ flex: 1, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{r.name}</span>
                  {r.changed ? <span style={{ width: 7, height: 7, borderRadius: 4, background: p.changed }} /> : null}
                </div>
              );
            })}
          </div>
          <div style={{ borderTop: `1px solid ${p.line}`, padding: '10px 16px 4px', fontSize: 10.5, letterSpacing: '0.08em', color: p.muted }}>FOR YOUR AGENTS</div>
          <div style={{ padding: '0 16px 10px', fontSize: 12.5, color: p.muted, display: 'flex', flexDirection: 'column', gap: 6 }}>
            <span style={{ display: 'flex', gap: 8, alignItems: 'center' }}><Bot {...icon} size={14} /> AGENTS</span>
            <span style={{ display: 'flex', gap: 8, alignItems: 'center' }}><Bot {...icon} size={14} /> CLAUDE</span>
          </div>
          <div style={{ borderTop: `1px solid ${p.line}`, padding: '10px 16px', display: 'flex', alignItems: 'center', gap: 8, fontSize: 13.5 }}>
            <Trash2 {...icon} size={15} /> <span style={{ flex: 1 }}>Trash</span>
            <SquareTerminal {...icon} size={15} /> <Settings {...icon} size={15} />
          </div>
        </div>
        {/* Editor */}
        <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0 }}>
          <div style={{ height: 48, borderBottom: `1px solid ${p.line}`, display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 17, flex: 'none' }}>
            <Undo2 {...icon} /><Redo2 {...icon} />
            <Sep p={p} />
            <span style={{ color: p.muted, fontSize: 12, fontWeight: 600 }}>H1</span>
            <span style={{ color: p.muted, fontSize: 12, fontWeight: 600 }}>H2</span>
            <span style={{ color: p.muted, fontSize: 12, fontWeight: 600 }}>H3</span>
            <Sep p={p} />
            <List {...icon} /><ListOrdered {...icon} /><ListChecks {...icon} />
            <Sep p={p} />
            <Bold {...icon} /><Italic {...icon} /><Strikethrough {...icon} /><Code {...icon} /><Highlighter {...icon} />
            <Sep p={p} />
            <Quote {...icon} /><Link {...icon} /><Paperclip {...icon} />
          </div>
          <div style={{ flex: 1, position: 'relative', overflow: 'hidden', padding: '26px 48px 0' }}>{children}</div>
          <div style={{ height: 26, borderTop: `1px solid ${p.line}`, display: 'flex', alignItems: 'center', justifyContent: 'flex-end', padding: '0 14px', fontSize: 11.5, color: p.muted, flex: 'none' }}>{status}</div>
        </div>
      </div>
      {overlay}
    </div>
  );
};

const Sep: React.FC<{ p: Palette }> = ({ p }) => <span style={{ width: 1, height: 18, background: p.line }} />;
