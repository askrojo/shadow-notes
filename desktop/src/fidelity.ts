/**
 * Keeps a note's Markdown as it was written.
 *
 * The editor shows a note as rich text and writes it back as Markdown when it is
 * saved. Anything the editor has no rich form for (a table an agent wrote, front
 * matter, an HTML comment, an image) would otherwise be flattened or dropped on
 * the first save. Here those are kept as raw Markdown: shown as plain text in a
 * box, and written back exactly as they were.
 *
 * It also writes plain text with as few backslashes as Markdown allows, so a
 * Windows path, a [[wikilink]] or "a < b" stay readable in the file.
 */
import { Node, mergeAttributes } from '@tiptap/core';
import Text from '@tiptap/extension-text';
import HardBreak from '@tiptap/extension-hard-break';
import type MarkdownIt from 'markdown-it';
import type { Node as PMNode } from '@tiptap/pm/model';

type Token = ReturnType<MarkdownIt['parse']>[number];
type StateCore = Parameters<Parameters<MarkdownIt['core']['ruler']['push']>[1]>[0];
type StateBlock = Parameters<Parameters<MarkdownIt['block']['ruler']['push']>[1]>[0];
type StateInline = Parameters<Parameters<MarkdownIt['inline']['ruler']['push']>[1]>[0];

type SerializerState = {
  out: string;
  closed: unknown;
  inAutolink?: boolean;
  esc(str: string, startOfLine?: boolean): string;
  text(text: string, escape?: boolean): void;
  write(content?: string): void;
  atBlank(): boolean;
  closeBlock(node: PMNode): void;
  ensureNewLine(): void;
};

const KINDS: Record<string, string> = {
  'front matter': 'Front matter',
  table: 'Table',
  footnote: 'Footnote',
};

/** A block of Markdown kept exactly as written. */
export const RawBlock = Node.create({
  name: 'rawBlock',
  group: 'block',
  content: 'text*',
  marks: '',
  code: true,
  defining: true,

  addAttributes() {
    return {
      kind: {
        default: 'raw',
        parseHTML: (el: HTMLElement) => el.getAttribute('data-raw') ?? 'raw',
        renderHTML: (attrs: { kind?: string }) => ({
          'data-raw': attrs.kind,
          'data-label': KINDS[attrs.kind ?? ''] ?? 'Markdown',
        }),
      },
    };
  },

  parseHTML() {
    // Ahead of the code block's plain `pre` rule.
    return [{ tag: 'pre[data-raw]', preserveWhitespace: 'full', priority: 60 }];
  },

  renderHTML({ HTMLAttributes }) {
    return ['pre', mergeAttributes(HTMLAttributes, { class: 'raw-block', spellcheck: 'false' }), ['code', 0]];
  },

  addStorage() {
    return {
      markdown: {
        serialize(state: SerializerState, node: PMNode) {
          state.text(node.textContent, false);
          state.closeBlock(node);
        },
        parse: {
          setup(md: MarkdownIt) {
            if (ready.has(md)) return;
            ready.add(md);
            keepRawBlocks(md);
          },
        },
      },
    };
  },
});

/** Inline Markdown kept exactly as written (images, which are not shown or loaded). */
export const RawInline = Node.create({
  name: 'rawInline',
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,

  addAttributes() {
    return {
      text: {
        default: '',
        parseHTML: (el: HTMLElement) => el.getAttribute('data-raw-inline') ?? '',
        renderHTML: (attrs: { text?: string }) => ({ 'data-raw-inline': attrs.text }),
      },
    };
  },

  parseHTML() {
    return [{ tag: 'span[data-raw-inline]' }];
  },

  renderHTML({ node, HTMLAttributes }) {
    return [
      'span',
      mergeAttributes(HTMLAttributes, {
        class: 'raw-inline',
        title: 'An image link. Images are not loaded, so a note cannot report back when it is opened.',
      }),
      node.attrs.text as string,
    ];
  },

  renderText({ node }) {
    return node.attrs.text as string;
  },

  addStorage() {
    return {
      markdown: {
        serialize(state: SerializerState, node: PMNode) {
          state.write(node.attrs.text as string);
        },
        parse: {},
      },
    };
  },
});

/** Plain text, escaped only where Markdown would otherwise read it differently. */
export const MarkdownText = Text.extend({
  addStorage() {
    return {
      markdown: {
        serialize(state: SerializerState, node: PMNode) {
          state.esc = escapeText;
          state.text(node.text ?? '', !state.inAutolink);
        },
        parse: {},
      },
    };
  },
});

/**
 * A line break inside a paragraph (Shift+Enter, or a single newline in the file)
 * is written as a plain newline. The editor reads single newlines as line breaks
 * (like Obsidian and Notepad), so lines an agent wrote one under the other stay
 * that way instead of being joined into one line on the first save.
 */
