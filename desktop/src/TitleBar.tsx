import { useEffect, useState, type ReactNode } from 'react';
import { Minus, Square, Copy, X, PanelLeftClose, PanelLeftOpen } from 'lucide-react';
import { isPreview } from './vault';

type Win = Awaited<ReturnType<typeof loadWindow>>;
// The mark from public/logo.svg (the app icon).
const LOGO_PATH =
  'M13.5 10.5H11q-.213 0-.357-.143q-.143-.144-.143-.357t.143-.357Q10.787 9.5 11 9.5h2.5V7q0-.213.143-.357q.144-.143.357-.143t.357.143q.143.144.143.357v2.5H17q.213 0 .357.143q.143.144.143.357t-.143.357q-.144.143-.357.143h-2.5V13q0 .213-.143.357q-.144.143-.357.143t-.357-.143Q13.5 13.213 13.5 13v-2.5ZM4.615 21q-.69 0-1.152-.462Q3 20.075 3 19.385V8.615q0-.69.463-1.152Q3.925 7 4.615 7h2V4.615q0-.69.463-1.153Q7.54 3 8.23 3h11.154q.69 0 1.152.463q.463.462.463 1.152V15.77q0 .69-.463 1.153t-1.152.463H17v2q0 .69-.462 1.152q-.463.463-1.153.463H4.615Zm3.616-4.615h11.154q.23 0 .423-.193Q20 16 20 15.77V4.615q0-.23-.192-.423Q19.615 4 19.385 4H8.23q-.23 0-.422.192q-.193.193-.193.423V15.77q0 .231.193.423q.192.193.423.193Z';

const loadWindow = async () => (await import('@tauri-apps/api/window')).getCurrentWindow();

/**
 * The app draws its own title bar (the window has no Windows frame), so the logo
 * and name line up with the sidebar and the tabs sit in the bar, like Notepad.
 * Empty space in the bar drags the window; double-click maximises.
 */
export function TitleBar({
  children,
  sidebarHidden,
  onToggleSidebar,
}: {
  children: ReactNode;
  sidebarHidden: boolean;
  onToggleSidebar: () => void;
}) {
  const [win, setWin] = useState<Win | null>(null);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (isPreview) return;
    let unlisten: (() => void) | undefined;
    void loadWindow().then(async (w) => {
      setWin(w);
      setMaximized(await w.isMaximized());
      unlisten = await w.onResized(async () => setMaximized(await w.isMaximized()));
    });
    return () => unlisten?.();
  }, []);

  return (
    <header className="titlebar" data-tauri-drag-region>
      <div className="brand" data-tauri-drag-region>
        <svg className="logo" viewBox="0 0 24 24" width={20} height={20} aria-hidden data-tauri-drag-region>
          {/* The app icon's mark without its dark tile, so it reads on light and dark title bars. */}
          <path fill="currentColor" d={LOGO_PATH} />
        </svg>
        <span className="brand-name" data-tauri-drag-region>
          shadow notes
        </span>
        <button
          className="icon-btn side-toggle"
          onClick={onToggleSidebar}
          title={sidebarHidden ? 'Show sidebar (Ctrl+\\)' : 'Hide sidebar (Ctrl+\\)'}
          aria-label={sidebarHidden ? 'Show sidebar' : 'Hide sidebar'}
        >
          {sidebarHidden ? <PanelLeftOpen /> : <PanelLeftClose />}
        </button>
      </div>
      <div className="titlebar-tabs" data-tauri-drag-region>
        {children}
      </div>
      {win && (
        <div className="win-controls">
          <button aria-label="Minimise" title="Minimise" onClick={() => void win.minimize()}>
            <Minus />
          </button>
          <button
            aria-label={maximized ? 'Restore' : 'Maximise'}
            title={maximized ? 'Restore' : 'Maximise'}
            onClick={() => void win.toggleMaximize()}
          >
            {maximized ? <Copy className="restore" /> : <Square />}
          </button>
          <button className="close" aria-label="Close" title="Close" onClick={() => void win.close()}>
            <X />
          </button>
        </div>
      )}
    </header>
  );
}
