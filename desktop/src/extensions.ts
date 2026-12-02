import StarterKit from '@tiptap/starter-kit';
import Placeholder from '@tiptap/extension-placeholder';
import TaskList from '@tiptap/extension-task-list';
import TaskItem from '@tiptap/extension-task-item';
import { Markdown } from 'tiptap-markdown';
import { InputRule, createDocument, type Editor } from '@tiptap/core';
import BulletList from '@tiptap/extension-bullet-list';
import Link from '@tiptap/extension-link';
import type { Node as PMNode, Mark as PMMark } from '@tiptap/pm/model';
import { ColorHighlight } from './highlight';
import { LineBreak, MarkdownText, RawBlock, RawInline } from './fidelity';
import { Wikilinks } from './wikilinks';
import { Media, FileCard, LinkCard } from './media';

const MARKDOWN_LISTS = ['bulletList', 'taskList'];

type LinkState = { inAutolink?: boolean };
type LinkMark = PMMark & { attrs: { href: string; title?: string | null } };

/** A link whose text is its own address, like a pasted URL. */
function isPlainURL(link: LinkMark, parent: PMNode, index: number): boolean {
  if (link.attrs.title || !/^\w+:/.test(link.attrs.href)) return false;
  const content = parent.child(index);
  if (!content.isText || content.text !== link.attrs.href || content.marks[content.marks.length - 1] !== link) return false;
  return index === parent.childCount - 1 || !link.isInSet(parent.child(index + 1).marks);
}

/**
 * A web address is written as it was typed or pasted (https://…), not wrapped in
 * <…>, when reading it back would find the same address. Anything else keeps the
 * usual [text](address) or <address> form.
 */
const BARE_URL = /^https?:\/\/[^\s<>]*[^\s<>.,;:!?'"*_~)\]]$/i;
const count = (s: string, c: string) => s.split(c).length - 1;
/** A closing bracket ends a bare address only when it closes one opened inside it. */
const writesBare = (href: string) =>
  BARE_URL.test(href) || (/^https?:\/\/[^\s<>]*\)$/i.test(href) && count(href, '(') >= count(href, ')'));
const linkMarkdown = {
  open(state: LinkState, mark: LinkMark, parent: PMNode, index: number) {
    if (!isPlainURL(mark, parent, index)) return '[';
    state.inAutolink = true;
    return writesBare(mark.attrs.href) ? '' : '<';
  },
  close(state: LinkState, mark: LinkMark) {
    const auto = state.inAutolink;
    state.inAutolink = undefined;
    if (auto) return writesBare(mark.attrs.href) ? '' : '>';
    const title = mark.attrs.title ? ` "${mark.attrs.title.replace(/"/g, '\\"')}"` : '';
    return `](${mark.attrs.href.replace(/[()"]/g, '\\$&')}${title})`;
  },
  mixable: true,
};

/**
 * In Markdown, two lists written back to back with the same marker merge into one,
 * so a bullet list followed by a checklist would come back as a single list.
 * Alternating "-" and "*" between neighbouring lists keeps them apart.
 */
function listMarker(parent: PMNode, index: number): string {
  let n = 0;
  for (let i = index - 1; i >= 0 && MARKDOWN_LISTS.includes(parent.child(i).type.name); i--) n++;
  return n % 2 === 0 ? '- ' : '* ';
}

type MdState = { renderList(node: PMNode, delim: string, first: () => string): void };
const serializeList = (state: MdState, node: PMNode, parent: PMNode, index: number) =>
  state.renderList(node, '  ', () => listMarker(parent, index));

/**
 * The editor's schema. Everything here must survive a round trip through
 * Markdown, because the `.md` file on disk is the only copy of a note.
 */
