// Sample Shadow folder used across the video. Written for the video; no real people or brands.
import type { Row } from './ui/AppWindow';

export const QUOTE_PRICING = 'People don’t buy the cheapest plan. They buy the plan that makes the decision feel safe.';
export const QUOTE_SOURCE = 'pricingfieldnotes.blog/safe-choices';

export const ROWS_BASE: Row[] = [
  { name: 'Inbox', kind: 'folder', open: true },
  { name: 'Pricing psychology quotes', kind: 'note', depth: 1 },
  { name: 'Hooks that stop the scroll', kind: 'note', depth: 1 },
  { name: 'Swipe file', kind: 'folder', open: true },
  { name: 'Landing page I loved', kind: 'note', depth: 1 },
  { name: 'Thumbnail references', kind: 'note', depth: 1 },
  { name: 'LinkedIn ideas', kind: 'folder', open: true },
  { name: 'Pricing', kind: 'folder', depth: 1 },
  { name: 'Video ideas', kind: 'folder' },
  { name: 'Reading', kind: 'folder' },
];

export const DRAFT_TITLE = 'Post draft';
export const DRAFT_BODY = [
  'Your cheapest plan isn’t your best seller. Your safest one is.',
  'Three things I keep seeing in my saved notes:',
  '1. People pick the plan that feels hard to regret.',
  '2. A crossed-out price makes the middle plan feel like a win.',
  '3. The first line has to earn the second one.',
  'What’s the safest choice on your pricing page?',
];

export const AGENT_PROMPT = 'Draft a LinkedIn post from my pricing saves';
