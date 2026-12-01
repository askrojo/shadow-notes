// shadow notes browser extension: right-click to save into the notes folder.
//
// Nothing is sent anywhere on the internet. Chrome hands each save to the shadow
// notes app on this computer ("native messaging"), which writes the note. If the
// app can't be reached, the save waits here and goes through later.

import { readSelection, describeMedia, showToast } from './page.js';

const HOST = 'app.shadow.notes';
/** Pictures the page made itself (blob: and data: links) are sent along up to this size. */
const MAX_INLINE = 24 * 1024 * 1024;
/** Waiting saves keep their files only up to this size (browser storage is small). */
const MAX_QUEUED_DATA = 2 * 1024 * 1024;

const MENUS = [
  { id: 'selection', title: 'Save to Shadow', contexts: ['selection'] },
  { id: 'image', title: 'Save image to Shadow', contexts: ['image'] },
  { id: 'video', title: 'Save video to Shadow', contexts: ['video'] },
  { id: 'audio', title: 'Save audio to Shadow', contexts: ['audio'] },
  { id: 'link', title: 'Save link to Shadow', contexts: ['link'] },
  { id: 'page', title: 'Save page to Shadow', contexts: ['page'] },
];

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    for (const m of MENUS) chrome.contextMenus.create(m);
  });
  void flushQueue();
});
chrome.runtime.onStartup.addListener(() => void flushQueue());

chrome.contextMenus.onClicked.addListener((info, tab) => {
  void onSave(info, tab);
});

chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
  if (msg?.type === 'status') {
    status().then(reply);
    return true;
  }
  if (msg?.type === 'retry') {
    flushQueue().then(() => status().then(reply));
    return true;
  }
  return false;
});

async function inPage(tab, frameId, func, args) {
  try {
    const [res] = await chrome.scripting.executeScript({ target: { tabId: tab.id, frameIds: [frameId ?? 0] }, func, args });
    return res?.result ?? null;
  } catch {
    return null;
  }
}

/** The same click saved twice in a row (a double click on the menu) counts once. */
const recent = new Map();
function seenJustNow(key) {
  const now = Date.now();
  for (const [k, t] of recent) if (now - t > 2000) recent.delete(k);
  if (recent.has(key)) return true;
  recent.set(key, now);
  return false;
}

async function onSave(info, tab) {
  if (!tab?.id) return;
  const kind = String(info.menuItemId);
  let items = [];
  if (kind === 'selection') {
    items = (await inPage(tab, info.frameId, readSelection, [MAX_INLINE])) ?? [{ kind: 'text', text: info.selectionText ?? '' }];
  } else if (kind === 'image' || kind === 'video' || kind === 'audio') {
    const src = info.srcUrl ?? '';
    const m = (await inPage(tab, info.frameId, describeMedia, [src, kind, MAX_INLINE])) ?? { src, alt: '' };
    const item = { kind, src: m.src || src, alt: m.alt || '' };
    if (m.data) Object.assign(item, { data: m.data, mime: m.mime || '' });
    else if (src.startsWith('data:')) Object.assign(item, { data: src, mime: src.slice(5).split(/[;,]/)[0] });
    items = [item];
  } else if (kind === 'link') {
    items = [{ kind: 'link', src: info.linkUrl ?? '', alt: info.selectionText ?? '' }];
  }
  // A page saved on YouTube keeps the video, which the app shows as a player.
  if (kind === 'page' && /^https:\/\/(www\.|m\.)?(youtube\.com\/(watch|shorts)|youtu\.be\/)/.test(tab.url ?? '')) {
    items = [{ kind: 'link', src: tab.url }];
  }
  const request = { type: 'save', url: tab.url ?? '', title: tab.title ?? '', items };
  const key = JSON.stringify([kind, request.url, items.map((i) => i.text || i.src)]).slice(0, 2000);
  if (seenJustNow(key)) return;

  const busy = items.some((i) => i.kind !== 'text') ? 'Saving…' : null;
  if (busy) void toast(tab, { tone: 'busy', title: busy });
  const result = await enqueue(() => send(request));
  void toast(tab, messageFor(result, request));
}

