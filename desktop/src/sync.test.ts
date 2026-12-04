import { describe, expect, it } from 'vitest';
import { conflictMessage, reachHint, syncSummary, STALE_MS, type PeerStatus, type SyncStatus } from './sync';

const now = 1_800_000_000_000;
const peer = (p: Partial<PeerStatus> = {}): PeerStatus => ({ id: 'a', name: "Rohit's PC", online: true, syncing: false, lastSync: now - 60_000, error: null, unreachable: false, ...p });
const status = (s: Partial<SyncStatus> = {}): SyncStatus => ({ id: 'me', name: 'Pixel 7a', background: true, listening: true, network: true, pairing: null, peers: [peer()], ...s });

describe('the status dot (plan M8)', () => {
  it('is off with nothing paired', () => {
    expect(syncSummary(status({ peers: [] }), now)).toBeNull();
  });
  it('is green just after a sync', () => {
    expect(syncSummary(status(), now)?.tone).toBe('ok');
  });
  it('is amber when the last sync is old or the other device is away', () => {
    expect(syncSummary(status({ peers: [peer({ lastSync: now - STALE_MS - 1 })] }), now)?.tone).toBe('stale');
    expect(syncSummary(status({ peers: [peer({ unreachable: true, online: false })] }), now)?.tone).toBe('stale');
    expect(syncSummary(status({ peers: [peer({ lastSync: null })] }), now)).toEqual({ text: 'Not synced yet', tone: 'stale' });
  });
  it('is red without Wi-Fi or after an error', () => {
    expect(syncSummary(status({ network: false }), now)).toEqual({ text: 'Not on Wi-Fi', tone: 'error' });
    expect(syncSummary(status({ peers: [peer({ error: 'disk full' })] }), now)?.tone).toBe('error');
  });
  it('shows syncing', () => {
    expect(syncSummary(status({ peers: [peer({ syncing: true })] }), now)?.tone).toBe('busy');
  });
});

describe('sync messages', () => {
  it("says when a device can't be reached", () => {
    expect(reachHint(peer({ unreachable: true }))).toBe("Can't reach Rohit's PC. Check you're on the same Wi-Fi.");
    expect(reachHint(peer())).toBeNull();
  });
  it('counts conflict copies', () => {
    expect(conflictMessage(2)).toBe('2 notes had edits on both devices. Copies saved.');
    expect(conflictMessage(1)).toBe('1 note had edits on both devices. Copy saved.');
  });
});
