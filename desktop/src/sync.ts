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
};

export type Pairing = {
  /** As shown: "K7Q4-M2XP". */
  code: string;
  /** The QR code, as an image URL. */
  qr: string;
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
  pairing: Pairing | null;
  peers: PeerStatus[];
};

export interface Sync {
  status(): Promise<SyncStatus>;
  pairStart(): Promise<Pairing>;
  pairStop(): Promise<void>;
  /** Pairs with the device showing `code`, or whose QR code says `scanned`. Returns its name. */
  pairJoin(arg: { code?: string; scanned?: string }): Promise<string>;
  now(): Promise<void>;
  forget(id: string): Promise<void>;
  setName(name: string): Promise<void>;
  setBackground(on: boolean): Promise<void>;
  /** Calls `listener` whenever anything about sync changes. Returns a function that stops it. */
  onChange(listener: () => void): () => void;
  /** Calls `listener` with a device's name when it pairs with this one. */
  onPaired(listener: (name: string) => void): () => void;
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
  pairJoin: ({ code, scanned }) => invoke('sync_pair_join', { code: code ?? null, scanned: scanned ?? null }),
  now: () => invoke('sync_now'),
  forget: (id) => invoke('sync_forget', { id }),
  setName: (name) => invoke('sync_set_name', { name }),
  setBackground: (on) => invoke('sync_set_background', { on }),
  onChange: (f) => listenTo('sync-changed', () => f()),
  onPaired: (f) => listenTo<string>('sync-paired', f),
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
    pairing: null,
    peers: [{ id: 'p1', name: 'Pixel 8', online: true, syncing: false, lastSync: Date.now() - 120_000, error: null }],
  };
  const qr =
    'data:image/svg+xml;base64,' +
    btoa(
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29"><rect width="29" height="29" fill="#fff"/>${Array.from({ length: 160 }, (_, i) => `<rect x="${(i * 7) % 25 + 2}" y="${Math.floor((i * 13) % 25) + 2}" width="1" height="1"/>`).join('')}<rect x="2" y="2" width="7" height="7" fill="none" stroke="#000"/><rect x="20" y="2" width="7" height="7" fill="none" stroke="#000"/><rect x="2" y="20" width="7" height="7" fill="none" stroke="#000"/></svg>`,
    );
  return {
    status: async () => structuredClone(s),
    pairStart: async () => {
      s.pairing = { code: 'K7Q4-M2XP', qr, expiresIn: 600 };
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
      s.peers.push({ id: `p${s.peers.length + 1}`, name: 'Rohit’s PC', online: true, syncing: false, lastSync: Date.now(), error: null });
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
    hideToTray: async () => false,
  };
}

export const sync: Sync = isPreview ? previewSync() : tauriSync;

/** "Synced 2 min ago" for the status bar, or what is going on. */
export function syncSummary(s: SyncStatus | null): { text: string; tone: 'ok' | 'busy' | 'off' | 'warn' } | null {
  if (!s || !s.peers.length) return null;
  if (s.peers.some((p) => p.syncing)) return { text: 'Syncing…', tone: 'busy' };
  if (s.peers.some((p) => p.error)) return { text: 'Sync needs a look', tone: 'warn' };
  const last = Math.max(0, ...s.peers.map((p) => p.lastSync ?? 0));
  const online = s.peers.some((p) => p.online);
  if (!last) return { text: online ? 'Not synced yet' : 'Waiting for your devices', tone: 'off' };
  return { text: `Synced ${ago(last)}`, tone: online ? 'ok' : 'off' };
}

/** Scans a pairing QR code with the camera (phone only). Null if cancelled. */
export async function scanQr(): Promise<string | null> {
  const { scan, Format, checkPermissions, requestPermissions } = await import('@tauri-apps/plugin-barcode-scanner');
  let perm = await checkPermissions();
  if (perm !== 'granted') perm = await requestPermissions();
  if (perm !== 'granted') throw new Error('shadow notes needs the camera to scan the code. You can type the code instead.');
  try {
    const r = await scan({ formats: [Format.QRCode], windowed: false });
    return r.content || null;
  } catch (e) {
    if (/cancel/i.test(String(e))) return null;
    throw e;
  }
}
