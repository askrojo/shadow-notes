import { useEffect, useState } from 'react';
import { useEditorState, type Editor } from '@tiptap/react';
import { ExternalLink, Pencil, Unlink } from 'lucide-react';
import { openLink } from './vault';

/** A small bar under a link while the cursor is in it: open it, change it or remove it. */
export function LinkBubble({ editor, onEdit }: { editor: Editor; onEdit: () => void }) {
  const s = useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      href: e.isActive('link') ? ((e.getAttributes('link').href as string | undefined) ?? null) : null,
      from: e.state.selection.from,
      focused: e.isFocused,
    }),
  });
  // Re-render on scroll/resize so the bar follows the link.
  const [, setTick] = useState(0);

  // Follow the link when the note scrolls or the window resizes.
  useEffect(() => {
    const bump = () => setTick((n) => n + 1);
    const scroller = editor.view.dom.closest('.editor-scroll');
    scroller?.addEventListener('scroll', bump);
    window.addEventListener('resize', bump);
    return () => {
      scroller?.removeEventListener('scroll', bump);
      window.removeEventListener('resize', bump);
    };
  }, [editor]);

  if (!s.href) return null;
  const c = editor.view.coordsAtPos(s.from);
  // The bar is at most 420px wide (see .link-bubble); keep it inside the window.
  const left = Math.max(8, Math.min(c.left - 12, window.innerWidth - 428));
  return (
    <div
      className="link-bubble"
      style={{ left, top: c.bottom + 6 }}
      onMouseDown={(e) => e.preventDefault()}
    >
      <button className="link-url" title="Open in your browser" onClick={() => void openLink(s.href!)}>
        {s.href}
      </button>
      <button className="tool" title="Open in your browser (Ctrl+click)" aria-label="Open link" onClick={() => void openLink(s.href!)}>
        <ExternalLink />
      </button>
      <button className="tool" title="Change link (Ctrl+K)" aria-label="Change link" onClick={onEdit}>
        <Pencil />
      </button>
      <button
        className="tool"
        title="Remove link"
        aria-label="Remove link"
        onClick={() => editor.chain().focus().extendMarkRange('link').unsetLink().run()}
      >
        <Unlink />
      </button>
    </div>
  );
}
