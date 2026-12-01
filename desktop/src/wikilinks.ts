/**
 * [[Wikilinks]] between notes, written the way Obsidian and most agents write them:
 * `[[Note name]]`, `[[Folder/Note name]]` or `[[Note name|shown text]]`.
 *
 * They stay plain text in the file (so they survive any editor and any agent);
 * the editor only paints them as links, and Ctrl+click opens the note.
 */
import { Extension } from '@tiptap/core';
import { Plugin, PluginKey } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
import type { Node as PMNode } from '@tiptap/pm/model';
import { parentOf, titleOf } from './vault';

const LINK = /\[\[([^[\]\n|]+)(?:\|[^[\]\n]*)?\]\]/g;

/** The note a link names, without a `#heading` part or a `.md` ending. */
export function linkTarget(raw: string): string {
  return raw.split('#')[0].trim().replace(/\.md$/i, '');
}

/** Finds the note a [[link]] points at, preferring one in the same folder as `from`. */
export function resolveWikilink(target: string, notes: string[], from = ''): string | null {
  const t = linkTarget(target).toLowerCase();
  if (!t) return null;
  if (t.includes('/')) return notes.find((p) => p.toLowerCase() === `${t}.md`) ?? null;
  const matches = notes.filter((p) => titleOf(p).toLowerCase() === t);
  if (!matches.length) return null;
  const here = parentOf(from);
  return (
    matches.find((p) => parentOf(p) === here) ??
    [...matches].sort((a, b) => a.split('/').length - b.split('/').length || a.localeCompare(b))[0]
  );
}

/** How to write a link to `path`: its title, or its folder path if another note has the same title. */
export function linkTextFor(path: string, notes: string[]): string {
  const title = titleOf(path);
  const clash = notes.some((p) => p !== path && titleOf(p).toLowerCase() === title.toLowerCase());
  return clash ? path.replace(/\.md$/i, '') : title;
}

/** Text blocks where links count: not code blocks or raw Markdown blocks. */
const linkable = (node: PMNode) => node.isTextblock && !node.type.spec.code;

/** The [[link]] target at a document position, if the position is inside one. */
export function wikilinkAt(doc: PMNode, pos: number): string | null {
  const $pos = doc.resolve(pos);
  const block = $pos.parent;
  if (!linkable(block)) return null;
  const offset = $pos.parentOffset;
  // Inline code is not a link either.
  if ($pos.marks().some((m) => m.type.name === 'code')) return null;
  const text = block.textBetween(0, block.content.size, undefined, '￼');
  for (const m of text.matchAll(LINK)) {
    if (offset >= m.index! && offset <= m.index! + m[0].length) return linkTarget(m[1]);
  }
  return null;
}

type Storage = { notes: string[]; from: string };
const key = new PluginKey<DecorationSet>('wikilinks');

function decorate(doc: PMNode, storage: Storage): DecorationSet {
  const out: Decoration[] = [];
  doc.descendants((node, pos) => {
    if (!node.isTextblock) return true;
    if (!linkable(node)) return false;
    const text = node.textBetween(0, node.content.size, undefined, '￼');
    for (const m of text.matchAll(LINK)) {
      const from = pos + 1 + m.index!;
      const to = from + m[0].length;
      // Skip links that are inside inline code.
      const inCode = doc.resolve(from + 2).marks().some((k) => k.type.name === 'code');
      if (inCode) continue;
      const found = resolveWikilink(m[1], storage.notes, storage.from);
      out.push(
        Decoration.inline(from, to, {
          class: found ? 'wikilink' : 'wikilink missing',
          title: found ? `Ctrl+click to open ${found}` : `Ctrl+click to create "${linkTarget(m[1])}"`,
        }),
      );
    }
    return false;
  });
  return DecorationSet.create(doc, out);
}

/** Paints [[links]], dimmed when no note has that name yet. */
export const Wikilinks = Extension.create<object, Storage>({
  name: 'wikilinks',

  addStorage() {
    return { notes: [], from: '' };
  },

  addProseMirrorPlugins() {
    const storage = this.storage;
    return [
      new Plugin<DecorationSet>({
        key,
        state: {
          init: (_, state) => decorate(state.doc, storage),
          apply: (tr, old) => (tr.docChanged || tr.getMeta(key) ? decorate(tr.doc, storage) : old),
        },
        props: {
          decorations: (state) => key.getState(state),
        },
      }),
    ];
  },
});

/** Tells the editor which notes exist, so links to missing notes look different. */
export function setWikilinkNotes(editor: { storage: unknown; view: { state: { tr: { setMeta(k: unknown, v: unknown): unknown } }; dispatch(tr: unknown): void }; isDestroyed: boolean }, notes: string[], from: string) {
  const s = (editor.storage as { wikilinks?: Storage }).wikilinks;
  if (!s || editor.isDestroyed) return;
  if (s.from === from && s.notes.length === notes.length && s.notes.every((n, i) => n === notes[i])) return;
  s.notes = notes;
  s.from = from;
  editor.view.dispatch(editor.view.state.tr.setMeta(key, true));
}
