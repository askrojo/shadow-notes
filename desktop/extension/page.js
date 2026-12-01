// Functions that run inside the web page you right-clicked (through
// chrome.scripting.executeScript). Each one must stand on its own: Chrome copies
// the function's text into the page, so nothing outside it is available there.

/**
 * What is selected on the page, in order: words (with their line breaks) and the
 * pictures between them. Null when nothing is selected.
 */
export async function readSelection(maxInline) {
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || !sel.rangeCount) return null;

  const bestSrc = (img) => {
    let src = img.currentSrc || img.src || '';
    const lazy = img.getAttribute('data-src') || img.getAttribute('data-lazy-src') || img.getAttribute('data-original');
    if (lazy && (!src || /^data:image\/(gif|svg)/.test(src))) src = new URL(lazy, location.href).href;
    const set = img.getAttribute('srcset') || img.getAttribute('data-srcset');
    if (set) {
      let best = '';
      let bestSize = 0;
      for (const part of set.split(/,\s+/)) {
        const [u, d] = part.trim().split(/\s+/);
        const size = !d ? 1 : d.endsWith('x') ? parseFloat(d) * 1000 : parseFloat(d);
        if (u && size > bestSize) {
          bestSize = size;
          best = u;
        }
      }
      if (best) src = new URL(best, location.href).href;
    }
    return src;
  };
  // Emoji, icons and tracking pixels are left out.
  const worthSaving = (img) => {
    if (!img || /emoji/i.test(img.className || '')) return !img;
    const r = img.getBoundingClientRect();
    return (r.width >= 40 && r.height >= 40) || img.naturalWidth >= 80 || img.naturalHeight >= 80;
  };
  const inline = async (src) => {
    try {
      const blob = await (await fetch(src)).blob();
      if (blob.size > maxInline) return null;
      const data = await new Promise((resolve, reject) => {
        const r = new FileReader();
        r.onload = () => resolve(r.result);
        r.onerror = reject;
        r.readAsDataURL(blob);
      });
      return { data, mime: blob.type };
    } catch {
      return null;
    }
  };

  const items = [];
  const pushText = (raw) => {
    const t = raw.replace(/ /g, ' ').replace(/[ \t]+\n/g, '\n').trim();
    if (!t) return;
    const last = items[items.length - 1];
    if (last && last.kind === 'text') last.text += '\n\n' + t;
    else items.push({ kind: 'text', text: t });
  };

  for (let i = 0; i < sel.rangeCount; i++) {
    const range = sel.getRangeAt(i);
    const frag = range.cloneContents();
    const clones = [...frag.querySelectorAll('img')];
    if (!clones.length) {
      pushText(sel.rangeCount === 1 ? sel.toString() : range.toString());
      continue;
    }
    // The same pictures on the page itself, for their real size and current source.
    const originals = [...document.querySelectorAll('img')].filter((img) => range.intersectsNode(img));
    const pics = [];
    clones.forEach((clone, n) => {
      const original = originals.length === clones.length ? originals[n] : null;
      if (!worthSaving(original)) {
        clone.remove();
        return;
      }
      const img = original || clone;
      pics.push({ src: bestSrc(img), alt: (img.alt || img.title || '').trim() });
      clone.replaceWith(document.createTextNode(`${pics.length - 1}`));
    });
    // innerText needs the copy on the page to work out line breaks; it is never shown.
    const box = document.createElement('div');
    box.style.cssText = 'position:fixed;left:-10000px;top:0;width:900px;opacity:0;pointer-events:none;white-space:normal;';
    box.appendChild(frag);
    document.documentElement.appendChild(box);
    const text = box.innerText;
    box.remove();
    const parts = text.split(/(\d+)/);
    for (let p = 0; p < parts.length; p++) {
      if (p % 2 === 0) {
        pushText(parts[p]);
        continue;
      }
      const pic = pics[Number(parts[p])];
      if (!pic || !pic.src) continue;
      const item = { kind: 'image', src: pic.src, alt: pic.alt };
      if (/^(blob|data):/.test(pic.src)) Object.assign(item, await inline(pic.src));
      items.push(item);
    }
  }
  return items.length ? items : null;
}

/**
 * The picture, video or sound at `src` that was right-clicked: its alt text, a
 * better source if the page has one, and the file itself when only the page can
 * read it (`blob:` and `data:` links).
 */
