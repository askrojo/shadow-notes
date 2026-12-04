// Wi-Fi sync between the person's own devices. The work happens on the Rust side
// (src-tauri/src/sync); this is the page's view of it. In the browser preview a
// stand-in shows the screens with a pretend phone.

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { isPreview } from './vault';
import { ago } from './time';

export type PeerStatus = {
  id: string;
  name: string;
  online: boolean;
  syncing: boolean;
  /** When the last sync with it finished, ms since 1970. */
  lastSync: number | null;
  error: string | null;
  /** The last try couldn't reach it, at any address or on the network. */
  unreachable: boolean;
};

export type Pairing = {
  /** As shown: "K7Q4-M2XP". */
  code: string;
  /** The QR code, as an image URL. */
  qr: string;
  /** This device's addresses, to type in when the other can't find it. */
  addrs: string[];
  /** Seconds left. */
  expiresIn: number;
};

export type SyncStatus = {
  id: string;
  /** This device's name, as the others see it. */
  name: string;
  /** Desktop: stays in the tray when the window closes, so sync goes on. */
  background: boolean;
  listening: boolean;
  /** On Wi-Fi (or a cable): the phone tells. Without it sync doesn't try. */
  network: boolean;
  pairing: Pairing | null;
  peers: PeerStatus[];
};

export interface Sync {
  status(): Promise<SyncStatus>;
  pairStart(): Promise<Pairing>;
  pairStop(): Promise<void>;
  /** Pairs with the device showing `code` (at `addr`, if typed in), or whose QR code says `scanned`. Returns its name. */
  pairJoin(arg: { code?: string; scanned?: string; addr?: string }): Promise<string>;
  now(): Promise<void>;
  forget(id: string): Promise<void>;
  setName(name: string): Promise<void>;
  setBackground(on: boolean): Promise<void>;
  /** Calls `listener` whenever anything about sync changes. Returns a function that stops it. */
  onChange(listener: () => void): () => void;
  /** Calls `listener` with a device's name when it pairs with this one. */
  onPaired(listener: (name: string) => void): () => void;
  /** Calls `listener` when a sync kept both versions of `n` notes (conflict copies). */
  onConflicts(listener: (n: number) => void): () => void;
  /** The page's time zone, for the time in a conflict copy's name. */
  setOffset(minutes: number): Promise<void>;
  /** Closing the window: true if the app went to the tray instead. */
  hideToTray(): Promise<boolean>;
}

function listenTo<T>(event: string, f: (payload: T) => void): () => void {
  let stop: (() => void) | null = null;
  let stopped = false;
  void listen<T>(event, (e) => f(e.payload)).then((un) => (stopped ? un() : (stop = un)));
  return () => {
    stopped = true;
    stop?.();
  };
}

const tauriSync: Sync = {
  status: () => invoke('sync_status'),
  pairStart: () => invoke('sync_pair_start'),
  pairStop: () => invoke('sync_pair_stop'),
  pairJoin: ({ code, scanned, addr }) => invoke('sync_pair_join', { code: code ?? null, scanned: scanned ?? null, addr: addr ?? null }),
  now: () => invoke('sync_now'),
  forget: (id) => invoke('sync_forget', { id }),
  setName: (name) => invoke('sync_set_name', { name }),
  setBackground: (on) => invoke('sync_set_background', { on }),
  onChange: (f) => listenTo('sync-changed', () => f()),
  onPaired: (f) => listenTo<string>('sync-paired', f),
  onConflicts: (f) => listenTo<number>('sync-conflicts', f),
  setOffset: (minutes) => invoke('sync_set_offset', { minutes }),
  hideToTray: () => invoke('hide_to_tray'),
};

