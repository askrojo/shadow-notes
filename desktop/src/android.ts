// The few things only the Android app does, through a small bridge its
// MainActivity.kt sets up (a WebMessageListener named ShadowAndroid that only
// this app's own page can reach).

import { invoke } from '@tauri-apps/api/core';
import { isAndroid } from './platform';

/**
 * What another app handed over with Android's Share menu. `files` are [path, mime type].
 * From the share sheet (ShareActivity.kt, plan M7) only `open` comes: the note it
 * saved, to show. From the launcher's shortcuts (plan M9) only `action` comes:
 * `new` (a new note) or `search` (the search screen).
 */
export type Shared = { text: string; subject: string; files: [string, string][]; open?: string; action?: 'new' | 'search' };

/** Where a share went, as the Rust side reports it. */
export type Outcome = { note: string; created: boolean; restored: boolean; added: number; skipped: number; warnings: string[] };

type Bridge = { postMessage(message: string): void; onmessage: ((e: { data: string }) => void) | null };

function bridge(): Bridge | null {
  return (window as unknown as { ShadowAndroid?: Bridge }).ShadowAndroid ?? null;
}

/**
 * Calls `handler` for everything shared with the app: what opened it, and anything
 * shared while it runs. `onPair` runs when the person came through onboarding's
 * "I use shadow notes on my computer", to open pairing. Returns a function that stops it.
 */
export function onShare(handler: (s: Shared) => void, onPair?: () => void): () => void {
  const b = isAndroid ? bridge() : null;
  if (!b) return () => {};
  b.onmessage = (e) => {
    try {
      const msg = JSON.parse(e.data) as { type: string; share?: Shared | null; pair?: boolean };
      if (msg.type === 'share' && msg.share) handler(msg.share);
      if (msg.type === 'share' && msg.pair) onPair?.();
    } catch {
      /* not for us */
    }
  };
  const ask = () => b.postMessage(JSON.stringify({ type: 'takeShare' }));
  const onVisible = () => document.visibilityState === 'visible' && ask();
  window.addEventListener('shadow-share', ask);
  document.addEventListener('visibilitychange', onVisible);
  ask();
  return () => {
    window.removeEventListener('shadow-share', ask);
    document.removeEventListener('visibilitychange', onVisible);
    b.onmessage = null;
  };
}

export function saveShare(s: Shared): Promise<Outcome> {
  return invoke('save_share', { text: s.text ?? '', subject: s.subject ?? '', files: s.files ?? [] });
}

/**
 * The Back button: `handler` returns true if it closed something (the sidebar, a
 * dialog). Otherwise Android goes back to where the person came from.
 */
export function onBack(handler: () => boolean): () => void {
  const w = window as unknown as { __shadowBack?: () => boolean };
  w.__shadowBack = handler;
  return () => {
    if (w.__shadowBack === handler) delete w.__shadowBack;
  };
}

function post(message: object): void {
  // In a browser, the same marks land on the performance timeline (for profiling).
  if (!isAndroid && typeof performance !== 'undefined' && 'type' in message) {
    const m = message as { type: string; name?: string };
    if (m.type === 'mark' || m.type === 'firstRow') performance.mark(m.name ?? m.type);
  }
  const b = isAndroid ? bridge() : null;
  b?.postMessage(JSON.stringify(message));
}

/**
 * Starts the phone's frame around the page (WebShell.kt in the shadow-android
 * plugin). The app draws edge to edge; Android hands over the sizes of the status
 * bar, navigation bar, cutout and keyboard as CSS variables on <html>
 * (--inset-top, --inset-right, --inset-bottom, --inset-left, --inset-ime), and
 * styles.css keeps the app inside them. The bar icons follow the page's theme.
 */
