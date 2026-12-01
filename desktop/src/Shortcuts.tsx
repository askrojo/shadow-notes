import { useEffect } from 'react';
import { X } from 'lucide-react';

type Group = { title: string; items: [string, string][] };

const groups: Group[] = [
  {
    title: 'Notes',
    items: [
      ['New note', 'Ctrl N'],
      ['Find a note', 'Ctrl P'],
      ['Save now', 'Ctrl S'],
      ['Close tab', 'Ctrl W'],
      ['Next tab', 'Ctrl Tab'],
      ['Previous tab', 'Ctrl Shift Tab'],
      ['Hide or show sidebar', 'Ctrl \\'],
      ['Paste a screenshot as a new note', 'Ctrl V'],
      ['Rename in sidebar', 'F2'],
      ['Move to trash', 'Delete'],
      ['Pick several notes', 'Ctrl click / Shift click'],
      ['This list', 'Ctrl /'],
    ],
  },
  {
    title: 'Writing',
    items: [
      ['Bold, italic', 'Ctrl B, Ctrl I'],
      ['Strikethrough', 'Ctrl Shift S'],
      ['Inline code', 'Ctrl E'],
      ['Highlight', 'Ctrl Shift H'],
      ['Link', 'Ctrl K'],
      ['Open a link', 'Ctrl click'],
      ['Link to a note', '[['],
      ['Headings', '# ## ### then space'],
      ['Bullet, numbered list', '- or 1. then space'],
      ['Checklist', '[ ] then space'],
      ['Quote, code block', '> or ``` then space'],
      ['Undo, redo', 'Ctrl Z, Ctrl Y'],
    ],
  },
];

/** Every keyboard shortcut on one card. Ctrl+/ or Settings opens it. */
export function Shortcuts({ onClose }: { onClose: () => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [onClose]);

  return (
    <div className="overlay keys-overlay" onMouseDown={onClose}>
      <div className="palette keys-panel" role="dialog" aria-label="Keyboard shortcuts" onMouseDown={(e) => e.stopPropagation()}>
        <div className="ext-head">
          <h2>Keyboard shortcuts</h2>
          <button className="icon-btn" onClick={onClose} aria-label="Close">
            <X />
          </button>
        </div>
        <div className="keys-grid">
          {groups.map((g) => (
            <section key={g.title}>
              <h3>{g.title}</h3>
              <dl>
                {g.items.map(([what, keys]) => (
                  <div key={what}>
                    <dt>{what}</dt>
                    <dd>
                      {keys.split(' / ').map((k, i) => (
                        <span key={k}>
                          {i > 0 && <span className="keys-or">or</span>}
                          <kbd>{k}</kbd>
                        </span>
                      ))}
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
