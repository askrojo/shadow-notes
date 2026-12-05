import React from 'react';
import { AbsoluteFill, useCurrentFrame } from 'remotion';
import { light as p, fontFamily } from '../theme';
import { prog, enter } from '../motion';
import { Headline } from '../ui/Headline';
import { AppWindow } from '../ui/AppWindow';
import { H1, Highlight, Picture, PdfCard, VideoCard } from '../ui/Blocks';
import { ROWS_BASE, QUOTE_PRICING, QUOTE_SOURCE } from '../content';

// Scene 3: one note holds a highlight, a picture, a PDF that opens and a video that plays.
export const S3Note: React.FC = () => {
  const f = useCurrentFrame();
  const rows = ROWS_BASE.map((r) => ({ ...r, active: r.name === 'Pricing psychology quotes' }));
  const block = (start: number) => enter(f, start, undefined, 18);
  const pdfOpen = prog(f, 58, 14);
  const playing = prog(f, 78, 8);
  const scroll = prog(f, 70, 24) * 70;
  const win = enter(f, 0, undefined, 40);

  return (
    <AbsoluteFill style={{ background: p.stage, fontFamily }}>
      <Headline p={p} title="Text, images, PDFs, videos. One note." end={110} />
      <div style={{ position: 'absolute', left: 740, top: 140, ...win }}>
        <AppWindow p={p} rows={rows} tab="Pricing psychology quotes" width={1060} height={800}>
          <div style={{ transform: `translateY(${-scroll}px)` }}>
            <H1 p={p}>Pricing psychology quotes</H1>
            <div style={block(10)}><Highlight p={p} quote={QUOTE_PRICING} source={QUOTE_SOURCE} /></div>
            <div style={block(24)}><Picture w={440} h={140} /></div>
            <div style={block(40)}><PdfCard p={p} name="Pricing that converts.pdf" open={pdfOpen} ph={96} /></div>
            <div style={block(54)}><VideoCard p={p} title="Hooks that stop the scroll" playing={playing} t={Math.max(0, f - 78)} h={200} /></div>
          </div>
        </AppWindow>
      </div>
    </AbsoluteFill>
  );
};