export function noteExtensions(placeholder = 'Start writing…', notePath: () => string = () => '') {
  return [
    StarterKit.configure({
      // All six levels, so a deep heading an agent wrote stays a heading.
      heading: { levels: [1, 2, 3, 4, 5, 6] },
      link: false,
      // Underline has no Markdown form, so it would be lost on save.
      underline: false,
      bulletList: false,
      // Replaced below by versions that write cleaner Markdown (see fidelity.ts).
      text: false,
      hardBreak: false,
    }),
    Link.extend({
      addStorage() {
        return { markdown: { serialize: linkMarkdown, parse: {} } };
      },
    }).configure({
      openOnClick: false,
      autolink: true,
      linkOnPaste: true,
      // No target: a link in a note is never a live link in the window.
      HTMLAttributes: { target: null, rel: 'noopener noreferrer nofollow' },
    }),
    MarkdownText,
    LineBreak,
    RawBlock,
    RawInline,
    BulletList.extend({
      addStorage() {
        return { markdown: { serialize: serializeList } };
      },
    }),
    // tiptap-markdown only marks bullet/ordered lists as tight, so checklists
    // would gain blank lines between items on every save without this.
    TaskList.extend({
      addStorage() {
        return { markdown: { serialize: serializeList } };
      },
      addAttributes() {
        return {
          ...this.parent?.(),
          tight: {
            default: true,
            parseHTML: (el: HTMLElement) => el.getAttribute('data-tight') === 'true' || !el.querySelector('p'),
            renderHTML: (attrs: { tight?: boolean }) => ({ 'data-tight': attrs.tight ? 'true' : null }),
          },
        };
      },
    }),
    TaskItem.extend({
      addInputRules() {
        return [
          ...(this.parent?.() ?? []),
          // Typing "- [ ] " (or "[x] " inside a bullet) turns the bullet into a checkbox,
          // the way it is written in Markdown.
          new InputRule({
            find: /^\[([ xX])?\]\s$/,
            handler: ({ range, match, chain, state }) => {
              const $from = state.doc.resolve(range.from);
              if ($from.depth < 2 || $from.node(-1).type.name !== 'listItem') return null;
              chain()
                .deleteRange(range)
                .toggleTaskList()
                .updateAttributes('taskItem', { checked: (match[1] ?? ' ').toLowerCase() === 'x' })
                .run();
            },
          }),
        ];
      },
    }).configure({ nested: true }),
    ColorHighlight,
    Wikilinks,
    // Pictures, videos, files and link cards on lines of their own (see media.ts).
    Media.configure({ notePath }),
    FileCard,
    LinkCard,
    Placeholder.configure({ placeholder }),
    Markdown.configure({
      html: false,
      tightLists: true,
      bulletListMarker: '-',
      linkify: true,
      // A single newline is a line break, as in Notepad and Obsidian.
      breaks: true,
      transformPastedText: true,
      transformCopiedText: true,
    }),
  ];
}

type MarkdownStorage = {
  markdown: {
    getMarkdown(): string;
    parser: { parse(text: string): string };
    serializer: { serialize(doc: PMNode): string };
  };
};

const withNewline = (md: string) => (md.endsWith('\n') || md === '' ? md : md + '\n');

export function getMarkdown(editor: { storage: unknown }): string {
  return withNewline((editor.storage as MarkdownStorage).markdown.getMarkdown());
}

/** Reads Markdown into a document for this editor, without showing it. */
export function parseMarkdown(editor: Editor, text: string): PMNode {
  const html = (editor.storage as unknown as MarkdownStorage).markdown.parser.parse(text);
  return createDocument(html, editor.schema);
}

/** The Markdown the editor would save for `doc`. */
export function markdownOf(editor: Editor, doc: PMNode): string {
  return withNewline((editor.storage as unknown as MarkdownStorage).markdown.serializer.serialize(doc));
}

/**
 * Shows `doc` in the editor by replacing only the part that differs, so the
 * cursor, selection and scroll position stay where they were (when the change is
 * elsewhere in the note) and undo steps back over just that change.
 */
export function replaceDocument(editor: Editor, next: PMNode): void {
  const { state } = editor;
  // The editor keeps an empty paragraph after a closing list, table or code block so
  // there is somewhere to type; a freshly read note has none. Match it, or the two
  // would differ at the very end and the whole note would be replaced.
  let doc = next;
  const trailing = (d: PMNode) => d.lastChild?.type.name === 'paragraph' && d.lastChild.content.size === 0;
  if (trailing(state.doc) && !trailing(doc)) doc = doc.copy(doc.content.addToEnd(state.doc.lastChild!.copy()));
  const start = state.doc.content.findDiffStart(doc.content);
  if (start == null) return;
  let { a: endA, b: endB } = state.doc.content.findDiffEnd(doc.content)!;
  // When the same text repeats, the two ends can cross the start; push them back.
  const overlap = start - Math.min(endA, endB);
  if (overlap > 0) {
    endA += overlap;
    endB += overlap;
  }
  const tr = state.tr.replace(start, endA, doc.slice(start, endB)).setMeta('shadow-external', true);
  editor.view.dispatch(tr);
}
