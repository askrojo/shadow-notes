import { useCallback, useEffect, useState } from 'react';
import { Check, Laptop, Pencil, QrCode, RefreshCw, Smartphone, Wifi, X } from 'lucide-react';
import { sync, scanQr, reachHint, CameraDenied, PORT, type SyncStatus, type PeerStatus } from './sync';
import { isMobile } from './platform';
import { ago } from './time';

type View = 'devices' | 'show-code' | 'enter-code';

/** Phones get a phone icon, everything else a laptop. Only a guess from the name. */
function DeviceIcon({ name }: { name: string }) {
  return /phone|pixel|galaxy|samsung|oneplus|redmi|xiaomi|moto|nokia|oppo|vivo|realme|android|sm-/i.test(name) ? <Smartphone /> : <Laptop />;
}

function peerLine(p: PeerStatus): string {
  if (p.syncing) return 'Syncing…';
  if (p.error) return p.error;
  const hint = reachHint(p);
  if (hint) return hint;
  const when = p.lastSync ? `Synced ${ago(p.lastSync)}` : 'Not synced yet';
  return p.online ? `${when} · on this Wi-Fi` : `${when} · not on this Wi-Fi now`;
}

/**
 * Settings > Sync devices. Pair a phone, laptop or another computer once; after
 * that they sync by themselves whenever they are on the same Wi-Fi.
 */
