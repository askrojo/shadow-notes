import React from 'react';
import { AbsoluteFill, Composition, Sequence } from 'remotion';
import { SCENES } from './theme';
import { S2Save } from './scenes/S2Save';
import { S3Note } from './scenes/S3Note';
import { S5Agent } from './scenes/S5Agent';
import { S8End } from './scenes/S8End';
import { Placeholder } from './scenes/Placeholder';

const Explainer: React.FC = () => (
  <AbsoluteFill>
    <Sequence from={SCENES.s1[0]} durationInFrames={SCENES.s1[1]}><Placeholder title="Saved ideas, scattered everywhere?" /></Sequence>
    <Sequence from={SCENES.s2[0]} durationInFrames={SCENES.s2[1]}><S2Save /></Sequence>
    <Sequence from={SCENES.s3[0]} durationInFrames={SCENES.s3[1]}><S3Note /></Sequence>
    <Sequence from={SCENES.s4[0]} durationInFrames={SCENES.s4[1]}><Placeholder title="Stays on your devices. No cloud." sub="No account · Your storage is the only limit" /></Sequence>
    <Sequence from={SCENES.s5[0]} durationInFrames={SCENES.s5[1]}><S5Agent /></Sequence>
    <Sequence from={SCENES.s6[0]} durationInFrames={SCENES.s6[1]}><Placeholder title="Phone and PC, always in sync." sub="Over your own Wi-Fi · Deletes sync too" /></Sequence>
    <Sequence from={SCENES.s7[0]} durationInFrames={SCENES.s7[1]}><Placeholder title="Drag to organise. Light or dark." /></Sequence>
    <Sequence from={SCENES.s8[0]} durationInFrames={SCENES.s8[1]}><S8End /></Sequence>
  </AbsoluteFill>
);

export const Root: React.FC = () => (
  <>
    <Composition id="Explainer" component={Explainer} durationInFrames={900} fps={30} width={1920} height={1080} />
    <Composition id="S2Save" component={S2Save} durationInFrames={SCENES.s2[1]} fps={30} width={1920} height={1080} />
    <Composition id="S3Note" component={S3Note} durationInFrames={SCENES.s3[1]} fps={30} width={1920} height={1080} />
    <Composition id="S5Agent" component={S5Agent} durationInFrames={SCENES.s5[1]} fps={30} width={1920} height={1080} />
    <Composition id="S8End" component={S8End} durationInFrames={SCENES.s8[1]} fps={30} width={1920} height={1080} />
  </>
);