export const LineBreak = HardBreak.extend({
  addStorage() {
    return {
      markdown: {
        serialize(state: SerializerState, node: PMNode, parent: PMNode, index: number) {
          // Trailing breaks have nothing after them to separate.
          let last = true;
          for (let i = index + 1; i < parent.childCount; i++) if (parent.child(i).type !== node.type) last = false;
          if (last) return;
          // A heading is one line in Markdown; a break inside one becomes a space.
          state.write(parent.type.name === 'heading' ? ' ' : '\n');
        },
        parse: {},
      },
    };
  },
});

const ready = new WeakSet<MarkdownIt>();

function keepRawBlocks(md: MarkdownIt) {
  md.block.ruler.before('table', 'shadow_front_matter', frontMatter);
  md.block.ruler.before('reference', 'shadow_footnote', footnoteDefinition);
  md.inline.ruler.before('link', 'shadow_footnote_ref', footnoteRef);
  md.core.ruler.after('block', 'shadow_raw_blocks', rawBlocks);
  md.renderer.rules.shadow_raw_inline = (tokens, i) => {
    const safe = md.utils.escapeHtml(tokens[i].content);
    return `<span data-raw-inline="${safe}">${safe}</span>`;
  };
  md.renderer.rules.shadow_raw = (tokens, i) =>
    `<pre data-raw="${md.utils.escapeHtml(tokens[i].info)}"><code>${md.utils.escapeHtml(tokens[i].content)}</code></pre>`;
  md.renderer.rules.image = (tokens, i) => {
    const t = tokens[i];
    const title = t.attrGet('title');
    const text = `![${t.content}](${t.attrGet('src') ?? ''}${title ? ` "${title}"` : ''})`;
    const safe = md.utils.escapeHtml(text);
    return `<span data-raw-inline="${safe}">${safe}</span>`;
  };
}

/** `---` on the first line, up to the next `---` or `...`: YAML front matter. */
function frontMatter(state: StateBlock, startLine: number, endLine: number, silent: boolean): boolean {
  if (startLine !== 0 || state.parentType !== 'root' || state.tShift[0] !== 0) return false;
  const line = (n: number) => state.src.slice(state.bMarks[n] + state.tShift[n], state.eMarks[n]);
  if (line(0).trimEnd() !== '---') return false;
  let end = 1;
  while (end < endLine && !/^(---|\.\.\.)\s*$/.test(line(end))) end++;
  if (end >= endLine) return false;
  if (silent) return true;
  const token = state.push('shadow_raw', 'pre', 0);
  token.block = true;
  token.info = 'front matter';
  token.content = state.src.slice(state.bMarks[0], state.eMarks[end]);
  token.map = [0, end + 1];
  state.line = end + 1;
  return true;
}

/** `[^1]: text` (and the indented lines under it): a footnote, which the editor has no form for. */
function footnoteDefinition(state: StateBlock, startLine: number, endLine: number, silent: boolean): boolean {
  if (state.sCount[startLine] - state.blkIndent >= 4) return false;
  const first = state.src.slice(state.bMarks[startLine] + state.tShift[startLine], state.eMarks[startLine]);
  if (!/^\[\^[^\]\s]+\]:/.test(first)) return false;
  if (silent) return true;
  let end = startLine + 1;
  while (end < endLine && (state.isEmpty(end) ? end + 1 < endLine && state.sCount[end + 1] - state.blkIndent >= 4 : state.sCount[end] - state.blkIndent >= 4)) end++;
  while (end > startLine + 1 && state.isEmpty(end - 1)) end--;
  const token = state.push('shadow_raw', 'pre', 0);
  token.block = true;
  token.info = 'footnote';
  token.content = state.getLines(startLine, end, state.blkIndent, false).replace(/\n$/, '');
  token.map = [startLine, end];
  state.line = end;
  return true;
}

/** `[^1]` in text: a footnote reference, kept as written. */
function footnoteRef(state: StateInline, silent: boolean): boolean {
  const m = /^\[\^[^\]\s]+\]/.exec(state.src.slice(state.pos));
  if (!m || /^[(:]/.test(state.src.slice(state.pos + m[0].length))) return false;
  if (!silent) state.push('shadow_raw_inline', '', 0).content = m[0];
  state.pos += m[0].length;
  return true;
}

/**
 * Turns tables into raw blocks holding their original lines. (HTML needs no help:
 * the editor reads it as plain text and writes it back as it was, never rendered.)
 */
function rawBlocks(state: StateCore) {
  const lines = state.src.split('\n');
  const out: Token[] = [];
  const tokens = state.tokens;
  let quoteDepth = 0;
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    if (t.type === 'blockquote_open') quoteDepth++;
    if (t.type === 'blockquote_close') quoteDepth--;
    if (!t.map) {
      out.push(t);
      continue;
    }
    if (t.type === 'table_open') {
      let depth = 0;
      let j = i;
      for (; j < tokens.length; j++) {
        if (tokens[j].type === 'table_open') depth++;
        if (tokens[j].type === 'table_close' && --depth === 0) break;
      }
      const src = unquote(lines.slice(t.map[0], t.map[1]), quoteDepth);
      const body = src && dedent(src);
      if (body != null) {
        out.push(raw(state, t, 'table', body.replace(/\n$/, '')));
        i = j;
        continue;
      }
    }
    out.push(t);
  }
  state.tokens = out;
}