export function SyncPanel({ onClose }: { onClose: () => void }) {
  const [s, setS] = useState<SyncStatus | null>(null);
  const [view, setView] = useState<View>('devices');
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [joined, setJoined] = useState<string | null>(null);
  const [armed, setArmed] = useState<string | null>(null);
  const [naming, setNaming] = useState<string | null>(null);
  const [code, setCode] = useState('');
  const [addr, setAddr] = useState('');
  const [askAddr, setAskAddr] = useState(false);

  const load = useCallback(() => void sync.status().then(setS, (e) => setProblem(String(e))), []);
  useEffect(() => {
    load();
    return sync.onChange(load);
  }, [load]);
  // The pairing countdown.
  useEffect(() => {
    if (view !== 'show-code') return;
    const t = window.setInterval(load, 1000);
    return () => window.clearInterval(t);
  }, [view, load]);
  // Paired from the other device while the code was showing.
  useEffect(
    () =>
      sync.onPaired((name) => {
        setJoined(name);
        setView('devices');
      }),
    [],
  );

  const close = useCallback(() => {
    if (view === 'show-code') void sync.pairStop();
    onClose();
  }, [view, onClose]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !busy) close();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [close, busy]);

  const run = async (f: () => Promise<void>) => {
    setProblem(null);
    setBusy(true);
    try {
      await f();
    } catch (e) {
      setProblem(String(e).replace(/^Error: /, ''));
    } finally {
      setBusy(false);
    }
  };

  const showCode = () =>
    run(async () => {
      setJoined(null);
      await sync.pairStart();
      setView('show-code');
      load();
    });

  const join = (arg: { code?: string; scanned?: string; addr?: string }) =>
    run(async () => {
      const name = await sync.pairJoin(arg);
      setJoined(name);
      setCode('');
      setAddr('');
      setView('devices');
    });

  const scan = async () => {
    setProblem(null);
    setBusy(true);
    let text: string | null = null;
    try {
      text = await scanQr();
    } catch (e) {
      // No camera (refused, or none): type the code instead (plan M8).
      setBusy(false);
      if (e instanceof CameraDenied) setView('enter-code');
      setProblem(String(e).replace(/^Error: /, ''));
      return;
    }
    setBusy(false);
    if (text) await join({ scanned: text });
  };

  const back = () => {
    if (view === 'show-code') void sync.pairStop();
    setProblem(null);
    setView('devices');
  };

  const peers = s?.peers ?? [];
  const pairing = s?.pairing;
  const mm = pairing ? `${Math.floor(pairing.expiresIn / 60)}:${String(pairing.expiresIn % 60).padStart(2, '0')}` : '';

  return (
    <div className="overlay ext-overlay" onMouseDown={() => !busy && close()}>
      <div className="palette ext-panel sync-panel" role="dialog" aria-label="Sync devices" onMouseDown={(e) => e.stopPropagation()}>
        <div className="ext-head">
          <h2>{view === 'show-code' ? 'Pair a device' : view === 'enter-code' ? 'Enter a code' : 'Sync devices'}</h2>
          <button className="icon-btn" onClick={close} aria-label="Close" disabled={busy}>
            <X />
          </button>
        </div>

        {view === 'devices' && (
          <>
            <p className="ext-lead">
              Your notes copy straight between your own devices whenever they are on the same Wi-Fi. <b>No cloud, no account.</b>
            </p>

            {s && !s.network && peers.length > 0 && (
              <div className="update-state sync-offline" role="status">
                <span>Not on Wi-Fi. Sync starts again when this {isMobile ? 'phone' : 'device'} is back on Wi-Fi.</span>
              </div>
            )}

            {joined && (
              <div className="update-state ok sync-joined">
                <Check aria-hidden />
                <span>
                  Paired with <b>{joined}</b>. Syncing now.
                </span>
              </div>
            )}

            {peers.length > 0 && (
              <ul className="sync-peers">
                {peers.map((p) => (
                  <li key={p.id} className={p.online ? 'on' : ''}>
                    <span className="sync-peer-icon">
                      <DeviceIcon name={p.name} />
                    </span>
                    <span className="sync-peer-text">
                      <span className="sync-peer-name">{p.name}</span>
                      <span className={`sync-peer-line${p.error ? ' warn' : ''}`}>{peerLine(p)}</span>
                    </span>
                    <button
                      className={`ext-btn sync-forget${armed === p.id ? ' armed' : ''}`}
                      onMouseLeave={() => setArmed((a) => (a === p.id ? null : a))}
                      onClick={() => (armed === p.id ? (setArmed(null), void run(() => sync.forget(p.id))) : setArmed(p.id))}
                      title="Stop syncing with this device. Notes already on it stay there."
                    >
                      {armed === p.id ? 'Tap again to unpair' : 'Unpair'}
                    </button>
                  </li>
                ))}
              </ul>
            )}

            <div className="sync-actions">
              {isMobile ? (
                <>
                  <button className="welcome-btn primary sync-main" onClick={() => void scan()} disabled={busy}>
                    <QrCode aria-hidden />
                    Scan the code on your computer
                  </button>
                  <div className="ext-row">
                    <button className="ext-btn" data-test="type-code" onClick={() => setView('enter-code')} disabled={busy}>
                      Type a code instead
                    </button>
                    <button className="ext-btn" onClick={() => void showCode()} disabled={busy}>
                      Show a code
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <button className="welcome-btn primary sync-main" onClick={() => void showCode()} disabled={busy}>
                    <Smartphone aria-hidden />
                    {peers.length ? 'Pair another device' : 'Pair your phone'}
                  </button>
                  <div className="ext-row">
                    <button className="ext-btn" onClick={() => setView('enter-code')} disabled={busy}>
                      Enter a code from another device
                    </button>
                    {peers.length > 0 && (
                      <button className="ext-btn" onClick={() => void sync.now()}>
                        <RefreshCw aria-hidden />
                        Sync now
                      </button>
                    )}
                  </div>
                </>
              )}
              {isMobile && peers.length > 0 && (
                <button className="ext-btn sync-now" onClick={() => void sync.now()}>
                  <RefreshCw aria-hidden />
                  Sync now
                </button>
              )}
            </div>

            {problem && <p className="ext-problem">{problem}</p>}

            <div className="sync-settings">
              <div className="sync-setting">
                <span>
                  <span className="sync-setting-label">This device is called</span>
                  {naming === null ? (
                    <b>{s?.name}</b>
                  ) : (
                    <input
                      className="sync-name"
                      value={naming}
                      autoFocus
                      maxLength={40}
                      onChange={(e) => setNaming(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') void run(() => sync.setName(naming)).then(() => setNaming(null));
                        if (e.key === 'Escape') {
                          e.stopPropagation();
                          setNaming(null);
                        }
                      }}
                      onBlur={() => void run(() => sync.setName(naming)).then(() => setNaming(null))}
                    />
                  )}
                </span>
                {naming === null && (
                  <button className="icon-btn small" onClick={() => setNaming(s?.name ?? '')} aria-label="Rename this device" title="Rename">
                    <Pencil />
                  </button>
                )}
              </div>
              {!isMobile && (
                <label className="sync-setting">
                  <span>
                    <span className="sync-setting-label">Keep syncing when the window is closed</span>
                    <span className="sync-setting-hint">shadow notes stays by the clock. Quit it from there.</span>
                  </span>
                  <input type="checkbox" className="switch" checked={!!s?.background} onChange={(e) => void sync.setBackground(e.target.checked)} />
                </label>
              )}
            </div>

            <p className="ext-note sync-tip">
              <Wifi aria-hidden />
              <span>
                Away from home? Turn on your phone's hotspot and connect your laptop to it. That counts as the same Wi-Fi.
              </span>
            </p>
          </>
        )}

        {view === 'show-code' && pairing && (
          <>
            <p className="ext-lead">
              {isMobile ? (
                <>
                  On the other device, open shadow notes, then <b>Settings, Sync devices, Enter a code</b>.
                </>
              ) : (
                <>
                  On your phone, open shadow notes, then <b>Settings, Sync devices, Scan the code</b>.
                </>
              )}
            </p>
            <div className="sync-code">
              {!isMobile && <img className="sync-qr" src={pairing.qr} alt="QR code for pairing" width={232} height={232} />}
              <div className="sync-code-text">
                <span className="sync-setting-label">{isMobile ? 'Code' : 'Or type this code'}</span>
                <b className="sync-code-value">{pairing.code}</b>
                <span className="sync-setting-hint">Works for {mm}. Both devices need to be on the same Wi-Fi.</span>
                {pairing.addrs.length > 0 && (
                  <span className="sync-setting-hint sync-addrs">
                    Address: <b>{pairing.addrs.map((a) => a.replace(`:${PORT}`, '')).join(' or ')}</b>
                  </span>
                )}
              </div>
            </div>
            <div className="update-state sync-waiting">
              <span className="spinner" aria-hidden />
              <span>Waiting for the other device…</span>
            </div>
            <div className="ext-row sync-back">
              <button className="ext-btn" onClick={back}>
                Cancel
              </button>
            </div>
          </>
        )}

        {view === 'enter-code' && (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void join({ code, addr: addr.trim() || undefined });
            }}
          >
            <p className="ext-lead">
              On the other device, choose <b>Sync devices</b>, then <b>{isMobile ? 'Pair your phone' : 'Show a code'}</b>. Type the code it shows.
            </p>
            <input
              className="sync-code-input"
              value={code}
              onChange={(e) => setCode(e.target.value.toUpperCase())}
              placeholder="K7Q4-M2XP"
              autoFocus
              autoCapitalize="characters"
              autoComplete="off"
              spellCheck={false}
              maxLength={12}
              aria-label="Pairing code"
            />
            {askAddr ? (
              <input
                className="sync-addr-input"
                value={addr}
                onChange={(e) => setAddr(e.target.value)}
                placeholder="192.168.1.5"
                inputMode="decimal"
                autoComplete="off"
                spellCheck={false}
                maxLength={40}
                aria-label="Address"
              />
            ) : (
              <button type="button" className="ext-btn sync-ask-addr" onClick={() => setAskAddr(true)} disabled={busy}>
                Can&rsquo;t find it? Add its address
              </button>
            )}
            {problem && <p className="ext-problem">{problem}</p>}
            <div className="ext-row sync-back">
              <button type="submit" data-test="pair" className="welcome-btn primary" disabled={busy || code.replace(/[^a-z0-9]/gi, '').length !== 8}>
                {busy ? 'Looking for the device…' : 'Pair'}
              </button>
              <button type="button" className="ext-btn" onClick={back} disabled={busy}>
                Back
              </button>
            </div>
          </form>
        )}
        {busy && view === 'devices' && (
          <div className="update-state">
            <span className="spinner" aria-hidden />
            <span>Pairing…</span>
          </div>
        )}
      </div>
    </div>
  );
}
