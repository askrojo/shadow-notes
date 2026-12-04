import { useEffect, useRef, useState } from 'react';
import { EditorContent, useEditor } from '@tiptap/react';
import { countWords } from './time';
import { noteExtensions, getMarkdown, parseMarkdown, markdownOf, replaceDocument } from './extensions';
import { Toolbar } from './Toolbar';
import { LinkBubble } from './LinkBubble';
import { WikilinkMenu } from './WikilinkMenu';
import { vault, titleOf, parentOf, revealWindow, openLink } from './vault';
import { merge3 } from './merge';
import { wikilinkAt } from './wikilinks';
import { mark } from './android';
import { saveFiles, filesOf, cardFor, screenshotName, type CardContent } from './media';
import type { EditorView } from '@tiptap/pm/view';

export type SaveState = 'saved' | 'saving' | 'error';

/** What the app can ask of the open note. */
export type EditorHandle = {
  /** Writes any unsaved text right away. */
  flush(): Promise<void>;
  /** Like flush, for when the note or the app is closing: a clash is settled by keeping both. */
  close(): Promise<void>;
  /** True while the note has text on screen that is not on disk yet. */
  dirty(): boolean;
  /** Reads the note from disk again and takes in changes made there (`quiet`: without saying so). */
  reload(quiet?: boolean): Promise<void>;
  /** Puts the cursor in the title with it selected, ready to type a name. */
  focusTitle(): void;
  /** Where the cursor is and how much text there is (for the phone's device tests). */
  state(): { cursor: number; chars: number; scroll: number; text: string };
};

type Props = {
  path: string;
  register: (handle: EditorHandle | null) => void;
  onSaveState: (s: SaveState, message?: string) => void;
  onRename: (newTitle: string) => void;
  /** A short message for the status bar. */
  onNotice: (message: string) => void;
  /** Opens a [[wikilink]] target by name, creating the note if there is none. */
  onOpenWikilink: (target: string) => void;
  /** Every note path, for [[ suggestions. */
  notes: string[];
  /** Where the cursor goes once the note is loaded. */
  focus: 'title' | 'body';
  /** How many words the note has, reported as it changes. */
  onWords?: (words: number) => void;
  /**
   * The phone and tablet app (plan M5): the formatting bar sits above the keyboard,
   * saves follow typing after 400 ms, and the note is renamed from its title after
   * 3 seconds without title edits or when the note closes (plan C4), never per keystroke.
   */
  phone?: boolean;
  /**
   * With `phone`: the note renames itself (in line with its saves, so no save can
   * land on the old name) and reports the new path here; `onRename` is not used.
   */
  onRenamed?: (to: string, from: string) => void;
};


/**
 * Loads a note from disk, then hands it to the editor. The parent remounts this
 * when a different note is opened; a rename only changes `path`, so the editor,
 * cursor and undo history stay as they are.
 */
export function NoteEditor(props: Props) {
  const [initial, setInitial] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    vault.read(props.path).then(
      (text) => live && setInitial(text),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (error) revealWindow();
  }, [error]);

  if (error) return <div className="empty">Could not open this note: {error}</div>;
  if (initial === null) return <div className="empty" />;
  return <LoadedEditor {...props} initial={initial} />;
}

const SAVE_DELAY_MS = 300;
/** The phone's autosave delay (plan M5). */
const PHONE_SAVE_DELAY_MS = 400;
/** A title left alone this long renames the note (plan C4). */
const TITLE_IDLE_MS = 3000;

/** Text on screen and text on disk both changed, in the same place. */
type Clash = { theirs: string };

