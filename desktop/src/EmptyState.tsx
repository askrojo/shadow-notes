import { FilePlus, Search, FileText, ClipboardPaste } from 'lucide-react';
import { parentOf, titleOf } from './vault';

/** What shows when no note is open: start a note, find one, or pick up a recent one. */
export function EmptyState({
  recent,
  onNew,
  onSearch,
  onOpen,
}: {
  recent: string[];
  onNew: () => void;
  onSearch: () => void;
  onOpen: (path: string) => void;
}) {
  return (
    <div className="empty">
      <div className="empty-inner">
        <h2>No note open</h2>
        <p className="empty-lead">Start something new, or pick up where you left off.</p>
        <div className="empty-actions">
          <button className="empty-action" onClick={onNew}>
            <FilePlus aria-hidden />
            <span>New note</span>
            <kbd>Ctrl N</kbd>
          </button>
          <button className="empty-action" onClick={onSearch}>
            <Search aria-hidden />
            <span>Find a note</span>
            <kbd>Ctrl P</kbd>
          </button>
          <div className="empty-action static" title="Paste a screenshot with nothing open and it lands in a new note">
            <ClipboardPaste aria-hidden />
            <span>Paste a screenshot</span>
            <kbd>Ctrl V</kbd>
          </div>
        </div>
        {recent.length > 0 && (
          <>
            <p className="empty-label">Recent</p>
            <ul className="empty-recent">
              {recent.map((p) => (
                <li key={p}>
                  <button onClick={() => onOpen(p)}>
                    <FileText aria-hidden />
                    <span className="empty-name">{titleOf(p)}</span>
                    {parentOf(p) && <span className="empty-folder">{parentOf(p)}</span>}
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </div>
  );
}