export function startShell(): void {
  if (!isAndroid) return;
  document.documentElement.classList.add('android');
  // Insets set before this page loaded were lost with the old page: ask again.
  post({ type: 'insets' });
  barsFollowTheme();
  // <html class="ime"> while the keyboard is up (the editor's short-window layout, plan W5).
  window.addEventListener('shadow-insets', keyboardClass);
  const media = window.matchMedia('(prefers-color-scheme: dark)');
  media.addEventListener('change', barsFollowTheme);
  window.addEventListener('shadow-theme', barsFollowTheme);
  new MutationObserver(barsFollowTheme).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
}

function keyboardClass(): void {
  const ime = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--inset-ime')) || 0;
  document.documentElement.classList.toggle('ime', ime > 0);
}

/**
 * Calls `handler` when the app is about to leave the screen: Android's onPause
 * (MainActivity.kt sends "shadow-pause"), the page being hidden, or unloaded. The
 * open note saves then (plan M5), before Android may close the app's screen.
 */
export function onLeave(handler: () => void): () => void {
  const onHidden = () => document.visibilityState === 'hidden' && handler();
  window.addEventListener('shadow-pause', handler);
  window.addEventListener('pagehide', handler);
  document.addEventListener('visibilitychange', onHidden);
  return () => {
    window.removeEventListener('shadow-pause', handler);
    window.removeEventListener('pagehide', handler);
    document.removeEventListener('visibilitychange', onHidden);
  };
}

/** Dark bar icons on a light page, light ones on a dark page. */
function barsFollowTheme(): void {
  const set = document.documentElement.getAttribute('data-theme');
  if (set === 'light' || set === 'dark') post({ type: 'bars', dark: set === 'dark' });
  else post({ type: 'bars', dark: window.matchMedia('(prefers-color-scheme: dark)').matches });
}

/** A small buzz: a tick (selection), confirm, reject, or a long press. */
export function haptic(kind: 'tick' | 'confirm' | 'reject' | 'long' = 'tick'): void {
  post({ type: 'haptic', kind });
}

/**
 * Tells the phone the first row of Home is on screen (or that Home is empty), once
 * per start, so it can log how long the cold start took (MainActivity.kt).
 */
export function reportFirstRow(notes: number): void {
  // Once per page; the saved first screen (public/shell.js) may have reported it already.
  const w = window as unknown as { __shadowFirstRow?: boolean };
  if (w.__shadowFirstRow) return;
  w.__shadowFirstRow = true;
  post({ type: 'firstRow', notes });
}

/** What the phone's screen shows (drawer open, which screen), for the device tests' logs. */
export function reportUi(state: Record<string, string | number | boolean | null>): void {
  post({ type: 'ui', ...state });
}

/** A start-up step, logged by the phone with the time since its process started. */
export function mark(name: string): void {
  post({ type: 'mark', name });
}

/** How Settings › Change folder went. */
export type FolderPick = 'changed' | 'cancelled' | 'same';

/**
 * Opens Android's folder picker for a new notes folder (Settings › Change folder,
 * MainActivity.kt). When the person picks another folder, the phone lets go of the
 * old one's grant and the app opens the new one (reopen_folder in lib.rs) before
 * this answers 'changed'.
 */
export function pickFolder(): Promise<FolderPick> {
  const b = isAndroid ? bridge() : null;
  if (!b) return Promise.reject(new Error('Change folder works in the Android app.'));
  return new Promise<FolderPick>((resolve) => {
    const on = (e: Event) => {
      window.removeEventListener('shadow-folder', on);
      const how = (e as CustomEvent<string>).detail;
      resolve(how === 'same' || how === 'changed' ? how : 'cancelled');
    };
    window.addEventListener('shadow-folder', on);
    post({ type: 'changeFolder' });
  }).then(async (how) => {
    if (how === 'changed') await invoke('reopen_folder');
    return how;
  });
}

/** The app's version (Settings › About). */
export async function appVersion(): Promise<string> {
  if (!('__TAURI_INTERNALS__' in window)) return String(import.meta.env.VITE_APP_VERSION ?? 'preview');
  const { getVersion } = await import('@tauri-apps/api/app');
  return getVersion();
}
