import { Plus, X } from 'lucide-react';
import { titleOf, parentOf } from './vault';

type Props = {
  tabs: string[];
  active: string | null;
  /** Notes changed outside the app since they were last opened. */
  changed: Set<string>;
  onSelect: (path: string) => void;
  onClose: (path: string) => void;
  onNew: () => void;
};

/** One tab per open note. Middle-click or × closes; Ctrl+Tab switches. */
export function Tabs({ tabs, active, changed, onSelect, onClose, onNew }: Props) {
  return (
    <div className="tabs" role="tablist" data-tauri-drag-region>
      {tabs.map((p) => (
        <div
          key={p}
          role="tab"
          aria-selected={p === active}
          className={`tab${p === active ? ' on' : ''}`}
          title={changed.has(p) ? `${p}\nChanged outside the app` : p}
          onMouseDown={(e) => {
            if (e.button === 1) {
              e.preventDefault();
              onClose(p);
            }
          }}
          onClick={() => onSelect(p)}
        >
          <span className="tab-name">{titleOf(p)}</span>
          {changed.has(p) && <span className="changed-dot" aria-label="changed outside the app" />}
          {parentOf(p) && tabs.some((o) => o !== p && titleOf(o) === titleOf(p)) && (
            <span className="tab-folder">{parentOf(p)}</span>
          )}
          <button
            className="tab-close"
            aria-label={`Close ${titleOf(p)}`}
            title="Close (Ctrl+W)"
            onClick={(e) => {
              e.stopPropagation();
              onClose(p);
            }}
          >
            <X />
          </button>
        </div>
      ))}
      <button className="tab-new" title="New note (Ctrl+N)" aria-label="New note" onClick={onNew}>
        <Plus />
      </button>
    </div>
  );
}
