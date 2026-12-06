import React from 'react';
import { AbsoluteFill, Composition, Sequence } from 'remotion';
import { SCENES, light } from './theme';
import { S1Scattered } from './scenes/S1Scattered';
import { S2Save } from './scenes/S2Save';
import { S3Note } from './scenes/S3Note';
import { S4Private } from './scenes/S4Private';
import { S5Agent } from './scenes/S5Agent';
import { S6Sync } from './scenes/S6Sync';
import { S7Organise } from './scenes/S7Organise';
import { S8End } from './scenes/S8End';
import { Fade } from './ui/Fade';
import { Reel } from './reel/Reel';
import { Cover } from './reel/Cover';
import { REEL } from './reel/timing';

const LIST: [keyof typeof SCENES, React.FC, boolean][] = [
  ['s1', S1Scattered, true], ['s2', S2Save, true], ['s3', S3Note, true], ['s4', S4Private, true],
  ['s5', S5Agent, true], ['s6', S6Sync, true], ['s7', S7Organise, true], ['s8', S8End, false],
];

const Explainer: React.FC = () => (
  <AbsoluteFill style={{ background: light.stage }}>
    {LIST.map(([k, C, out]) => (
      <Sequence key={k} from={SCENES[k][0]} durationInFrames={SCENES[k][1]}>
        <Fade dur={SCENES[k][1]} inF={k === 's1' ? 0 : 6} outF={out ? 8 : 0}><C /></Fade>
      </Sequence>
    ))}
  </AbsoluteFill>
);

export const Root: React.FC = () => (
  <>
    <Composition id="Reel" component={Reel} durationInFrames={REEL.seconds * REEL.fps} fps={REEL.fps} width={REEL.width} height={REEL.height} />
    <Composition id="ReelCover" component={Cover} durationInFrames={1} fps={30} width={1080} height={1920} />
    <Composition id="Explainer" component={Explainer} durationInFrames={1350} fps={30} width={1920} height={1080} />
    {LIST.map(([k, C]) => (
      <Composition key={k} id={k.toUpperCase()} component={C} durationInFrames={SCENES[k][1]} fps={30} width={1920} height={1080} />
    ))}
  </>
);
