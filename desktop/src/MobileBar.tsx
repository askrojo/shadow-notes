import { Menu, Search, SquarePen } from 'lucide-react';

/**
 * The phone's top bar, in place of the desktop title bar and tabs: the sidebar
 * button, where the open note lives, search and a new note.
 */
export function MobileBar({
  place,
  marked,
  onMenu,
  onSearch,
  onNew,
}: {
  /** The open note's folder, or nothing. */
  place: string;
  /** Some note was changed by an agent or another device and not opened yet. */
  marked: boolean;
  onMenu: () => void;
  onSearch: () => void;
  onNew: () => void;
}) {
  return (
    <header className="mobile-bar">
      <button className="icon-btn mobile-menu" onClick={onMenu} aria-label="Show notes and folders">
        <Menu />
        {marked && <span className="mobile-dot" aria-hidden />}
      </button>
      <span className="mobile-place">{place || 'shadow notes'}</span>
      <button className="icon-btn" onClick={onSearch} aria-label="Search notes">
        <Search />
      </button>
      <button className="icon-btn" onClick={onNew} aria-label="New note">
        <SquarePen />
      </button>
    </header>
  );
}
