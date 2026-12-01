import { useEffect, useRef, useState } from 'react';
import { useEditorState, type Editor } from '@tiptap/react';
import { TextSelection } from '@tiptap/pm/state';
import { FileText } from 'lucide-react';
import { parentOf, titleOf } from './vault';
import { linkTextFor, setWikilinkNotes } from './wikilinks';

const MAX = 8;

/** While typing `[[name`, offers notes to link to. Enter or Tab picks one, Esc closes. */
export function WikilinkMenu({ editor, notes, current }: { editor: Editor; notes: string[]; current: string }) {
  const typed = useEditorState({
    editor,
    selector: ({ editor: e }) => {
      const { selection } = e.state;
      if (!selection.empty || !e.isFocused) return null;
      const $from = selection.$from;
      if (!$from.parent.isTextblock || $from.parent.type.spec.code) return null;
      if ($from.marks().some((m) => m.type.name === 'code')) return null;
      const before = $from.parent.textBetween(Math.max(0, $from.parentOffset - 100), $from.parentOffset, undefined, '￼');
      const m = /\[\[([^[\]\n|]*)$/.exec(before);
      if (!m) return null;
      return { query: m[1], from: selection.from - m[1].length, to: selection.from };
    },
  });
  const [sel, setSel] = useState(0);
  const [dismissed, setDismissed] = useState<number | null>(null);

  // Keeps link colours right as notes come and go.
  useEffect(() => setWikilinkNotes(editor, notes, current), [editor, notes, current]);

  const q = typed?.query.trim().toLowerCase() ?? '';
  const options = typed
    ? notes
        .filter((p) => p !== current)
        .map((p) => ({ p, t: titleOf(p).toLowerCase(), full: p.toLowerCase() }))
        .filter(({ t, full }) => !q || t.includes(q) || full.includes(q))
        .sort((a, b) => Number(!a.t.startsWith(q)) - Number(!b.t.startsWith(q)) || a.t.localeCompare(b.t))
        .slice(0, MAX)
        .map(({ p }) => p)
    : [];
  const open = !!typed && options.length > 0 && dismissed !== typed.from;

  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    if (typed?.from !== dismissed) setDismissed(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [typed?.from]);

  const choose = (path: string | undefined) => {
    if (!path || !typed) return;
    const { state } = editor;
    const after = state.doc.textBetween(typed.to, Math.min(typed.to + 2, state.selection.$to.end()));
    const text = linkTextFor(path, notes) + (after === ']]' ? '' : ']]');
    let tr = state.tr.insertText(text, typed.from, typed.to);
    // Step over a closing "]]" that was already there.
    if (after === ']]') tr = tr.setSelection(TextSelection.create(tr.doc, typed.from + text.length + 2));
    editor.view.dispatch(tr.scrollIntoView());
    editor.view.focus();
  };

  // Keys reach this before the editor sees them (capture on an element around it).
  const latest = useRef({ open, options, sel, choose, typed });
  latest.current = { open, options, sel, choose, typed };
  useEffect(() => {
    const host = editor.view.dom.parentElement;
    if (!host) return;
    const onKey = (e: KeyboardEvent) => {
      const l = latest.current;
      if (!l.open) return;
      const stop = () => {
        e.preventDefault();
        e.stopPropagation();
      };
      if (e.key === 'ArrowDown') {
        stop();
        setSel((i) => (i + 1) % l.options.length);
      } else if (e.key === 'ArrowUp') {
        stop();
        setSel((i) => (i - 1 + l.options.length) % l.options.length);
      } else if (e.key === 'Enter' || e.key === 'Tab') {
        stop();
        l.choose(l.options[Math.min(l.sel, l.options.length - 1)]);
      } else if (e.key === 'Escape') {
        stop();
        setDismissed(l.typed?.from ?? null);
      }
    };
    host.addEventListener('keydown', onKey, true);
    return () => host.removeEventListener('keydown', onKey, true);
  }, [editor]);

  if (!open || !typed) return null;
  const c = editor.view.coordsAtPos(typed.from);
  const left = Math.max(8, Math.min(c.left - 16, window.innerWidth - 328));
  const below = c.bottom + 6 + 40 * options.length < window.innerHeight;
  return (
    <ul
      className="wiki-menu"
      role="listbox"
      aria-label="Link to a note"
      style={below ? { left, top: c.bottom + 6 } : { left, bottom: window.innerHeight - c.top + 6 }}
      onMouseDown={(e) => e.preventDefault()}
    >
      {options.map((p, i) => (
        <li
          key={p}
          role="option"
          aria-selected={i === sel}
          className={i === sel ? 'sel' : ''}
          onMouseMove={() => setSel(i)}
          onClick={() => choose(p)}
        >
          <FileText aria-hidden />
          <span className="wiki-title">{titleOf(p)}</span>
          {parentOf(p) && <span className="wiki-folder">{parentOf(p)}</span>}
        </li>
      ))}
    </ul>
  );
}
