import { useEffect, useState } from 'react';
import { Copy, FolderOpen, Check, X } from 'lucide-react';
import { vault, openLink, type BrowserExtension as Status } from './vault';

/**
 * How to add the shadow notes extension to Chrome, Edge or Brave, and whether the
 * browser can reach the app. Opened from the settings menu.
 */
export function BrowserExtension({ onClose }: { onClose: () => void }) {
  const [status, setStatus] = useState<Status | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const load = () => vault.browserExtension().then(setStatus, (e) => setProblem(String(e)));
  useEffect(() => {
    void load();
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onClose();
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const copy = (what: string, text: string) => {
    void navigator.clipboard.writeText(text).then(() => {
      setCopied(what);
      setTimeout(() => setCopied((c) => (c === what ? null : c)), 1500);
    });
  };
  const reconnect = () => {
    setProblem(null);
    vault.connectBrowsers().then(load, (e) => setProblem(String(e)));
  };

  const connected = !!status?.browsers.length;
  return (
    <div className="overlay ext-overlay" onMouseDown={onClose}>
      <div className="palette ext-panel" role="dialog" aria-label="Save from your browser" onMouseDown={(e) => e.stopPropagation()}>
        <div className="ext-head">
          <h2>Save from your browser</h2>
          <button className="icon-btn" onClick={onClose} aria-label="Close">
            <X />
          </button>
        </div>
        <p className="ext-lead">
          Select text, or right-click a picture, GIF or video, and choose <b>Save to Shadow</b>. Everything from one article
          goes into one note in Inbox.
        </p>

        <div className={`ext-state${status ? (connected ? ' ok' : ' off') : ''}`}>
          <span className="ext-dot" />
          <span>
            {!status
              ? 'Checking…'
              : connected
                ? `${status.browsers.join(', ')} can save to shadow notes.`
                : 'No browser can reach shadow notes yet.'}
          </span>
          {status && !connected && (
            <button className="ext-btn" onClick={reconnect}>
              Set up again
            </button>
          )}
        </div>

        {status?.storeUrl ? (
          <>
            <button className="ext-btn primary" onClick={() => void openLink(status.storeUrl!)}>
              Get it from the Chrome Web Store
            </button>
            <p className="ext-note">
              Works in Chrome, Edge, Brave and Chromium and updates itself. Pin <b>Save to Shadow</b> to the toolbar: its button shows
              whether saving works.
            </p>
          </>
        ) : (
          <ol className="ext-steps">
            <li>
              <span>
                Open <code>chrome://extensions</code> (in Edge, <code>edge://extensions</code>) and turn on{' '}
                <b>Developer mode</b>.
              </span>
              <button className="ext-btn" onClick={() => copy('address', 'chrome://extensions')}>
                {copied === 'address' ? <Check /> : <Copy />}
                {copied === 'address' ? 'Copied' : 'Copy address'}
              </button>
            </li>
            <li>
              <span>
                Click <b>Load unpacked</b> and choose this folder:
                <code className="ext-path">{status?.extensionFolder ?? 'the extension folder in the shadow notes install folder'}</code>
              </span>
              {status?.extensionFolder && (
                <span className="ext-row">
                  <button className="ext-btn" onClick={() => vault.showExtensionFolder().catch((e) => setProblem(String(e)))}>
                    <FolderOpen />
                    Show folder
                  </button>
                  <button className="ext-btn" onClick={() => copy('path', status.extensionFolder!)}>
                    {copied === 'path' ? <Check /> : <Copy />}
                    {copied === 'path' ? 'Copied' : 'Copy path'}
                  </button>
                </span>
              )}
            </li>
            <li>
              <span>Pin shadow notes to the toolbar. Its button shows whether saving works.</span>
            </li>
          </ol>
        )}
        {status && !status.storeUrl && (
          <p className="ext-note">
            This folder is part of shadow notes, so it doesn't disappear. Chrome only runs it while Developer mode is on.
          </p>
        )}
        {problem && <p className="ext-problem">{problem}</p>}
      </div>
    </div>
  );
}
