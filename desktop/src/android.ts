// The few things only the Android app does, through a small bridge its
// MainActivity.kt sets up (a WebMessageListener named ShadowAndroid that only
// this app's own page can reach).

import { invoke } from '@tauri-apps/api/core';
import { isAndroid } from './platform';

/** What another app handed over with Android's Share menu. `files` are [path, mime type]. */
export type Shared = { text: string; subject: string; files: [string, string][] };

/** Where a share went, as the Rust side reports it. */
export type Outcome = { note: string; created: boolean; restored: boolean; added: number; skipped: number; warnings: string[] };

type Bridge = { postMessage(message: string): void; onmessage: ((e: { data: string }) => void) | null };

function bridge(): Bridge | null {
  return (window as unknown as { ShadowAndroid?: Bridge }).ShadowAndroid ?? null;
}

/**
 * Calls `handler` for everything shared with the app: what opened it, and anything
 * shared while it runs. Returns a function that stops it.
 */
export function onShare(handler: (s: Shared) => void): () => void {
  const b = isAndroid ? bridge() : null;
  if (!b) return () => {};
  b.onmessage = (e) => {
    try {
      const msg = JSON.parse(e.data) as { type: string; share?: Shared | null };
      if (msg.type === 'share' && msg.share) handler(msg.share);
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
