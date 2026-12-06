/**
 * Pictures, screenshots, videos, files and link cards in notes.
 *
 * Everything stays ordinary Markdown in the `.md` file:
 *
 *   ![Screenshot|480](<../Attachments/2026-12/Screenshot 2026-12-01 093412.png>)   a picture, 480 px wide
 *   ![Recording](../Attachments/2026-12/demo.mp4)                                    a video (or audio) player
 *   [Pricing deck.pdf](<../Attachments/2026-12/Pricing deck.pdf>)                     a file card
 *   https://www.youtube.com/watch?v=…                                                 a link card
 *
 * Each of these is turned into a card only when it is a paragraph of its own;
 * inside a sentence it stays as it was. A card that was not changed is written
 * back exactly as it was read, so opening a note never rewrites it.
 *
 * Files live in `Attachments/<year>-<month>/` (see src-tauri/src/attachments.rs).
 */
import { mark } from './android';
import { Node, mergeAttributes, type Editor } from '@tiptap/core';
import type MarkdownIt from 'markdown-it';
import type { Node as PMNode } from '@tiptap/pm/model';
import { vault, parentOf, isExternal, linkTo, openLink, type Found } from './vault';
import { linkCardsOn } from './platform';

type Token = ReturnType<MarkdownIt['parse']>[number];
type StateCore = Parameters<Parameters<MarkdownIt['core']['ruler']['push']>[1]>[0];
type SerializerState = { write(content?: string): void; closeBlock(node: PMNode): void };

const IMAGE = /\.(png|jpe?g|gif|webp|bmp|svg|avif|ico)$/i;
const VIDEO = /\.(mp4|webm|mov|m4v|ogv)$/i;
const AUDIO = /\.(mp3|m4a|wav|ogg|oga|flac|aac|opus)$/i;

export type MediaKind = 'image' | 'video' | 'audio' | 'file';

