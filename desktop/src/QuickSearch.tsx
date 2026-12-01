import { useEffect, useRef, useState } from 'react';
import { FileText, Search } from 'lucide-react';
import { vault, parentOf, type Hit } from './vault';

/** Ctrl+P: type to find a note by name or by what it says, Enter to open it. */
export function QuickSearch({ onOpen, onClose }: { onOpen: (path: string) => void; onClose: () => void }) {
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<Hit[]>([]);
  const [sel, setSel] = useState(0);
  const list = useRef<HTMLUListElement>(null);

  useEffect(() => {
    let live = true;
    const t = window.setTimeout(
      () =>
        vault.search(query).then(
          (h) => {
            if (!live) return;
            setHits(h);
            setSel(0);
          },
          () => live && setHits([]),
        ),
      query ? 80 : 0,
    );
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [query]);

  useEffect(() => {
    list.current?.children[sel]?.scrollIntoView({ block: 'nearest' });
  }, [sel]);

  const choose = (h: Hit | undefined) => {
    if (!h) return;
    onOpen(h.path);
    onClose();
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div className="palette" role="dialog" aria-label="Find a note" onMouseDown={(e) => e.stopPropagation()}>
        <div className="palette-input">
          <Search aria-hidden />
          <input
            autoFocus
            value={query}
            placeholder="Find a note by name or text"
            aria-label="Search notes"
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') {
                e.preventDefault();
                setSel((i) => Math.min(i + 1, hits.length - 1));
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                setSel((i) => Math.max(i - 1, 0));
              } else if (e.key === 'Enter') {
                e.preventDefault();
                choose(hits[sel]);
              } else if (e.key === 'Escape') {
                e.preventDefault();
                onClose();
              }
            }}
          />
        </div>
        <ul className="palette-list" ref={list} role="listbox">
          {hits.map((h, i) => (
            <li
              key={h.path}
              role="option"
              aria-selected={i === sel}
              className={i === sel ? 'sel' : ''}
              onMouseMove={() => setSel(i)}
              onClick={() => choose(h)}
            >
              <FileText aria-hidden />
              <div className="hit">
                <div className="hit-title">
                  {h.title}
                  {parentOf(h.path) && <span className="hit-folder">{parentOf(h.path)}</span>}
                </div>
                {h.snippet && <div className="hit-snippet">{h.snippet}</div>}
              </div>
            </li>
          ))}
          {hits.length === 0 && <li className="none">{query ? 'No notes match.' : 'No notes yet.'}</li>}
        </ul>
      </div>
    </div>
  );
}