function LoadedEditor({
  path,
  initial,
  register,
  onSaveState,
  onRename,
  onNotice,
  onOpenWikilink,
  notes,
  focus,
  onWords,
  phone,
  onRenamed,
}: Props & { initial: string }) {
  // The file's text as the app last read or wrote it. Saves only go ahead while
  // the file still holds exactly this, so an agent's edit is never overwritten.
  const disk = useRef(initial);
  // What the editor would save for `disk`. Comparing against this (and not against
  // the file's own text) means opening a note never rewrites it: a file is only
  // written once somebody has typed in it.
  const clean = useRef<string | null>(null);
  // Keep Windows line endings if the note has them.
  const crlf = initial.includes('\r\n');
  const toDisk = (md: string) => (crlf ? md.replace(/\r?\n/g, '\r\n') : md);

  const timer = useRef<number | undefined>(undefined);
  const titleRef = useRef<HTMLInputElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [title, setTitle] = useState(titleOf(path));
  const [linkOpen, setLinkOpen] = useState(false);
  const [clash, setClash] = useState<Clash | null>(null);
  const clashRef = useRef<Clash | null>(null);
  clashRef.current = clash;
  // Saves always go to the note's current path, even after a rename.
  const pathRef = useRef(path);
  pathRef.current = path;
  // Saves and reloads run one at a time, in order, so a reload never mistakes the
  // app's own save for somebody else's change.
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const enqueue = <T,>(job: () => Promise<T>): Promise<T> => {
    const run = queue.current.then(job, job);
    queue.current = run.catch(() => undefined);
    return run;
  };

  useEffect(() => {
    if (document.activeElement !== titleRef.current) setTitle(titleOf(path));
  }, [path]);

  // Moving a note into another folder rewrites its links to pictures and files
  // on disk; read it again so the note on screen has them too.
  const firstPath = useRef(path);
  const reloadQuietly = useRef<() => Promise<void>>(async () => {});
  useEffect(() => {
    if (path !== firstPath.current) void reloadQuietly.current();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path]);

  // Paste and drop handlers are set once, so they reach the latest code through this.
  const attachRef = useRef<(files: File[], at?: number) => void>(() => {});
  const pasteRef = useRef<() => void>(() => {});
  const fileInput = useRef<HTMLInputElement>(null);

  const editor = useEditor({
    extensions: noteExtensions(undefined, () => pathRef.current),
    content: initial,
    // Focused in the mount effect below, without scrolling, so the title stays in view.
    autofocus: false,
    editorProps: {
      attributes: { class: 'prose', spellcheck: 'true' },
      scrollMargin: { top: 24, bottom: 48, left: 0, right: 0 },
      // Ctrl+click on a link opens it (a [[wikilink]] opens that note); a plain click just places the cursor.
      handleClick: (view, pos, event) => {
        if (!(event.ctrlKey || event.metaKey)) return false;
        const wiki = wikilinkAt(view.state.doc, pos);
        if (wiki) {
          onOpenWikilink(wiki);
          return true;
        }
        const mark = view.state.doc.resolve(pos).marks().find((m) => m.type.name === 'link');
        const href = mark?.attrs.href as string | undefined;
        if (!href) return false;
        void openLink(href);
        return true;
      },
      // A pasted screenshot, picture or file is copied into the notes folder and
      // shown in the note. A web address pasted on an empty line becomes a link card.
      handlePaste: (view, event) => {
        const data = event.clipboardData;
        const files = filesOf(data);
        // Word and Excel put a picture of the copied text next to the text itself;
        // the text is what was meant. "Copy image" in a browser comes with no text.
        if (files.length && !htmlHasText(data?.getData('text/html') ?? '')) {
          event.preventDefault();
          attachRef.current(files);
          return true;
        }
        // Nothing came with the paste but a picture the window was not handed (some
        // systems do that with screenshots): ask the app for the clipboard's picture.
        if (data && !files.length && !data.types.some((t) => t === 'text/plain' || t === 'text/html')) {
          event.preventDefault();
          pasteRef.current();
          return true;
        }
        return pasteLinkCard(view, data?.getData('text/plain') ?? '');
      },
      handleDrop: (view, event, _slice, moved) => {
        if (moved) return false;
        const files = filesOf(event.dataTransfer);
        if (!files.length) return false;
        event.preventDefault();
        const at = view.posAtCoords({ left: event.clientX, top: event.clientY });
        attachRef.current(files, at ? blockBoundary(view, at.pos) : undefined);
        return true;
      },
    },
    onUpdate: () => {
      onSaveState('saving');
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => void flush(), phone ? PHONE_SAVE_DELAY_MS : SAVE_DELAY_MS);
    },
  });

  // The word count in the status bar, worked out a moment after typing stops.
  useEffect(() => {
    if (!editor || !onWords) return;
    let t: number | undefined;
    const count = () => {
      if (!editor.isDestroyed) onWords(countWords(editor.state.doc.textBetween(0, editor.state.doc.content.size, ' ', ' ')));
    };
    const later = ({ transaction }: { transaction: { docChanged: boolean } }) => {
      if (!transaction.docChanged) return;
      window.clearTimeout(t);
      t = window.setTimeout(count, 250);
    };
    count();
    editor.on('transaction', later);
    return () => {
      window.clearTimeout(t);
      editor.off('transaction', later);
    };
  }, [editor, onWords]);

  /** Copies files into the notes folder and adds them to the note, at `at` or the cursor. */
  attachRef.current = (files, at) => {
    if (!editor || editor.isDestroyed) return;
    const big = files.reduce((n, f) => n + f.size, 0) > 8 * 1024 * 1024;
    if (big) onNotice(files.length === 1 ? `Adding "${files[0].name}"…` : `Adding ${files.length} files…`);
    mark(`pictures: saving ${files.length} (${files.map((f) => `${f.name} ${f.size} B`).join(', ')})`);
    const notice = (m: string) => {
      mark(`pictures: ${m}`);
      onNotice(m);
    };
    void saveFiles(files, parentOf(pathRef.current), notice).then((content) => {
      mark(`pictures: saved ${content.length}`);
      insertCards(content, at);
      if (big && content.length) onNotice(files.length === 1 ? `Added "${files[0].name}".` : `Added ${content.length} files.`);
    });
  };

  pasteRef.current = () => {
    void vault.pasteImage(screenshotName()).then(
      (rel) => rel && insertCards([cardFor(rel, parentOf(pathRef.current))]),
      (e) => onNotice(`Could not paste the picture: ${String(e)}`),
    );
  };

  const insertCards = (content: CardContent[], at?: number) => {
    if (!content.length || !editor || editor.isDestroyed) return;
    const chain = editor.chain().focus();
    (at == null ? chain.insertContent(content) : chain.insertContentAt(at, content)).run();
    // Put the cursor on the line after the last card (adding one if needed), so
    // typing or pasting next does not replace the card.
    const end = editor.state.selection.to;
    const next = editor.state.doc.nodeAt(end);
    if (!next?.isTextblock) editor.commands.insertContentAt(end, { type: 'paragraph' });
    editor.chain().setTextSelection(end + 1).scrollIntoView().run();
  };

  const cleanText = () => (clean.current ??= editor ? getMarkdown(editor) : initial);

  /** Puts a version of the note in the editor, keeping the cursor where it can. */
  const show = (text: string) => {
    if (!editor || editor.isDestroyed) return;
    replaceDocument(editor, parseMarkdown(editor, text));
  };

  /**
   * The file on disk now holds `theirs`. With nothing unsaved on screen the note
   * simply shows it. With unsaved edits, both are merged when they changed
   * different paragraphs; otherwise the person is asked which to keep.
   */
  const takeIn = (theirs: string, quiet = false) => {
    if (!editor || editor.isDestroyed || theirs === disk.current) return;
    const theirsMd = markdownOf(editor, parseMarkdown(editor, theirs));
    const mine = getMarkdown(editor);
    const base = cleanText();
    if (mine === base || mine === theirsMd) {
      disk.current = theirs;
      clean.current = theirsMd;
      setClash(null);
      if (mine !== theirsMd) {
        show(theirs);
        if (!quiet) onNotice(`"${titleOf(pathRef.current)}" was changed outside the app and has been reloaded.`);
      }
      onSaveState('saved');
      return;
    }
    const merged = merge3(base, mine, theirsMd);
    if (merged !== null) {
      disk.current = theirs;
      clean.current = theirsMd;
      setClash(null);
      show(merged);
      onNotice(`"${titleOf(pathRef.current)}" was changed outside the app. Those changes were merged with yours.`);
      // The screen now differs from the file, so this saves the merged note.
      void flush();
      return;
    }
    setClash({ theirs });
    onSaveState('error', 'Changed outside the app while you were typing');
  };

  // Reads the editor at call time, so the timer and unmount always save the latest text.
  // `closing` is set when the note is being closed, so nothing can wait for a choice.
  const flush = (closing = false): Promise<void> => {
    window.clearTimeout(timer.current);
    const md = editor && !editor.isDestroyed ? getMarkdown(editor) : null;
    return enqueue(() => save(md, closing));
  };

  const save = async (md: string | null, closing: boolean) => {
    if (md === null) return;
    const clashing = clashRef.current;
    if (clashing) {
      // Nobody picked a version and the note is being closed: keep both.
      if (closing) await keepBoth(md, clashing);
      return;
    }
    if (md === cleanText()) {
      onSaveState('saved');
      return;
    }
    try {
      const out = toDisk(md);
      const res = await vault.write(pathRef.current, out, disk.current);
      if (res.status === 'conflict') {
        takeIn(res.disk);
        return;
      }
      disk.current = out;
      clean.current = md;
      onSaveState('saved');
    } catch (e) {
      onSaveState('error', String(e));
    }
  };

  /** `quiet`: the app itself changed the file (fixing links after a move), so say nothing. */
  const reload = (quiet = false) =>
    enqueue(async () => {
      let text: string;
      try {
        text = await vault.read(pathRef.current);
      } catch {
        return; // Moved or deleted: the app deals with that from the folder listing.
      }
      takeIn(text, quiet);
    });

  /** Saves the text on screen as a new note next to this one, then shows the version on disk. */
  const keepBoth = async (md: string, c: Clash) => {
    try {
      const copy = await vault.createNote(parentOf(pathRef.current), `${titleOf(pathRef.current)} (my edits)`);
      await vault.write(copy, toDisk(md));
      onNotice(`"${titleOf(pathRef.current)}" was changed outside the app too. Your version is saved as "${titleOf(copy)}".`);
    } catch (e) {
      onSaveState('error', String(e));
      return;
    }
    await useTheirs(c, false);
  };

  const useTheirs = async (c: Clash, trashMine: boolean) => {
    if (trashMine && editor && !editor.isDestroyed) {
      try {
        await vault.trashCopy(pathRef.current, toDisk(getMarkdown(editor)));
      } catch (e) {
        onSaveState('error', String(e));
        return;
      }
    }
    disk.current = c.theirs;
    clean.current = editor ? markdownOf(editor, parseMarkdown(editor, c.theirs)) : c.theirs;
    setClash(null);
    show(c.theirs);
    onSaveState('saved');
  };

  const keepMine = (c: Clash) =>
    enqueue(async () => {
      try {
        await vault.trashCopy(pathRef.current, c.theirs);
      } catch (e) {
        onSaveState('error', String(e));
        return;
      }
      disk.current = c.theirs;
      clean.current = editor ? markdownOf(editor, parseMarkdown(editor, c.theirs)) : c.theirs;
      setClash(null);
      clashRef.current = null;
    }).then(() => flush());

  const handle = useRef<EditorHandle>({
    flush: async () => {},
    close: async () => {},
    dirty: () => false,
    reload: async () => {},
    focusTitle: () => {},
    state: () => ({ cursor: -1, chars: -1, scroll: -1, text: '' }),
  });
  handle.current.flush = () => flush();
  handle.current.close = async () => {
    // A title still being typed is the note's name from now on (plan C4).
    if (phone) await commitTitle();
    await flush(true);
  };
  handle.current.reload = reload;
  reloadQuietly.current = () => reload(true);
  handle.current.focusTitle = () => {
    titleRef.current?.focus();
    titleRef.current?.select();
  };
  handle.current.state = () => {
    const ed = editor && !editor.isDestroyed ? editor : null;
    const scroller = scrollRef.current;
    return {
      cursor: ed?.state.selection.from ?? -1,
      chars: ed?.state.doc.content.size ?? -1,
      scroll: scroller ? Math.round(scroller.scrollTop) : -1,
      text: ed ? ed.state.doc.textBetween(0, ed.state.doc.content.size, '\n', ' ').slice(0, 200) : '',
    };
  };
  handle.current.dirty = () => !!clashRef.current || (!!editor && !editor.isDestroyed && getMarkdown(editor) !== cleanText());

  useEffect(() => {
    const h: EditorHandle = {
      flush: () => handle.current.flush(),
      close: () => handle.current.close(),
      dirty: () => handle.current.dirty(),
      reload: (quiet) => handle.current.reload(quiet),
      focusTitle: () => handle.current.focusTitle(),
      state: () => handle.current.state(),
    };
    if (editor) clean.current = getMarkdown(editor);
    register(h);
    onSaveState('saved');
    revealWindow();
    if (phone) {
      // On the phone a note opens to be read: no keyboard and no jump until a tap
      // puts the cursor somewhere (Rohit's recording, Dec 2026). A brand-new note
      // starts in an empty title, its name showing as the placeholder, so typing
      // names it without Android's selection handles and Cut/Copy/Paste bar; left
      // empty, the note keeps that name.
      if (focus === 'title') {
        setTitle('');
        titleRef.current?.focus();
      }
    }
    // A brand-new note starts with its title selected so it can be named straight away.
    else if (focus === 'title') titleRef.current?.select();
    // A note that opens with a picture or card: start on a line of text instead, so
    // the first keystroke or paste does not replace it.
    else if (editor?.state.doc.firstChild?.isTextblock === false) editor.commands.focus('end', { scrollIntoView: false });
    else editor?.commands.focus('start', { scrollIntoView: false });
    return () => {
      register(null);
      void handle.current.close();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editor]);

  // The title as typed, for the timer and for closing (they run outside a render).
  const titleNow = useRef(title);
  titleNow.current = title;
  const titleTimer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(titleTimer.current), []);

  /** Renames the note to its title if that changed. Resolves once the rename is done. */
  const commitTitle = (): Promise<void> => {
    window.clearTimeout(titleTimer.current);
    const t = titleNow.current.trim();
    if (!t || t === titleOf(pathRef.current)) {
      if (document.activeElement !== titleRef.current) setTitle(titleOf(pathRef.current));
      return Promise.resolve();
    }
    if (!onRenamed) {
      onRename(t);
      return Promise.resolve();
    }
    // In line with the saves: the text on screen is written first, under the old
    // name, then the file is renamed, and later saves go to the new name.
    void flush();
    return enqueue(async () => {
      if (t === titleOf(pathRef.current)) return;
      try {
        const from = pathRef.current;
        const to = await vault.rename(from, t);
        pathRef.current = to;
        onRenamed(to, from);
      } catch (e) {
        onNotice(`Couldn't rename the note: ${String(e)}`);
        if (document.activeElement !== titleRef.current) setTitle(titleOf(pathRef.current));
      }
    });
  };

  return (
    <div className="editor">
      {editor && <Toolbar editor={editor} linkOpen={linkOpen} setLinkOpen={setLinkOpen} onAttach={() => fileInput.current?.click()} compact={phone} />}
      <input
        ref={fileInput}
        type="file"
        multiple
        // The phone's picture button opens the picker on pictures.
        accept={phone ? 'image/*' : undefined}
        hidden
        onChange={(e) => {
          const files = Array.from(e.target.files ?? []);
          mark(`pictures: the picker gave ${files.length}`);
          e.target.value = '';
          if (files.length) attachRef.current(files);
        }}
      />
      {clash && (
        <div className="clash" role="alert">
          <p>
            This note was also changed outside the app, probably by an agent, in the same place you were typing.
            Which version do you want?
          </p>
          <div className="clash-actions">
            <button onClick={() => void keepMine(clash)} title="Save what you see. The other version goes to the Trash.">
              Keep mine
            </button>
            <button onClick={() => void enqueue(() => useTheirs(clash, true))} title="Show the version on disk. Yours goes to the Trash.">
              Use theirs
            </button>
            <button
              onClick={() => editor && void enqueue(() => keepBoth(getMarkdown(editor), clash))}
              title="Show the version on disk and save yours as a separate note."
            >
              Keep both
            </button>
          </div>
        </div>
      )}
      {/* Only the note scrolls; the toolbar stays put above it. */}
      <div className="editor-scroll" ref={scrollRef}>
        <input
          ref={titleRef}
          className="title"
          value={title}
          placeholder={phone ? titleOf(path) : undefined}
          aria-label="Note title"
          onChange={(e) => {
            setTitle(e.target.value);
            if (phone) {
              window.clearTimeout(titleTimer.current);
              titleTimer.current = window.setTimeout(() => void commitTitle(), TITLE_IDLE_MS);
            }
          }}
          onBlur={() => void commitTitle()}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === 'ArrowDown') {
              e.preventDefault();
              // Focus synchronously so the very next keystroke lands in the body.
              editor?.commands.setTextSelection(1);
              editor?.view.focus();
            } else if (e.key === 'Escape') {
              setTitle(titleOf(path));
              editor?.view.focus();
            }
          }}
        />
        <EditorContent editor={editor} className="body" />
      </div>
      {editor && !linkOpen && <LinkBubble editor={editor} onEdit={() => setLinkOpen(true)} />}
      {editor && <WikilinkMenu editor={editor} notes={notes} current={path} />}
    </div>
  );
}

/**
 * A web address pasted on an empty line of its own becomes a link card.
 * Returns false to let anything else paste as usual.
 */
function pasteLinkCard(view: EditorView, text: string): boolean {
  const url = text.trim();
  if (!/^https?:\/\/\S+$/i.test(url) || url.length > 2000) return false;
  const { state } = view;
  const { $from, empty } = state.selection;
  if (!empty || $from.depth !== 1 || $from.parent.type.name !== 'paragraph' || $from.parent.content.size > 0) return false;
  const card = state.schema.nodes.linkCard?.create({ href: url });
  if (!card) return false;
  const tr = state.tr.replaceWith($from.before(), $from.after(), [card, state.schema.nodes.paragraph.create()]);
  view.dispatch(tr.scrollIntoView());
  return true;
}

function htmlHasText(html: string): boolean {
  if (!html) return false;
  return !!new DOMParser().parseFromString(html, 'text/html').body.textContent?.trim();
}

/** Where dropped files go: between blocks, never in the middle of a sentence. */
function blockBoundary(view: EditorView, pos: number): number {
  const $p = view.state.doc.resolve(pos);
  if ($p.depth === 0) return pos;
  return $p.parentOffset === 0 ? $p.before(1) : $p.after(1);
}