export function kindOf(name: string): MediaKind {
  const n = name.split(/[?#]/)[0];
  if (IMAGE.test(n)) return 'image';
  if (VIDEO.test(n)) return 'video';
  if (AUDIO.test(n)) return 'audio';
  return 'file';
}

/** The YouTube video a link points to, if any. */
export function youtubeId(href: string): string | null {
  try {
    const u = new URL(href);
    const host = u.hostname.replace(/^(www|m|music)\./, '');
    if (host === 'youtu.be') return u.pathname.slice(1).split('/')[0] || null;
    if (host === 'youtube.com' || host === 'youtube-nocookie.com') {
      if (u.pathname === '/watch') return u.searchParams.get('v');
      const m = /^\/(shorts|embed|live)\/([^/?]+)/.exec(u.pathname);
      return m ? m[2] : null;
    }
  } catch {
    /* not a URL */
  }
  return null;
}

/** The Instagram post or reel a link points to, if any ("p" for photos and posts, "reel" for reels and IGTV). */
export function instagramPost(href: string): { kind: 'p' | 'reel'; code: string } | null {
  try {
    const u = new URL(href);
    if (!/^https?:$/.test(u.protocol)) return null;
    const host = u.hostname.toLowerCase().replace(/^(www|m)\./, '');
    if (host !== 'instagram.com' && host !== 'instagr.am') return null;
    // "/p/CODE/", "/reel/CODE/", "/reels/CODE/", "/tv/CODE/", also after a user name ("/name/p/CODE/").
    const m = /^\/(?:[A-Za-z0-9._]+\/)?(p|reels?|tv)\/([A-Za-z0-9_-]{5,40})\/?(?:embed\/?(?:captioned\/?)?)?$/.exec(u.pathname);
    if (!m) return null;
    return { kind: m[1] === 'p' ? 'p' : 'reel', code: m[2] };
  } catch {
    return null;
  }
}

/** A video or post that can play inside the note, only once it is clicked. */
export type Player = { service: 'YouTube' | 'Instagram'; src: string; name: string; portrait: boolean };

export function playerFor(href: string): Player | null {
  const yt = youtubeId(href);
  if (yt) {
    return {
      service: 'YouTube',
      src: `https://www.youtube-nocookie.com/embed/${encodeURIComponent(yt)}?autoplay=1&rel=0`,
      name: 'YouTube video',
      portrait: false,
    };
  }
  const ig = instagramPost(href);
  if (ig) {
    return {
      service: 'Instagram',
      src: `https://www.instagram.com/${ig.kind}/${encodeURIComponent(ig.code)}/embed/`,
      name: ig.kind === 'reel' ? 'Instagram reel' : 'Instagram post',
      portrait: true,
    };
  }
  return null;
}

/** Puts `text` on the clipboard; false when the system said no. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // Older Android WebViews: the classic way, from a hidden text box.
    const box = document.createElement('textarea');
    box.value = text;
    box.setAttribute('readonly', '');
    box.style.cssText = 'position:fixed;top:0;left:0;opacity:0;pointer-events:none';
    document.body.append(box);
    box.select();
    let ok = false;
    try {
      ok = document.execCommand('copy');
    } catch {
      ok = false;
    }
    box.remove();
    return ok;
  }
}

// Link cards fetch the page they point to from the app, never from the window.

const ready = new WeakSet<MarkdownIt>();

/** A Markdown link target exactly as written, from the raw source of an image or link line. */
function writtenTarget(raw: string): string | null {
  const m = /\]\((<[^>\n]*>|[^\s)]+)(?:\s+"[^"]*")?\)\s*$/.exec(raw.trim());
  return m ? m[1] : null;
}

function cards(md: MarkdownIt) {
  if (ready.has(md)) return;
  ready.add(md);
  md.core.ruler.after('linkify', 'shadow_media', (state: StateCore) => {
    const lines = state.src.split('\n');
    const tokens = state.tokens;
    const out: Token[] = [];
    for (let i = 0; i < tokens.length; i++) {
      const open = tokens[i];
      const inline = tokens[i + 1];
      const close = tokens[i + 2];
      if (open.type !== 'paragraph_open' || open.level !== 0 || open.hidden || inline?.type !== 'inline' || close?.type !== 'paragraph_close' || !open.map) {
        out.push(open);
        continue;
      }
      const raw = lines.slice(open.map[0], open.map[1]).join('\n').trim();
      const kids = (inline.children ?? []).filter((k) => !(k.type === 'text' && !k.content.trim()));
      let card: Token | null = null;
      if (kids.length === 1 && kids[0].type === 'image') {
        const src = writtenTarget(raw) ?? kids[0].attrGet('src') ?? '';
        if (!isExternal(src)) {
          card = new state.Token('shadow_media', 'figure', 0);
          const alt = kids[0].content;
          const m = /^(.*)\|(\d{2,4})$/.exec(alt);
          card.meta = { src, alt: m ? m[1] : alt, width: m ? Number(m[2]) : null, raw };
        }
      } else if (kids.length === 3 && kids[0].type === 'link_open' && kids[1].type === 'text' && kids[2].type === 'link_close') {
        const href = kids[0].attrGet('href') ?? '';
        const text = kids[1].content;
        const bare = kids[0].markup === 'linkify' || kids[0].markup === 'autolink' || text === href;
        if (/^https?:\/\//i.test(href) && bare && raw === (kids[0].markup === 'autolink' ? `<${text}>` : text)) {
          card = new state.Token('shadow_card', 'div', 0);
          card.meta = { href, raw };
        } else {
          const target = writtenTarget(raw) ?? href;
          if (!isExternal(target) && !/\.md$/i.test(target.replace(/>$/, '')) && /\.[a-z0-9]{1,8}>?$/i.test(target)) {
            card = new state.Token('shadow_file', 'div', 0);
            card.meta = { href: target, name: text, raw };
          }
        }
      }
      if (!card) {
        out.push(open);
        continue;
      }
      card.block = true;
      card.map = open.map;
      out.push(card);
      i += 2;
    }
    state.tokens = out;
  });
  const esc = md.utils.escapeHtml;
  md.renderer.rules.shadow_media = (t, i) => {
    const m = t[i].meta;
    return `<figure data-media="" data-src="${esc(m.src)}" data-alt="${esc(m.alt)}"${m.width ? ` data-width="${m.width}"` : ''} data-raw="${esc(m.raw)}"></figure>`;
  };
  md.renderer.rules.shadow_file = (t, i) => {
    const m = t[i].meta;
    return `<div data-file="" data-href="${esc(m.href)}" data-name="${esc(m.name)}" data-raw="${esc(m.raw)}"></div>`;
  };
  md.renderer.rules.shadow_card = (t, i) => {
    const m = t[i].meta;
    return `<div data-card="" data-href="${esc(m.href)}" data-raw="${esc(m.raw)}"></div>`;
  };
}

/** The note an editor is showing, for working out where its links point. */
function notePath(editor: Editor): string {
  return (editor.storage as unknown as { media?: { notePath?: () => string } }).media?.notePath?.() ?? '';
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(bytes < 10 * 1024 * 1024 ? 1 : 0)} MB`;
}

const nameOf = (target: string) => {
  const t = target.replace(/^<|>$/g, '');
  try {
    return decodeURIComponent(t.split('/').pop() ?? t);
  } catch {
    return t.split('/').pop() ?? t;
  }
};

/** Shows a picture full size over the window. Click or Esc closes it, and the cursor goes back to the note. */
function lightbox(src: string, alt: string, editor: Editor) {
  const over = el('div', 'lightbox');
  over.setAttribute('role', 'dialog');
  over.setAttribute('aria-label', alt || 'Picture');
  const img = el('img');
  img.src = src;
  img.alt = alt;
  over.append(img);
  const close = () => {
    over.remove();
    window.removeEventListener('keydown', onKey, true);
    if (!editor.isDestroyed) editor.view.focus();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  };
  over.addEventListener('mousedown', (e) => e.preventDefault());
  over.addEventListener('click', close);
  window.addEventListener('keydown', onKey, true);
  document.body.append(over);
}

// Lucide icons (ISC licence), drawn without React so the cards work anywhere.
const ICONS = {
  expand:
    '<polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" x2="14" y1="3" y2="10"/><line x1="3" x2="10" y1="21" y2="14"/>',
  remove:
    '<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/>',
  external: '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
  folder:
    '<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>',
  close: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  copy: '<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
} as const;

function svg(icon: keyof typeof ICONS): string {
  return `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[icon]}</svg>`;
}

function iconButton(icon: keyof typeof ICONS, label: string, onClick: () => void): HTMLButtonElement {
  const b = el('button', 'card-btn');
  b.type = 'button';
  b.title = label;
  b.setAttribute('aria-label', label);
  b.innerHTML = svg(icon);
  // Keep the note's selection; the button acts on click alone.
  b.addEventListener('mousedown', (e) => {
    e.preventDefault();
    e.stopPropagation();
  });
  b.addEventListener('click', (e) => {
    e.preventDefault();
    e.stopPropagation();
    onClick();
  });
  return b;
}

/** Buttons shown on a card when it is hovered or selected. */
function actionBar(...buttons: HTMLButtonElement[]): HTMLDivElement {
  const bar = el('div', 'card-actions');
  bar.append(...buttons);
  return bar;
}

type GetPos = (() => number | undefined) | boolean;

/** Takes a card out of the note. The file itself stays in Attachments. */
function removeCard(editor: Editor, getPos: GetPos) {
  const pos = typeof getPos === 'function' ? getPos() : undefined;
  const node = pos == null ? null : editor.state.doc.nodeAt(pos);
  if (pos == null || !node) return;
  editor.chain().focus().deleteRange({ from: pos, to: pos + node.nodeSize }).run();
}

/** Selects a card, so Delete or Backspace removes it and arrows move past it. */
function selectCard(editor: Editor, getPos: GetPos) {
  const pos = typeof getPos === 'function' ? getPos() : undefined;
  if (pos != null) editor.chain().focus().setNodeSelection(pos).run();
}

/** True for events the card handles itself (its buttons, players and viewers). */
const ownEvent = (e: Event) => {
  const t = e.target as HTMLElement | null;
  return !!t?.closest?.('.card-actions, .card-own, video, audio, iframe');
};

/** A picture, video or audio file, shown from the notes folder. */
export const Media = Node.create<{ notePath: () => string }>({
  name: 'media',
  group: 'block',
  atom: true,
  draggable: true,
  selectable: true,

  addAttributes() {
    return {
      src: { default: '', parseHTML: (e: HTMLElement) => e.getAttribute('data-src') ?? '' },
      alt: { default: '', parseHTML: (e: HTMLElement) => e.getAttribute('data-alt') ?? '' },
      width: {
        default: null,
        parseHTML: (e: HTMLElement) => {
          const w = Number(e.getAttribute('data-width'));
          return w > 0 ? w : null;
        },
      },
      // The line as it was in the file; written back unchanged until the card changes.
      raw: { default: null, parseHTML: (e: HTMLElement) => e.getAttribute('data-raw') },
    };
  },

  addOptions() {
    return { notePath: () => '' };
  },

  addStorage() {
    return {
      // Read when a card is drawn, so it is right after the note is renamed or moved.
      notePath: this.options.notePath,
      markdown: {
        serialize(state: SerializerState, node: PMNode) {
          const { src, alt, width, raw } = node.attrs as { src: string; alt: string; width: number | null; raw: string | null };
          const label = String(alt).replace(/[[\]\n|]/g, ' ').trim();
          state.write(raw ?? `![${label}${width ? `|${width}` : ''}](${src})`);
          state.closeBlock(node);
        },
        parse: { setup: cards },
      },
    };
  },

  parseHTML() {
    return [{ tag: 'figure[data-media]' }];
  },

  renderHTML({ node }) {
    const a = node.attrs;
    return ['figure', mergeAttributes({ 'data-media': '', 'data-src': a.src, 'data-alt': a.alt, 'data-width': a.width ?? undefined, 'data-raw': a.raw ?? undefined })];
  },

  renderText({ node }) {
    return (node.attrs.raw as string | null) ?? `![${node.attrs.alt}](${node.attrs.src})`;
  },

  addNodeView() {
    return ({ editor, node, getPos }) => {
      let current = node;
      const dom = el('figure', 'media');
      dom.contentEditable = 'false';
      const kind = kindOf(nameOf(node.attrs.src as string));
      dom.classList.add(kind);
      const box = el('div', 'media-box');
      dom.append(box);
      let shown: HTMLImageElement | HTMLMediaElement | null = null;
      const remove = iconButton('remove', 'Remove from note', () => removeCard(editor, getPos));

      const applyWidth = () => {
        const w = current.attrs.width as number | null;
        box.style.width = kind === 'image' && w ? `${w}px` : '';
      };

      const missing = () => {
        box.replaceChildren(el('div', 'media-missing', `Not found: ${nameOf(current.attrs.src as string)}`), actionBar(remove));
      };

      mark(`media: finding ${String(current.attrs.src)} for ${notePath(editor)}`);
      void vault.findAttachment(notePath(editor), current.attrs.src as string).then(
        (found: Found | null) => {
          mark(`media: found ${found ? found.rel : 'nothing'}`);
          if (!found) return missing();
          const url = vault.fileUrl(found);
          if (kind === 'video' || kind === 'audio') {
            const m = el(kind === 'video' ? 'video' : 'audio', 'media-player');
            m.controls = true;
            m.preload = 'metadata';
            m.src = url;
            shown = m;
            box.replaceChildren(m, actionBar(remove));
            return;
          }
          const img = el('img', 'media-img');
          img.src = url;
          img.alt = current.attrs.alt as string;
          img.draggable = false;
          img.addEventListener('error', () => {
            mark(`media: ${url} did not load`);
            missing();
          });
          img.addEventListener('load', () => mark(`media: ${url} loaded`));
          // One click selects the picture (Delete removes it); a double click shows it full size.
          img.addEventListener('dblclick', () => lightbox(url, img.alt, editor));
          shown = img;
          const handle = el('span', 'media-resize card-own');
          handle.title = 'Drag to resize';
          handle.addEventListener('pointerdown', (e) => {
            e.preventDefault();
            e.stopPropagation();
            handle.setPointerCapture(e.pointerId);
            const startX = e.clientX;
            const startW = box.getBoundingClientRect().width;
            const max = (dom.parentElement?.getBoundingClientRect().width ?? 2000) || 2000;
            const move = (ev: PointerEvent) => {
              box.style.width = `${Math.max(80, Math.min(max, startW + ev.clientX - startX))}px`;
            };
            const up = () => {
              handle.removeEventListener('pointermove', move);
              handle.removeEventListener('pointerup', up);
              const width = Math.round(box.getBoundingClientRect().width);
              const pos = typeof getPos === 'function' ? getPos() : undefined;
              if (pos == null || width === current.attrs.width) return;
              editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, { ...current.attrs, width, raw: null }));
            };
            handle.addEventListener('pointermove', move);
            handle.addEventListener('pointerup', up);
          });
          box.replaceChildren(img, handle, actionBar(iconButton('expand', 'View full size', () => lightbox(url, img.alt, editor)), remove));
          applyWidth();
        },
        (e) => {
          mark(`media: finding failed: ${String(e)}`);
          missing();
        },
      );
      applyWidth();

      // A player takes its own clicks, so clicking around it is how a video is selected.
      dom.addEventListener('mousedown', (e) => {
        if (e.target === dom || e.target === box) {
          e.preventDefault();
          selectCard(editor, getPos);
        }
      });

      return {
        dom,
        update(next) {
          if (next.type.name !== 'media' || next.attrs.src !== current.attrs.src) return false;
          current = next;
          applyWidth();
          if (shown instanceof HTMLImageElement) shown.alt = next.attrs.alt as string;
          return true;
        },
        stopEvent: ownEvent,
        ignoreMutation: () => true,
      };
    };
  },
});

/** A file (PDF, document, archive…) kept in the notes folder, shown as a card. */
export const FileCard = Node.create({
  name: 'fileCard',
  group: 'block',
  atom: true,
  draggable: true,
  selectable: true,

  addAttributes() {
    return {
      href: { default: '', parseHTML: (e: HTMLElement) => e.getAttribute('data-href') ?? '' },
      name: { default: '', parseHTML: (e: HTMLElement) => e.getAttribute('data-name') ?? '' },
      raw: { default: null, parseHTML: (e: HTMLElement) => e.getAttribute('data-raw') },
    };
  },

  addStorage() {
    return {
      markdown: {
        serialize(state: SerializerState, node: PMNode) {
          const { href, name, raw } = node.attrs as { href: string; name: string; raw: string | null };
          state.write(raw ?? `[${String(name).replace(/[[\]\n]/g, ' ').trim()}](${href})`);
          state.closeBlock(node);
        },
        parse: {},
      },
    };
  },

  parseHTML() {
    return [{ tag: 'div[data-file]' }];
  },

  renderHTML({ node }) {
    const a = node.attrs;
    return ['div', mergeAttributes({ 'data-file': '', 'data-href': a.href, 'data-name': a.name, 'data-raw': a.raw ?? undefined })];
  },

  renderText({ node }) {
    return (node.attrs.raw as string | null) ?? `[${node.attrs.name}](${node.attrs.href})`;
  },

  addNodeView() {
    return ({ editor, node, getPos }) => {
      const dom = el('div', 'file-card');
      dom.contentEditable = 'false';
      const file = nameOf(node.attrs.href as string);
      const dot = file.lastIndexOf('.');
      const ext = dot > 0 ? file.slice(dot + 1).toUpperCase().slice(0, 4) : 'FILE';
      const pdf = ext === 'PDF';
      const row = el('div', 'file-row');
      const badge = el('span', `file-badge ${ext.toLowerCase()}`, ext);
      const text = el('span', 'file-text');
      const name = el('span', 'file-name', (node.attrs.name as string) || file);
      const meta = el('span', 'file-meta', 'Looking for the file…');
      text.append(name, meta);
      row.append(badge, text);
      dom.append(row);
      let found: Found | null = null;
      let viewer: HTMLIFrameElement | null = null;
      const fail = (e: unknown) => {
        meta.textContent = String(e);
      };
      const openInApp = () => found && void vault.openAttachment(found.rel, false).catch(fail);
      const bar = actionBar(
        iconButton('external', pdf ? 'Open in your PDF app' : 'Open', openInApp),
        iconButton('folder', 'Show in folder', () => found && void vault.openAttachment(found.rel, true).catch(fail)),
        iconButton('remove', 'Remove from note', () => removeCard(editor, getPos)),
      );
      row.append(bar);
      const describe = () => {
        if (!found) return;
        const hint = pdf && found.pdf ? (viewer ? 'click to close' : 'click to read here') : 'click to open';
        meta.textContent = `${ext} · ${size(found.size)} · ${hint}`;
      };
      void vault.findAttachment(notePath(editor), node.attrs.href as string).then(
        (f) => {
          found = f;
          if (f) describe();
          else meta.textContent = 'File not found in the notes folder';
          dom.classList.toggle('missing', !f);
        },
        () => {
          meta.textContent = 'File not found in the notes folder';
          dom.classList.add('missing');
        },
      );
      // A PDF opens right here in the note (with Windows' own PDF viewer); other files in their app.
      // Only a file that really is a PDF: the frame would run a web page saved as ".pdf".
      const toggleViewer = () => {
        if (!found?.pdf) return void openInApp();
        if (viewer) {
          viewer.remove();
          viewer = null;
        } else {
          viewer = el('iframe', 'pdf-view card-own');
          viewer.title = file;
          viewer.src = vault.fileUrl(found);
          dom.append(viewer);
        }
        dom.classList.toggle('open', !!viewer);
        describe();
      };
      row.addEventListener('click', (e) => {
        e.preventDefault();
        if (pdf) toggleViewer();
        else openInApp();
      });
      row.addEventListener('mousedown', (e) => {
        if ((e.target as HTMLElement).closest('.card-actions')) return;
        selectCard(editor, getPos);
      });
      return { dom, ignoreMutation: () => true, stopEvent: (e) => ownEvent(e) || e.type === 'click' || e.type === 'mousedown' };
    };
  },
});

/** A web link on its own line, shown with the page's title and picture. */
export const LinkCard = Node.create({
  name: 'linkCard',
  group: 'block',
  atom: true,
  draggable: true,
  selectable: true,

  addAttributes() {
    return {
      href: { default: '', parseHTML: (e: HTMLElement) => e.getAttribute('data-href') ?? '' },
      raw: { default: null, parseHTML: (e: HTMLElement) => e.getAttribute('data-raw') },
    };
  },

  addStorage() {
    return {
      markdown: {
        serialize(state: SerializerState, node: PMNode) {
          state.write((node.attrs.raw as string | null) ?? (node.attrs.href as string));
          state.closeBlock(node);
        },
        parse: {},
      },
    };
  },

  parseHTML() {
    return [{ tag: 'div[data-card]' }];
  },

  renderHTML({ node }) {
    return ['div', mergeAttributes({ 'data-card': '', 'data-href': node.attrs.href, 'data-raw': node.attrs.raw ?? undefined })];
  },

  renderText({ node }) {
    return node.attrs.href as string;
  },

  addNodeView() {
    return ({ editor, node, getPos }) => {
      const href = node.attrs.href as string;
      const dom = el('div', 'link-card');
      dom.contentEditable = 'false';
      const player = playerFor(href);
      let playing = false;
      let stopMeasure: (() => void) | null = null;

      const openLabel = player ? (player.service === 'YouTube' ? 'Watch on YouTube' : 'Open in Instagram') : 'Open in your browser';
      const copyButton = () => {
        const b = iconButton('copy', 'Copy link', () => {
          void copyText(href).then((ok) => {
            b.innerHTML = svg(ok ? 'check' : 'copy');
            b.title = ok ? 'Copied' : 'Could not copy';
            b.classList.toggle('copied', ok);
            setTimeout(() => {
              b.innerHTML = svg('copy');
              b.title = 'Copy link';
              b.classList.remove('copied');
            }, 1500);
          });
        });
        return b;
      };
      const bar = () =>
        actionBar(
          iconButton('external', openLabel, () => void openLink(href)),
          copyButton(),
          iconButton('remove', 'Remove from note', () => removeCard(editor, getPos)),
        );
      /** The link itself, under a video or post, to read, select or copy. */
      const linkRow = () => {
        const row = el('div', 'card-link card-own');
        const text = el('span', 'card-link-text', href);
        text.title = href;
        const copy = copyButton();
        copy.classList.add('card-link-copy');
        row.append(text, copy);
        return row;
      };
      const title = el('div', 'card-title', player ? player.name : href);
      const site = el('div', 'card-site', hostOf(href));
      const desc = el('div', 'card-desc');

      const stop = () => {
        stopMeasure?.();
        stopMeasure = null;
      };

      // A video or post plays right here, only once it is clicked: YouTube from
      // youtube-nocookie.com, Instagram from its own embed page.
      const play = () => {
        if (!player) return;
        if (navigator.onLine === false) {
          desc.textContent = "You're offline, so this can't play here.";
          return;
        }
        playing = true;
        dom.className = `link-card video playing${player.service === 'Instagram' ? ' instagram portrait' : ''}`;
        dom.removeAttribute('title');
        const frame = el('iframe', `${player.portrait ? 'ig-player' : 'yt-player'} card-own`);
        frame.src = player.src;
        frame.title = title.textContent ?? player.name;
        frame.allow = 'autoplay; encrypted-media; picture-in-picture; fullscreen; clipboard-write';
        frame.allowFullscreen = true;
        frame.referrerPolicy = 'strict-origin-when-cross-origin';
        if (player.service === 'Instagram') {
          // Instagram's embed page says how tall it is; the frame follows it.
          const onMessage = (e: MessageEvent) => {
            if (e.origin !== 'https://www.instagram.com' || e.source !== frame.contentWindow) return;
            const h = instagramHeight(e.data);
            if (h) frame.style.height = `${h}px`;
          };
          window.addEventListener('message', onMessage);
          stopMeasure = () => window.removeEventListener('message', onMessage);
        }
        const foot = el('div', 'yt-foot');
        const close = iconButton('close', 'Close the player', () => {
          playing = false;
          stop();
          draw();
        });
        close.classList.add('yt-close');
        foot.append(el('span', 'card-title', title.textContent ?? ''), close);
        dom.replaceChildren(frame, foot, linkRow(), bar());
      };

      const draw = () => {
        dom.className = `link-card${player ? ' video' : ''}${player?.service === 'Instagram' ? ' instagram' : ''}`;
        dom.title = player ? `${href}\nClick to play here` : `${href}\nClick to open in your browser`;
        const pic = el('div', 'card-pic');
        const body = el('div', 'card-body');
        body.append(title, desc, site);
        if (player) {
          const main = el('div', 'card-main');
          main.append(pic, body);
          dom.replaceChildren(main, linkRow(), bar());
          pic.append(el('span', player.service === 'Instagram' ? 'card-play ig' : 'card-play'));
        } else dom.replaceChildren(pic, body, bar());
        // Off on the phone unless switched on: fetching the page costs data.
        const preview = linkCardsOn() ? vault.linkPreview(href) : Promise.reject(new Error('off'));
        void preview.then(
          (p) => {
            if (p.title) title.textContent = p.title;
            if (p.site) site.textContent = p.site;
            desc.textContent = p.description;
            if (p.image) {
              const img = el('img');
              img.src = p.image;
              img.alt = '';
              pic.prepend(img);
            } else if (!player) pic.remove();
          },
          () => {
            if (!player) {
              title.textContent = href;
              pic.remove();
            }
          },
        );
      };
      draw();
      dom.addEventListener('click', (e) => {
        if (playing || ownEvent(e)) return;
        e.preventDefault();
        if (player) play();
        else void openLink(href);
      });
      dom.addEventListener('mousedown', (e) => {
        if (!playing && !ownEvent(e)) selectCard(editor, getPos);
      });
      return {
        dom,
        ignoreMutation: () => true,
        stopEvent: (e) => ownEvent(e) || e.type === 'click' || e.type === 'mousedown',
        destroy: stop,
      };
    };
  },
});

/** The height in a message from Instagram's embed page ({"type":"MEASURE","details":{"height":…}}). */
export function instagramHeight(data: unknown): number | null {
  let msg: unknown = data;
  if (typeof data === 'string') {
    try {
      msg = JSON.parse(data);
    } catch {
      return null;
    }
  }
  const m = msg as { type?: unknown; details?: { height?: unknown } } | null;
  if (!m || m.type !== 'MEASURE') return null;
  const h = Number(m.details?.height);
  return Number.isFinite(h) && h >= 100 && h <= 4000 ? Math.round(h) : null;
}

function hostOf(href: string): string {
  try {
    return new URL(href).hostname.replace(/^www\./, '');
  } catch {
    return href;
  }
}

/** A clipboard screenshot is called "image.png"; give it a name worth keeping. */
function fileName(file: File): string {
  const generic = !file.name || /^image\.(png|jpe?g|gif|webp|bmp)$/i.test(file.name);
  if (!generic) return file.name;
  return screenshotName((file.type.split('/')[1] ?? 'png').replace('jpeg', 'jpg'));
}

/** "Screenshot 2026-12-01 093412.png", in local time. */
export function screenshotName(ext = 'png'): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, '0');
  return `Screenshot ${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}.${ext}`;
}

export type CardContent = { type: string; attrs: Record<string, unknown> };

/** The card for a file saved at `rel` (from the notes folder), in a note in `noteDir`. */
export function cardFor(rel: string, noteDir: string): CardContent {
  const link = linkTo(noteDir, rel);
  const saved = rel.split('/').pop() ?? rel;
  return kindOf(saved) === 'file'
    ? { type: 'fileCard', attrs: { href: link, name: saved, raw: null } }
    : { type: 'media', attrs: { src: link, alt: saved.replace(/\.[^.]+$/, ''), width: null, raw: null } };
}

export const MAX_FILE_BYTES = 200 * 1024 * 1024;

/**
 * Copies files into the notes folder and returns the Markdown-ready card for each,
 * as editor content. `noteDir` is the folder of the note they go in.
 */
export async function saveFiles(files: File[], noteDir: string, onError: (message: string) => void) {
  const content: CardContent[] = [];
  for (const file of files) {
    const name = fileName(file);
    if (file.size > MAX_FILE_BYTES) {
      onError(`"${name}" is over 200 MB, so it was not added.`);
      continue;
    }
    try {
      const rel = await vault.saveAttachment(name, await bytesOf(file));
      content.push(cardFor(rel, noteDir));
    } catch (e) {
      onError(`Could not add "${name}": ${String(e)}`);
    }
  }
  return content;
}

/**
 * A picked file's bytes. Android's photo picker hands over a picture the WebView
 * sometimes can't read for a moment right after the picker closes
 * (NotReadableError), so a failed read is tried again a few times.
 */
async function bytesOf(file: File): Promise<Uint8Array> {
  for (let attempt = 1; ; attempt++) {
    try {
      return new Uint8Array(await file.arrayBuffer());
    } catch (e) {
      if (attempt >= 4 || (e as { name?: string })?.name !== 'NotReadableError') throw e;
      mark(`pictures: reading "${file.name}" failed (${String(e)}), trying again`);
      await new Promise((r) => setTimeout(r, 250 * attempt));
    }
  }
}

/** The Markdown for files saved with `saveFiles`, for writing a note directly. */
export function markdownFor(content: CardContent[]): string {
  return content
    .map((c) =>
      c.type === 'fileCard' ? `[${c.attrs.name}](${c.attrs.href})` : `![${c.attrs.alt}](${c.attrs.src})`,
    )
    .join('\n\n');
}

/** Files on a paste or drop that should become attachments (not text that happens to come with a file). */
export function filesOf(data: DataTransfer | null): File[] {
  if (!data) return [];
  let files = Array.from(data.files ?? []);
  // Some engines put a pasted screenshot only in `items`.
  if (!files.length) {
    files = Array.from(data.items ?? [])
      .filter((i) => i.kind === 'file')
      .map((i) => i.getAsFile())
      .filter((f): f is File => !!f);
  }
  return files.filter((f) => f.size > 0 || f.type);
}

export { parentOf };
