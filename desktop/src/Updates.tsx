import { useEffect, useState } from 'react';
import { Check, Download, X } from 'lucide-react';
import { vault, openLink, type Update } from './vault';

type State =
  | { step: 'checking' }
  | { step: 'found'; update: Update }
  | { step: 'installing'; update: Update }
  | { step: 'failed'; message: string; update?: Update };

const mb = (bytes: number) => (bytes ? ` (${Math.max(1, Math.round(bytes / 1_048_576))} MB)` : '');

/**
 * Settings > Check for updates. Asks GitHub for the newest release; if it is newer,
 * one click downloads its installer, which closes the app, upgrades it in place
 * and opens it again. Notes are never touched.
 */
export function Updates({
  known,
  onBeforeInstall,
  onClose,
}: {
  /** What the check at start-up already found, if anything. */
  known: Update | null;
  /** Saves the open note before the app closes for the upgrade. */
  onBeforeInstall: () => Promise<unknown>;
  onClose: () => void;
}) {
  const [state, setState] = useState<State>(known?.available ? { step: 'found', update: known } : { step: 'checking' });

  useEffect(() => {
    if (state.step !== 'checking') return;
    let live = true;
    vault.checkUpdate().then(
      (update) => live && setState({ step: 'found', update }),
      (e) => live && setState({ step: 'failed', message: String(e) }),
    );
    return () => {
      live = false;
    };
  }, [state.step]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && state.step !== 'installing') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, state.step]);

  const install = async (update: Update) => {
    if (!update.url) return;
    setState({ step: 'installing', update });
    try {
      await onBeforeInstall().catch(() => undefined);
      await vault.installUpdate();
    } catch (e) {
      setState({ step: 'failed', message: String(e), update });
    }
  };

  const busy = state.step === 'installing';
  return (
    <div className="overlay" onMouseDown={() => !busy && onClose()}>
      <div className="palette ext-panel update-panel" role="dialog" aria-label="Check for updates" onMouseDown={(e) => e.stopPropagation()}>
        <div className="ext-head">
          <h2>Updates</h2>
          {!busy && (
            <button className="icon-btn" onClick={onClose} aria-label="Close">
              <X />
            </button>
          )}
        </div>

        {state.step === 'checking' && (
          <div className="update-state">
            <span className="spinner" aria-hidden />
            <span>Checking for a newer version…</span>
          </div>
        )}

        {state.step === 'found' && !state.update.available && (
          <div className="update-state ok">
            <Check aria-hidden />
            <span>
              You have the latest version, <b>{state.update.current}</b>.
            </span>
          </div>
        )}

        {state.step === 'found' && state.update.available && (
          <>
            <p className="ext-lead">
              <b>shadow notes {state.update.latest}</b> is out. You have {state.update.current}.
            </p>
            <p className="ext-note update-note">
              The app closes, updates itself and opens again in a few seconds. Your notes are not touched.
            </p>
            <button className="welcome-btn primary update-btn" onClick={() => void install(state.update)} autoFocus>
              <Download aria-hidden />
              Download and install{mb(state.update.size)}
            </button>
          </>
        )}

        {state.step === 'installing' && (
          <div className="update-state">
            <span className="spinner" aria-hidden />
            <span>Downloading {state.update.latest}. The app will close and reopen by itself…</span>
          </div>
        )}

        {state.step === 'failed' && (
          <>
            <p className="ext-problem">{state.message}</p>
            <div className="ext-row">
              <button className="ext-btn" onClick={() => setState({ step: 'checking' })}>
                Try again
              </button>
              <button className="ext-btn" onClick={() => void openLink('https://shadownotes.co')}>
                Download from shadownotes.co
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