/** The browser preview's pretend sync: one phone, paired already, that syncs when asked. */
function previewSync(): Sync {
  const listeners = new Set<() => void>();
  const paired = new Set<(n: string) => void>();
  const tell = () => listeners.forEach((l) => l());
  const s: SyncStatus = {
    id: 'preview',
    name: 'This computer',
    background: true,
    listening: true,
    network: true,
    pairing: null,
    peers: [{ id: 'p1', name: 'Pixel 8', online: true, syncing: false, lastSync: Date.now() - 120_000, error: null, unreachable: false }],
  };
  const qr =
    'data:image/svg+xml;base64,' +
    btoa(
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29"><rect width="29" height="29" fill="#fff"/>${Array.from({ length: 160 }, (_, i) => `<rect x="${(i * 7) % 25 + 2}" y="${Math.floor((i * 13) % 25) + 2}" width="1" height="1"/>`).join('')}<rect x="2" y="2" width="7" height="7" fill="none" stroke="#000"/><rect x="20" y="2" width="7" height="7" fill="none" stroke="#000"/><rect x="2" y="20" width="7" height="7" fill="none" stroke="#000"/></svg>`,
    );
  return {
    status: async () => structuredClone(s),
    pairStart: async () => {
      s.pairing = { code: 'K7Q4-M2XP', qr, addrs: ['192.168.1.5:47821'], expiresIn: 600 };
      tell();
      return s.pairing;
    },
    pairStop: async () => {
      s.pairing = null;
      tell();
    },
    pairJoin: async ({ code, scanned }) => {
      await new Promise((r) => setTimeout(r, 900));
      if (!scanned && (code ?? '').replace(/[^a-z0-9]/gi, '').length !== 8) throw new Error('the code has 8 letters and numbers, like K7Q4-M2XP');
      s.peers.push({ id: `p${s.peers.length + 1}`, name: 'Rohit’s PC', online: true, syncing: false, lastSync: Date.now(), error: null, unreachable: false });
      tell();
      return 'Rohit’s PC';
    },
    now: async () => {
      s.peers.forEach((p) => (p.syncing = true));
      tell();
      await new Promise((r) => setTimeout(r, 800));
      s.peers.forEach((p) => ((p.syncing = false), (p.lastSync = Date.now())));
      tell();
    },
    forget: async (id) => {
      s.peers = s.peers.filter((p) => p.id !== id);
      tell();
    },
    setName: async (name) => {
      s.name = name;
      tell();
    },
    setBackground: async (on) => {
      s.background = on;
      tell();
    },
    onChange: (f) => {
      listeners.add(f);
      return () => void listeners.delete(f);
    },
    onPaired: (f) => {
      paired.add(f);
      return () => void paired.delete(f);
    },
    onConflicts: () => () => undefined,
    setOffset: async () => undefined,
    hideToTray: async () => false,
  };
}

export const sync: Sync = isPreview ? previewSync() : tauriSync;

/** The port devices listen on, as in shadow-core's sync engine. */
export const PORT = 47821;

/** A sync longer ago than this shows as stale. */
export const STALE_MS = 30 * 60_000;

export type SyncTone = 'ok' | 'busy' | 'stale' | 'error';

/**
 * The status dot (plan M8, mockup 8): synced (green), syncing, stale (amber: no
 * sync for a while, or the other device is away) and error (red: no Wi-Fi, or a
 * sync went wrong). Null when nothing is paired.
 */
export function syncSummary(s: SyncStatus | null, now = Date.now()): { text: string; tone: SyncTone } | null {
  if (!s || !s.peers.length) return null;
  if (!s.network) return { text: 'Not on Wi-Fi', tone: 'error' };
  if (s.peers.some((p) => p.syncing)) return { text: 'Syncing…', tone: 'busy' };
  if (s.peers.some((p) => p.error)) return { text: 'Sync needs a look', tone: 'error' };
  const last = Math.max(0, ...s.peers.map((p) => p.lastSync ?? 0));
  if (!last) return { text: s.peers.some((p) => p.online) ? 'Not synced yet' : 'Waiting for your devices', tone: 'stale' };
  if (now - last > STALE_MS || s.peers.every((p) => p.unreachable)) return { text: `Synced ${ago(last)}`, tone: 'stale' };
  return { text: `Synced ${ago(last)}`, tone: 'ok' };
}

/** "Can't reach Rohit's PC. Check you're on the same Wi-Fi." (plan W8), or null. */
export function reachHint(p: PeerStatus): string | null {
  return p.unreachable ? `Can't reach ${p.name}. Check you're on the same Wi-Fi.` : null;
}

/** Plan W3's one-time message after a sync kept both versions of some notes. */
export function conflictMessage(n: number): string {
  return n === 1 ? '1 note had edits on both devices. Copy saved.' : `${n} notes had edits on both devices. Copies saved.`;
}

/** The camera was refused: pairing falls back to typing the code (plan M8). */
export class CameraDenied extends Error {
  constructor() {
    super('No camera, so type the code instead. It is under the QR code on your computer.');
  }
}

/**
 * Scans a pairing QR code with the camera (phone only). Null if cancelled.
 * MainActivity.kt asks for the camera and runs ZXing's scanner on the phone (no
 * Google services, no network), then answers with a `shadow-qr` event.
 */
export function scanQr(): Promise<string | null> {
  const b = (window as unknown as { ShadowAndroid?: { postMessage(m: string): void } }).ShadowAndroid;
  if (!b) return Promise.reject(new CameraDenied());
  return new Promise((resolve, reject) => {
    const done = (e: Event) => {
      window.removeEventListener('shadow-qr', done);
      const r = ((e as CustomEvent).detail ?? {}) as { text?: string; cancelled?: boolean; denied?: boolean; error?: string };
      if (r.text) resolve(r.text);
      else if (r.denied) reject(new CameraDenied());
      else if (r.error) reject(new Error(r.error));
      else resolve(null);
    };
    window.addEventListener('shadow-qr', done);
    b.postMessage(JSON.stringify({ type: 'scanQr' }));
  });
}
