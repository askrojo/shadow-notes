import { loadFont } from '@remotion/fonts';
import { staticFile } from 'remotion';

// Inter is bundled in public/fonts (SIL OFL), so renders never wait on the network.
export const fontFamily = 'Inter';
for (const w of ['400', '500', '600', '700']) {
  loadFont({ family: fontFamily, url: staticFile(`fonts/inter-latin-${w}-normal.woff2`), weight: w, style: 'normal' });
}

export type Palette = typeof light;

export const light = {
  bg: '#ffffff',
  panel: '#f6f6f4',
  text: '#1c1c1c',
  muted: '#6b6b68',
  line: '#e4e4e0',
  hover: '#ececea',
  active: '#e2e2df',
  accent: '#e34234',
  accentSoft: '#fdeceb',
  hl: '#fff3a3',
  changed: '#4f86d9',
  shadow: 'rgba(0,0,0,0.16)',
  stage: '#f6f6f4',
};

export const dark: Palette = {
  bg: '#1c1c1c',
  panel: '#232322',
  text: '#e8e8e4',
  muted: '#9a9a95',
  line: '#333331',
  hover: '#2c2c2b',
  active: '#353533',
  accent: '#e34234',
  accentSoft: '#3a2422',
  hl: '#5c5020',
  changed: '#7ea6e8',
  shadow: 'rgba(0,0,0,0.45)',
  stage: '#161616',
};

export const FPS = 30;
// Scene starts and lengths in frames (30 fps). Total 1350 = 45 s.
export const SCENES = {
  s1: [0, 135],
  s2: [135, 180],
  s3: [315, 180],
  s4: [495, 158],
  s5: [653, 247],
  s6: [900, 180],
  s7: [1080, 113],
  s8: [1193, 157],
} as const;
