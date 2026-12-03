import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useEditorState, type Editor } from '@tiptap/react';
import {
  Undo2,
  Redo2,
  Heading1,
  Heading2,
  Heading3,
  List,
  ListOrdered,
  ListTodo,
  Bold,
  Italic,
  Strikethrough,
  Code,
  Quote,
  SquareCode,
  Minus,
  Link as LinkIcon,
  Highlighter,
  Eraser,
  Paperclip,
  Heading,
  ImagePlus,
} from 'lucide-react';
import { HIGHLIGHTS, type HighlightColor } from './highlight';

/** Formatting buttons above the note, so every format can be found without knowing shortcuts. */
export function Toolbar({
  editor,
  linkOpen,
  setLinkOpen,
  onAttach,
  compact,
}: {
  editor: Editor;
  linkOpen: boolean;
  setLinkOpen: (open: boolean | ((o: boolean) => boolean)) => void;
  /** Picks pictures, videos or files to add to the note. */
  onAttach: () => void;
  /**
   * The phone's bar above the keyboard (plan M5, mockup 5): the everyday formats
   * first (bold, italic, checklist, bullets, heading, link, picture), the rest after
   * them along the same sideways-scrolling row.
   */
  compact?: boolean;
}) {
  const s = useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      h1: e.isActive('heading', { level: 1 }),
      h2: e.isActive('heading', { level: 2 }),
      h3: e.isActive('heading', { level: 3 }),
      bullet: e.isActive('bulletList'),
      ordered: e.isActive('orderedList'),
      task: e.isActive('taskList'),
      bold: e.isActive('bold'),
      italic: e.isActive('italic'),
      strike: e.isActive('strike'),
      code: e.isActive('code'),
      quote: e.isActive('blockquote'),
      codeBlock: e.isActive('codeBlock'),
      link: e.isActive('link'),
      highlight: e.isActive('highlight') ? ((e.getAttributes('highlight').color as HighlightColor) ?? 'yellow') : null,
      canUndo: e.can().undo(),
      canRedo: e.can().redo(),
    }),
  });
  const run = () => editor.chain().focus();
  const [hlOpen, setHlOpen] = useState(false);

  // Ctrl+K inside the note opens the link box.
  useEffect(() => {
    const dom = editor.view.dom;
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setLinkOpen(true);
      }
    };
    dom.addEventListener('keydown', onKey);
    return () => dom.removeEventListener('keydown', onKey);
  }, [editor, setLinkOpen]);

  if (compact) {
    const level = s.h1 ? 1 : s.h2 ? 2 : s.h3 ? 3 : 0;
    // One heading button: none, then H1, H2, H3, and back to plain text.
    const nextHeading = () => {
      if (level === 3) run().setParagraph().run();
      else run().setHeading({ level: (level + 1) as 1 | 2 | 3 }).run();
    };
    const HeadingIcon = [Heading, Heading1, Heading2, Heading3][level];
    return (
      <div className="toolbar phone-bar" role="toolbar" aria-label="Formatting">
        <Btn label="Bold" active={s.bold} onClick={() => run().toggleBold().run()}>
          <Bold />
        </Btn>
        <Btn label="Italic" active={s.italic} onClick={() => run().toggleItalic().run()}>
          <Italic />
        </Btn>
        <Btn label="Checklist" active={s.task} onClick={() => run().toggleTaskList().run()}>
          <ListTodo />
        </Btn>
        <Btn label="Bullet list" active={s.bullet} onClick={() => run().toggleBulletList().run()}>
          <List />
        </Btn>
        <Btn label={level ? `Heading ${level} (tap for ${level === 3 ? 'plain text' : `heading ${level + 1}`})` : 'Heading'} active={!!level} onClick={nextHeading}>
          <HeadingIcon />
        </Btn>
        <div className="link-wrap">
          <Btn label="Link" active={s.link || linkOpen} onClick={() => setLinkOpen((o) => !o)}>
            <LinkIcon />
          </Btn>
        </div>
        <Btn label="Add a picture" onClick={onAttach}>
          <ImagePlus />
        </Btn>
        <Sep />
        <Btn label="Undo" disabled={!s.canUndo} onClick={() => run().undo().run()}>
          <Undo2 />
        </Btn>
        <Btn label="Redo" disabled={!s.canRedo} onClick={() => run().redo().run()}>
          <Redo2 />
        </Btn>
        <Btn label="Numbered list" active={s.ordered} onClick={() => run().toggleOrderedList().run()}>
          <ListOrdered />
        </Btn>
        <Btn label="Strikethrough" active={s.strike} onClick={() => run().toggleStrike().run()}>
          <Strikethrough />
        </Btn>
        <Btn label="Quote" active={s.quote} onClick={() => run().toggleBlockquote().run()}>
          <Quote />
        </Btn>
        <Btn label="Code block" active={s.codeBlock} onClick={() => run().toggleCodeBlock().run()}>
          <SquareCode />
        </Btn>
        <Btn label="Divider" onClick={() => run().setHorizontalRule().run()}>
          <Minus />
        </Btn>
        {/* Over the note, above the bar: the bar scrolls sideways and would clip it. */}
        {linkOpen && <LinkBox editor={editor} onClose={() => setLinkOpen(false)} />}
      </div>
    );
  }

  return (
    <div className="toolbar" role="toolbar" aria-label="Formatting">
      <Btn label="Undo" keys="Ctrl+Z" disabled={!s.canUndo} onClick={() => run().undo().run()}>
        <Undo2 />
      </Btn>
      <Btn label="Redo" keys="Ctrl+Y" disabled={!s.canRedo} onClick={() => run().redo().run()}>
        <Redo2 />
      </Btn>
      <Sep />
      <Btn label="Heading 1" keys="# then space" active={s.h1} onClick={() => run().toggleHeading({ level: 1 }).run()}>
        <Heading1 />
      </Btn>
      <Btn label="Heading 2" keys="## then space" active={s.h2} onClick={() => run().toggleHeading({ level: 2 }).run()}>
        <Heading2 />
      </Btn>
      <Btn label="Heading 3" keys="### then space" active={s.h3} onClick={() => run().toggleHeading({ level: 3 }).run()}>
        <Heading3 />
      </Btn>
      <Sep />
      <Btn label="Bullet list" keys="- then space" active={s.bullet} onClick={() => run().toggleBulletList().run()}>
        <List />
      </Btn>
      <Btn label="Numbered list" keys="1. then space" active={s.ordered} onClick={() => run().toggleOrderedList().run()}>
        <ListOrdered />
      </Btn>
      <Btn label="Checklist" keys="[ ] then space" active={s.task} onClick={() => run().toggleTaskList().run()}>
        <ListTodo />
      </Btn>
      <Sep />
      <Btn label="Bold" keys="Ctrl+B" active={s.bold} onClick={() => run().toggleBold().run()}>
        <Bold />
      </Btn>
      <Btn label="Italic" keys="Ctrl+I" active={s.italic} onClick={() => run().toggleItalic().run()}>
        <Italic />
      </Btn>
      <Btn label="Strikethrough" keys="Ctrl+Shift+S" active={s.strike} onClick={() => run().toggleStrike().run()}>
        <Strikethrough />
      </Btn>
      <Btn label="Inline code" keys="Ctrl+E" active={s.code} onClick={() => run().toggleCode().run()}>
        <Code />
      </Btn>
      <div className="link-wrap">
        <Btn
          label="Highlight"
          keys="Ctrl+Shift+H"
          active={!!s.highlight || hlOpen}
          onClick={() => {
            setLinkOpen(false);
            setHlOpen((o) => !o);
          }}
        >
          <Highlighter />
          <span className="hl-bar" data-color={s.highlight ?? 'yellow'} aria-hidden />
        </Btn>
        {hlOpen && <HighlightBox editor={editor} current={s.highlight} onClose={() => setHlOpen(false)} />}
      </div>
      <Sep />
      <Btn label="Quote" keys="> then space" active={s.quote} onClick={() => run().toggleBlockquote().run()}>
        <Quote />
      </Btn>
      <Btn label="Code block" keys="``` then space" active={s.codeBlock} onClick={() => run().toggleCodeBlock().run()}>
        <SquareCode />
      </Btn>
      <Btn label="Divider" keys="--- then Enter" onClick={() => run().setHorizontalRule().run()}>
        <Minus />
      </Btn>
      <div className="link-wrap">
        <Btn
          label="Link"
          keys="Ctrl+K"
          active={s.link || linkOpen}
          onClick={() => {
            setHlOpen(false);
            setLinkOpen((o) => !o);
          }}
        >
          <LinkIcon />
        </Btn>
        {linkOpen && <LinkBox editor={editor} onClose={() => setLinkOpen(false)} />}
      </div>
      <Btn label="Add a picture, video or file" keys="or paste / drop it in the note" onClick={onAttach}>
        <Paperclip />
      </Btn>
    </div>
  );
}

