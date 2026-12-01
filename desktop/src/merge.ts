/**
 * Three-way merge of a note, line by line, for when an agent changes a note on
 * disk while the same note has edits on screen that are not saved yet.
 *
 * `base` is the note as it was when both started, `mine` the text on screen and
 * `theirs` the text now on disk. Changes to different lines are combined; if both
 * sides changed the same lines differently, the merge gives up (returns null) and
 * the app asks which version to keep. A paragraph is one line in Markdown, so in
 * practice two people can work on different paragraphs of the same note.
 */
export function merge3(base: string, mine: string, theirs: string): string | null {
  if (mine === theirs || theirs === base) return mine;
  if (mine === base) return theirs;
  const b = lines(base);
  const a = lines(mine);
  const t = lines(theirs);
  const hunks = [...diff(b, a).map((h) => ({ ...h, side: a })), ...diff(b, t).map((h) => ({ ...h, side: t }))];
  if (hunks.some((h) => h.tooBig)) return null;
  hunks.sort((x, y) => x.start - y.start || x.end - y.end);

  const out: string[] = [];
  let at = 0;
  for (let i = 0; i < hunks.length; ) {
    // Gather every hunk that overlaps this one (from either side) into one region.
    let end = hunks[i].end;
    let j = i + 1;
    while (j < hunks.length && overlaps(hunks[j], end, hunks.slice(i, j))) {
      end = Math.max(end, hunks[j].end);
      j++;
    }
    const region = hunks.slice(i, j);
    const start = region[0].start;
    out.push(...b.slice(at, start));
    const sides = new Set(region.map((h) => h.side));
    if (sides.size === 1) {
      out.push(...apply(b, start, end, region));
    } else {
      const fromMine = apply(b, start, end, region.filter((h) => h.side === a));
      const fromTheirs = apply(b, start, end, region.filter((h) => h.side === t));
      if (fromMine.join('') !== fromTheirs.join('')) return null;
      out.push(...fromMine);
    }
    at = end;
    i = j;
  }
  out.push(...b.slice(at));
  return out.join('');
}

type Hunk = {
  /** Lines start..end of the base are replaced by lines from..to of the side. */
  start: number;
  end: number;
  from: number;
  to: number;
  tooBig?: boolean;
};

function overlaps(h: Hunk, end: number, region: Hunk[]): boolean {
  if (h.start < end) return true;
  // Two changes that touch only overlap if one of them inserts lines at that
  // point, because then the order of the inserted lines would be a guess.
  if (h.start === end) return h.start === h.end || region.some((r) => r.end === end && r.start === r.end);
  return false;
}

/** The base lines start..end with the hunks (all from one side) applied. */
function apply(base: string[], start: number, end: number, hunks: (Hunk & { side: string[] })[]): string[] {
  const out: string[] = [];
  let at = start;
  for (const h of hunks) {
    out.push(...base.slice(at, h.start), ...h.side.slice(h.from, h.to));
    at = h.end;
  }
  out.push(...base.slice(at, end));
  return out;
}

/** Splits text into lines, each keeping its line ending, so joining gives it back. */
function lines(text: string): string[] {
  return text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
}

/** Longest common subsequence diff of two line lists, as replaced ranges. */
function diff(x: string[], y: string[]): Hunk[] {
  let pre = 0;
  while (pre < x.length && pre < y.length && x[pre] === y[pre]) pre++;
  let suf = 0;
  while (suf < x.length - pre && suf < y.length - pre && x[x.length - 1 - suf] === y[y.length - 1 - suf]) suf++;
  const xs = x.slice(pre, x.length - suf);
  const ys = y.slice(pre, y.length - suf);
  if (!xs.length && !ys.length) return [];
  const n = xs.length;
  const m = ys.length;
  // Notes are small; a table this big means something odd, so leave it to the person.
  if (n * m > 4_000_000) return [{ start: pre, end: pre + n, from: pre, to: pre + m, tooBig: true }];
  // lcs[i][j] = length of the LCS of xs[i..] and ys[j..]
  const lcs = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      lcs[i][j] = xs[i] === ys[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  const hunks: Hunk[] = [];
  let i = 0;
  let j = 0;
  let open: Hunk | null = null;
  const close = () => {
    if (open) hunks.push(open);
    open = null;
  };
  while (i < n || j < m) {
    if (i < n && j < m && xs[i] === ys[j]) {
      close();
      i++;
      j++;
      continue;
    }
    open ??= { start: pre + i, end: pre + i, from: pre + j, to: pre + j };
    if (j < m && (i === n || lcs[i][j + 1] >= lcs[i + 1][j])) {
      j++;
      open.to = pre + j;
    } else {
      i++;
      open.end = pre + i;
    }
  }
  close();
  return hunks;
}