/** One save at a time, so two quick saves to the same note never trip over each other. */
let chain = Promise.resolve();
function enqueue(job) {
  const run = chain.then(job, job);
  chain = run.catch(() => undefined);
  return run;
}

/** Sends a save to the app. Saves that can't reach it wait in the queue. */
async function send(request) {
  await flushQueue();
  try {
    const res = await chrome.runtime.sendNativeMessage(HOST, request);
    return res ?? { ok: false, error: 'shadow notes did not answer' };
  } catch (e) {
    await addToQueue(request);
    return { ok: false, queued: true, error: String(e?.message ?? e) };
  }
}

async function readQueue() {
  try {
    const { pending } = await chrome.storage.local.get('pending');
    return Array.isArray(pending) ? pending : [];
  } catch {
    return [];
  }
}

async function addToQueue(request) {
  const light = {
    ...request,
    items: request.items.map((i) => (i.data && i.data.length > MAX_QUEUED_DATA ? { ...i, data: undefined } : i)),
  };
  const pending = await readQueue();
  pending.push({ request: light, at: Date.now() });
  await chrome.storage.local.set({ pending });
}

let flushing = null;
/** Sends the saves that were waiting, oldest first. Stops at the first that still can't get through. */
function flushQueue() {
  flushing ??= (async () => {
    let pending = await readQueue();
    let sent = 0;
    while (pending.length) {
      try {
        await chrome.runtime.sendNativeMessage(HOST, pending[0].request);
      } catch {
        break;
      }
      pending = pending.slice(1);
      sent++;
      await chrome.storage.local.set({ pending });
    }
    if (sent) {
      notify('shadow notes', sent === 1 ? 'A save that was waiting is now in your notes.' : `${sent} saves that were waiting are now in your notes.`);
    }
  })().finally(() => {
    flushing = null;
  });
  return flushing;
}

async function status() {
  const pending = (await readQueue()).length;
  try {
    const res = await chrome.runtime.sendNativeMessage(HOST, { type: 'ping' });
    return { connected: !!res?.ok, folder: res?.folder ?? '', version: res?.version ?? '', pending };
  } catch (e) {
    return { connected: false, error: String(e?.message ?? e), pending };
  }
}

function nameOf(note) {
  return (note.split('/').pop() ?? note).replace(/\.md$/i, '');
}

function messageFor(r, request) {
  if (r.queued) {
    return {
      tone: 'warn',
      title: 'Saved for later',
      detail: "shadow notes isn't reachable right now.",
      note: 'It goes into your notes as soon as shadow notes is installed and has been opened once.',
    };
  }
  if (!r.ok) return { tone: 'error', title: "Couldn't save", detail: r.error };
  const name = nameOf(r.note || '');
  const warning = r.warnings?.[0];
  const what = request.items.length === 1 && request.items[0].kind !== 'text' ? labelFor(request.items[0].kind) : 'Highlight';
  let title;
  if (r.created) title = 'Saved to Inbox';
  else if (r.restored) title = 'Back from Trash, and added';
  else if (r.added > 0) title = `${what} added`;
  else if (r.skipped > 0) title = 'Already in this note';
  else title = 'Already saved';
  return { tone: warning ? 'warn' : 'ok', title, detail: name, note: warning };
}

function labelFor(kind) {
  return { image: 'Picture', video: 'Video', audio: 'Audio', link: 'Link' }[kind] ?? 'Highlight';
}

async function toast(tab, t) {
  try {
    await chrome.scripting.executeScript({ target: { tabId: tab.id }, func: showToast, args: [t] });
  } catch {
    // Pages the extension can't draw on (the Web Store, PDFs, browser pages): a system notification instead.
    if (t.tone !== 'busy') notify(t.title, [t.detail, t.note].filter(Boolean).join('\n'));
  }
}

function notify(title, message) {
  try {
    chrome.notifications.create(`shadow-${Date.now()}`, {
      type: 'basic',
      iconUrl: chrome.runtime.getURL('icons/icon128.png'),
      title,
      message: message || ' ',
    });
  } catch {
    /* notifications turned off */
  }
}
