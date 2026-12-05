import React from 'react';
import { AbsoluteFill } from 'remotion';
import { light as p, fontFamily } from '../theme';
import { Headline } from '../ui/Headline';

// Temporary: headline only, until the scene's motion is built.
export const Placeholder: React.FC<{ title: string; sub?: string }> = ({ title, sub }) => (
  <AbsoluteFill style={{ background: p.stage, fontFamily }}>
    <Headline p={p} title={title} sub={sub} />
  </AbsoluteFill>
);