export async function describeMedia(src, kind, maxInline) {
  const els = kind === 'image' ? [...document.images] : [...document.querySelectorAll('video, audio')];
  const el = els.find(
    (e) => e.currentSrc === src || e.src === src || [...e.querySelectorAll('source')].some((s) => s.src === src),
  );
  const out = { alt: '', src };
  if (el) {
    out.alt = (el.alt || el.title || el.getAttribute('aria-label') || '').trim();
    if (kind === 'image') {
      const set = el.getAttribute('srcset');
      if (set) {
        let best = '';
        let bestSize = 0;
        for (const part of set.split(/,\s+/)) {
          const [u, d] = part.trim().split(/\s+/);
          const size = !d ? 1 : d.endsWith('x') ? parseFloat(d) * 1000 : parseFloat(d);
          if (u && size > bestSize) {
            bestSize = size;
            best = u;
          }
        }
        if (best) out.src = new URL(best, location.href).href;
      }
    }
  }
  if (/^(blob|data):/.test(src)) {
    try {
      const blob = await (await fetch(src)).blob();
      if (blob.size <= maxInline) {
        out.data = await new Promise((resolve, reject) => {
          const r = new FileReader();
          r.onload = () => resolve(r.result);
          r.onerror = reject;
          r.readAsDataURL(blob);
        });
        out.mime = blob.type;
      }
    } catch {
      // A streaming video's blob: link can't be read; the app saves a link instead.
    }
  }
  return out;
}

/**
 * A small message in the corner of the page. Calling it again replaces the
 * message, so "Saving…" turns into the result.
 */
export function showToast(t) {
  const ID = 'shadow-notes-toast';
  let host = document.getElementById(ID);
  if (!host) {
    host = document.createElement('div');
    host.id = ID;
    host.style.cssText = 'all:initial;position:fixed;right:20px;bottom:20px;z-index:2147483647;';
    host.attachShadow({ mode: 'open' });
    document.documentElement.appendChild(host);
  }
  const root = host.shadowRoot;
  root.innerHTML = '';
  const style = document.createElement('style');
  style.textContent = `
    :host { all: initial; }
    .toast {
      --bg: #ffffff; --text: #1c1c1c; --muted: #6b6b68; --line: #e4e4e0;
      --ok: #3f8f5a; --warn: #b07d1a; --error: #c0453a; --busy: #9a9a95;
      display: flex; gap: 12px; align-items: flex-start;
      max-width: 340px; padding: 14px 18px 14px 16px;
      background: var(--bg); color: var(--text);
      border: 1px solid var(--line); border-radius: 12px;
      box-shadow: 0 10px 32px rgba(0, 0, 0, 0.16);
      font: 13.5px/1.45 "Segoe UI", system-ui, -apple-system, sans-serif;
      opacity: 0; transform: translateY(8px);
      transition: opacity 0.2s ease, transform 0.2s ease;
    }
    .toast.in { opacity: 1; transform: none; }
    @media (prefers-color-scheme: dark) {
      .toast { --bg: #232322; --text: #e8e8e4; --muted: #9a9a95; --line: #333331; --ok: #6cc28a; --warn: #d9ad55; --error: #ef8a7f; box-shadow: 0 10px 32px rgba(0, 0, 0, 0.45); }
    }
    .dot { flex: none; width: 8px; height: 8px; margin-top: 6px; border-radius: 50%; background: var(--ok); }
    .warn .dot { background: var(--warn); }
    .error .dot { background: var(--error); }
    .busy .dot { background: var(--busy); animation: pulse 1s ease-in-out infinite; }
    @keyframes pulse { 50% { opacity: 0.35; } }
    .title { font-weight: 600; }
    .detail { margin-top: 2px; color: var(--muted); overflow-wrap: anywhere; }
    .note { margin-top: 6px; color: var(--muted); font-size: 12.5px; }
  `;
  const box = document.createElement('div');
  box.className = `toast ${t.tone || 'ok'}`;
  box.setAttribute('role', 'status');
  const dot = document.createElement('span');
  dot.className = 'dot';
  const body = document.createElement('div');
  const title = document.createElement('div');
  title.className = 'title';
  title.textContent = t.title;
  body.appendChild(title);
  if (t.detail) {
    const d = document.createElement('div');
    d.className = 'detail';
    d.textContent = t.detail;
    body.appendChild(d);
  }
  if (t.note) {
    const n = document.createElement('div');
    n.className = 'note';
    n.textContent = t.note;
    body.appendChild(n);
  }
  box.append(dot, body);
  root.append(style, box);
  requestAnimationFrame(() => box.classList.add('in'));
  clearTimeout(host._shadowTimer);
  if (t.tone !== 'busy') {
    host._shadowTimer = setTimeout(() => {
      box.classList.remove('in');
      setTimeout(() => host.remove(), 250);
    }, t.note ? 6000 : 3500);
  }
}
