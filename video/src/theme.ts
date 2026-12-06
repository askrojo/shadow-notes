import { loadFont } from '@remotion/google-fonts/Inter';

export const { fontFamily } = loadFont('normal', { weights: ['400', '500', '600', '700'], subsets: ['latin'] });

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
// Scene starts in frames (30 fps). Total 900 = 30 s.
export const SCENES = {
  s1: [0, 90],
  s2: [90, 120],
  s3: [210, 120],
  s4: [330, 105],
  s5: [435, 165],
  s6: [600, 120],
  s7: [720, 75],
  s8: [795, 105],
} as const;
