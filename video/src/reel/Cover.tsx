import React from 'react';
import { AbsoluteFill } from 'remotion';
import { Cloud } from 'lucide-react';
import { light as p, fontFamily } from '../theme';
import { Phone } from '../ui/Phone';
import { Logo } from '../ui/Logo';
import { Highlight, Picture, PdfCard, VideoCard } from '../ui/Blocks';
import { QUOTE_PRICING, QUOTE_SOURCE } from '../content';

// Reel cover, 1080 x 1920. Everything that matters sits inside the middle 1080 x 1440,
// the part Instagram shows on the profile grid.
export const Cover: React.FC = () => (
  <AbsoluteFill style={{ background: p.stage, fontFamily }}>
    <div style={{ position: 'absolute', top: 290, left: 0, right: 0, textAlign: 'center', fontSize: 94, fontWeight: 800, lineHeight: 1.02, letterSpacing: '-0.035em', color: p.text }}>
      Every idea you save.
      <br />
      <span style={{ color: p.accent }}>One place. No cloud.</span>
    </div>
    <div style={{ position: 'absolute', left: 540 - 205, top: 600 }}>
      <div style={{ zoom: 1.08 }}>
        <Phone>
          <div style={{ padding: '14px 16px', color: p.text }}>
            <div style={{ fontSize: 12, color: p.muted, marginBottom: 4 }}>Inbox</div>
            <div style={{ fontSize: 22, fontWeight: 700, letterSpacing: '-0.01em', marginBottom: 12 }}>Pricing psychology quotes</div>
            <Highlight p={p} quote={QUOTE_PRICING} source={QUOTE_SOURCE} />
            <Picture w={328} h={104} />
            <VideoCard p={p} title="Hooks that stop the scroll" playing={0} h={170} />
            <PdfCard p={p} name="Pricing that converts.pdf" open={0} />
          </div>
        </Phone>
      </div>
    </div>
    {/* crossed-out cloud beside the phone */}
    <div style={{ position: 'absolute', left: 820, top: 640, width: 200, height: 160, display: 'flex', alignItems: 'center', justifyContent: 'center', transform: 'rotate(8deg)' }}>
      <Cloud size={150} color="#a9a9a4" strokeWidth={1.5} />
      <div style={{ position: 'absolute', width: 210, height: 11, borderRadius: 6, background: p.accent, transform: 'rotate(-28deg)' }} />
    </div>
    <div style={{ position: 'absolute', left: 0, right: 0, top: 1500, display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 22 }}>
      <Logo size={76} />
      <span style={{ fontSize: 56, fontWeight: 700, letterSpacing: '-0.03em', color: p.text }}>shadow notes</span>
    </div>
    <div style={{ position: 'absolute', left: 0, right: 0, top: 1600, textAlign: 'center', fontSize: 34, color: p.muted }}>
      Free and open source · Windows · Android
    </div>
  </AbsoluteFill>
);
