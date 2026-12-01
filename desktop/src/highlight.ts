import Highlight from '@tiptap/extension-highlight';
import markPlugin from 'markdown-it-mark';
import type MarkdownIt from 'markdown-it';

export const HIGHLIGHTS = ['yellow', 'green', 'pink'] as const;
export type HighlightColor = (typeof HIGHLIGHTS)[number];

const asColor = (v: string | null | undefined): HighlightColor =>
  HIGHLIGHTS.includes(v as HighlightColor) ? (v as HighlightColor) : 'yellow';

const OPEN = /^<mark data-color="(yellow|green|pink)">/;
const CLOSE = /^<\/mark>/;

/**
 * Reads back the `<mark data-color="…">` tags this app writes for green and pink,
 * without turning on raw HTML for the rest of the note.
 */
function colouredMarks(md: MarkdownIt) {
  type Rule = Parameters<MarkdownIt['inline']['ruler']['before']>[2];
  const rule: Rule = (state, silent) => {
    if (state.src.charCodeAt(state.pos) !== 0x3c /* < */) return false;
    const rest = state.src.slice(state.pos);
    const open = OPEN.exec(rest);
    const close = open ? null : CLOSE.exec(rest);
    if (!open && !close) return false;
    if (!silent) {
      const t = state.push(open ? 'shadow_mark_open' : 'shadow_mark_close', 'mark', open ? 1 : -1);
      if (open) t.attrSet('data-color', open[1]);
    }
    state.pos += (open ?? close)![0].length;
    return true;
  };
  md.inline.ruler.before('html_inline', 'shadow_mark', rule);
  md.renderer.rules.shadow_mark_open = (tokens, i) => `<mark data-color="${tokens[i].attrGet('data-color')}">`;
  md.renderer.rules.shadow_mark_close = () => '</mark>';
}

const ready = new WeakSet<MarkdownIt>();

/**
 * Highlighter with three colours. In the `.md` file yellow is `==text==` (the form
 * Obsidian and most Markdown tools read); green and pink have no Markdown form, so
 * they are written as `<mark data-color="green">text</mark>`.
 */
export const ColorHighlight = Highlight.extend({
  // Outside bold, italic and links, so a highlighted line is written as one ==…== run.
  priority: 101,
  addAttributes() {
    return {
      color: {
        default: 'yellow',
        parseHTML: (el: HTMLElement) => asColor(el.getAttribute('data-color')),
        renderHTML: (attrs: { color?: string }) => ({ 'data-color': asColor(attrs.color) }),
      },
    };
  },
  addStorage() {
    return {
      markdown: {
        serialize: {
          open: (_s: unknown, mark: { attrs: { color?: string } }) => {
            const c = asColor(mark.attrs.color);
            return c === 'yellow' ? '==' : `<mark data-color="${c}">`;
          },
          close: (_s: unknown, mark: { attrs: { color?: string } }) =>
            asColor(mark.attrs.color) === 'yellow' ? '==' : '</mark>',
          mixable: true,
          expelEnclosingWhitespace: true,
        },
        parse: {
          // The parser calls this before every parse, on the same markdown-it.
          setup(md: MarkdownIt) {
            if (ready.has(md)) return;
            ready.add(md);
            md.use(markPlugin);
            colouredMarks(md);
          },
        },
      },
    };
  },
});