function raw(state: StateCore, from: Token, kind: string, content: string): Token {
  const t = new state.Token('shadow_raw', 'pre', 0);
  t.block = true;
  t.info = kind;
  t.content = content;
  t.map = from.map;
  t.level = from.level;
  return t;
}

/** Removes `depth` levels of "> " quoting; null if a line is not quoted that deep. */
function unquote(src: string[], depth: number): string[] | null {
  const out: string[] = [];
  for (let line of src) {
    for (let d = 0; d < depth; d++) {
      const m = /^ {0,3}> ?/.exec(line);
      if (!m) return null;
      line = line.slice(m[0].length);
    }
    out.push(line);
  }
  return out;
}

/** Removes the indent that a list adds; null if a list marker shares the first line. */
function dedent(src: string[]): string | null {
  if (/^\s*([-*+]|\d+[.)])\s/.test(src[0] ?? '')) return null;
  const indent = Math.min(...src.filter((l) => l.trim()).map((l) => l.length - l.trimStart().length));
  return src.map((l) => l.slice(Math.min(indent, l.length - l.trimStart().length))).join('\n');
}

const PUNCT = /[!-/:-@[-`{-~]/;
const SPACE = /\s/;
const ENTITY = /^&(#\d+|#x[0-9a-f]+|[a-z][a-z0-9]*);/i;
const WIKILINK = /\[\[[^[\]\n]+\]\]/y;

/**
 * Escapes text for Markdown, but only where it would otherwise be read as
 * formatting. Replaces prosemirror-markdown's escaping, which backslashes every
 * `\`, `[`, `]`, `_`, `~` and `<`, so `C:\Users` came back as `C:\\Users` and
 * `[[Note]]` as `\[\[Note\]\]`.
 */
export function escapeText(text: string, startOfLine = false): string {
  let out = '';
  const at = (i: number) => text[i] ?? '';
  // Space (or the end of this piece of text, which is next to a mark delimiter or a
  // line end) on both sides means a `*` or `_` cannot start or end emphasis.
  const loose = (i: number) => i > 0 && i < text.length - 1 && SPACE.test(at(i - 1)) && SPACE.test(at(i + 1));
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '[' && at(i + 1) === '[') {
      WIKILINK.lastIndex = i;
      const m = WIKILINK.exec(text);
      if (m) {
        const end = i + m[0].length;
        // "[[a]](b)" would still be a link to b; break it at the last bracket.
        out += /[([:]/.test(at(end)) ? m[0].slice(0, -1) + '\\]' : m[0];
        i = end - 1;
        continue;
      }
    }
    switch (c) {
      case '\\':
        out += PUNCT.test(at(i + 1)) || i === text.length - 1 ? '\\\\' : c;
        break;
      case '`':
        out += '\\`';
        break;
      case '*':
        out += loose(i) ? c : '\\*';
        break;
      case '_': {
        const word = /\w/;
        out += loose(i) || (i > 0 && word.test(at(i - 1)) && word.test(at(i + 1))) ? c : '\\_';
        break;
      }
      case '~':
        out += at(i - 1) === '~' || at(i + 1) === '~' ? '\\~' : c;
        break;
      case '=': {
        // "==text==" is a highlight; a lone "=" or " == " between spaces is not.
        const run = at(i - 1) === '=' || at(i + 1) === '=';
        let s = i;
        while (at(s - 1) === '=') s--;
        let e = i;
        while (at(e + 1) === '=') e++;
        const spaced = s > 0 && e < text.length - 1 && SPACE.test(at(s - 1)) && SPACE.test(at(e + 1));
        out += run && !spaced ? '\\=' : c;
        break;
      }
      case ']':
        out += /[([:]/.test(at(i + 1)) ? '\\]' : c;
        break;
      case '[':
        out += startOfLine && i === 0 ? '\\[' : c;
        break;
      case '<':
        // Only the highlight tags are read as HTML (see highlight.ts), and <https://…>
        // or <name@host> would turn into a link; keep those as text.
        out += /^(<\/?mark[\s>]|<[a-z][a-z0-9+.-]{1,31}:[^\s<>]*>|<[^\s<>@]+@[^\s<>]+>)/i.test(text.slice(i)) ? '\\<' : c;
        break;
      case '&':
        out += ENTITY.test(text.slice(i)) ? '\\&' : c;
        break;
      default:
        out += c;
    }
  }
  if (startOfLine) {
    out = out
      // Headings, quotes and list markers at the start of a line.
      .replace(/^(\s*)(#{1,6})(?=\s|$)/, '$1\\$2')
      .replace(/^(\s*)>/, '$1\\>')
      .replace(/^(\s*)([-+*])(?=\s|$)/, '$1\\$2')
      .replace(/^(\s*\d+)([.)])(?=\s|$)/, '$1\\$2')
      // A line of only "-" or "=" under text would turn it into a heading.
      .replace(/^(\s*)([-=])(?=[-=\s]*$)/, '$1\\$2');
  }
  return out;
}