function Btn(p: { label: string; keys?: string; active?: boolean; disabled?: boolean; onClick: () => void; children: ReactNode }) {
  const tip = p.keys ? `${p.label} (${p.keys})` : p.label;
  return (
    <button
      type="button"
      className={`tool${p.active ? ' on' : ''}`}
      title={tip}
      aria-label={p.label}
      aria-pressed={p.active}
      disabled={p.disabled}
      // Keep the cursor and selection in the note when a button is clicked.
      onMouseDown={(e) => e.preventDefault()}
      onClick={p.onClick}
    >
      {p.children}
    </button>
  );
}

const Sep = () => <span className="tool-sep" aria-hidden />;

const COLOUR_NAMES: Record<HighlightColor, string> = { yellow: 'Yellow', green: 'Green', pink: 'Pink' };

/** Three highlighter colours, plus a way to take a highlight off. */
function HighlightBox({ editor, current, onClose }: { editor: Editor; current: HighlightColor | null; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const close = (e: Event) => {
      const outside = !box.current?.parentElement?.contains(e.target as Node);
      if (e instanceof KeyboardEvent ? e.key === 'Escape' : outside) onClose();
    };
    window.addEventListener('mousedown', close);
    window.addEventListener('keydown', close);
    return () => {
      window.removeEventListener('mousedown', close);
      window.removeEventListener('keydown', close);
    };
  }, [onClose]);

  const pick = (color: HighlightColor | null) => {
    const chain = editor.chain().focus();
    (color ? chain.setHighlight({ color }) : chain.unsetHighlight()).run();
    onClose();
  };

  return (
    <div className="hl-box" ref={box} role="menu" aria-label="Highlight colour">
      {HIGHLIGHTS.map((c) => (
        <button
          key={c}
          type="button"
          role="menuitemradio"
          aria-checked={current === c}
          className={`swatch${current === c ? ' on' : ''}`}
          data-color={c}
          title={`${COLOUR_NAMES[c]} highlight`}
          aria-label={`${COLOUR_NAMES[c]} highlight`}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => pick(c)}
        />
      ))}
      <span className="tool-sep" aria-hidden />
      <button
        type="button"
        className="tool"
        title="Remove highlight"
        aria-label="Remove highlight"
        disabled={!current}
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => pick(null)}
      >
        <Eraser />
      </button>
    </div>
  );
}

function LinkBox({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const current = (editor.getAttributes('link').href as string | undefined) ?? '';
  const [url, setUrl] = useState(current);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.select(), []);

  const apply = () => {
    const href = url.trim();
    const chain = editor.chain().focus().extendMarkRange('link');
    if (!href) chain.unsetLink().run();
    else {
      const full = /^[a-z][a-z0-9+.-]*:/i.test(href) ? href : `https://${href}`;
      if (editor.state.selection.empty && !editor.isActive('link')) {
        // Nothing selected: insert the address itself as the link text.
        chain.insertContent({ type: 'text', text: full, marks: [{ type: 'link', attrs: { href: full } }] }).run();
      } else chain.setLink({ href: full }).run();
    }
    onClose();
  };

  return (
    <div className="link-box">
      <input
        ref={input}
        value={url}
        placeholder="Paste a link"
        aria-label="Link address"
        onChange={(e) => setUrl(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            apply();
          } else if (e.key === 'Escape') {
            onClose();
            editor.commands.focus();
          }
        }}
      />
      <button type="button" onClick={apply}>
        {url.trim() ? 'Apply' : 'Remove'}
      </button>
    </div>
  );
}
