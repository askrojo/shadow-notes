// Search on the phone (plan M6, mockup 6): a field with Back and Clear, how many
// notes match, then each note with its title, a line around the match (the words
// marked), when it changed and its folder. On wide screens it fills the left pane
// and the note opens beside it. Every word must be in the title or the text.

import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, SearchX, X } from 'lucide-react';
import { vault, type Hit } from '../vault';
import { countNotes, highlight, isInbox, parentOf, rowTime, titleOf } from './layout';

type State = { query: string; hits: Hit[] } | { query: string; error: string } | null;

export function Marked({ text, query }: { text: string; query: string }) {
  return (
    <>
      {highlight(text, query).map((p, i) => (p.hit ? <mark key={i}>{p.text}</mark> : <span key={i}>{p.text}</span>))}
    </>
  );
}

export default function PhoneSearch({
  query,
  onQuery,
  onOpen,
  onClose,
  selected,
  now,
}: {
  query: string;
  onQuery: (q: string) => void;
  onOpen: (path: string) => void;
  onClose: () => void;
  selected: string | null;
  now: number;
}) {
  const [state, setState] = useState<State>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const q = query.trim();

  useEffect(() => {
    if (!q) {
      setState(null);
      setBusy(false);
      return;
    }
    let live = true;
    setBusy(true);
    const t = window.setTimeout(
      () =>
        vault.search(q).then(
          (hits) => {
            if (!live) return;
            setState({ query: q, hits });
            setBusy(false);
          },
          (e) => {
            if (!live) return;
            setState({ query: q, error: String(e) });
            setBusy(false);
          },
        ),
      120,
    );
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [q]);

  // The keyboard comes up with the field (a returning search keeps its words). Without
  // scrolling: Android 11's WebView scrolled the whole page up under the status bar when
  // search opened during start-up (the launcher's Search shortcut, plan M9).
  useEffect(() => {
    const t = window.setTimeout(() => {
      input.current?.focus({ preventScroll: true });
      if (window.scrollY) window.scrollTo(0, 0);
    }, 50);
    return () => window.clearTimeout(t);
  }, []);

  const hits = state && 'hits' in state ? state.hits : null;
  return (
    <div className="ph-searching" data-test="search">
      <div className="ph-top">
        <div className="ph-search ph-sfield">
          <button className="ph-icon" aria-label="Close search" onClick={onClose}>
            <ArrowLeft />
          </button>
          <input
            ref={input}
            className="ph-sinput"
            type="search"
            enterKeyHint="search"
            autoComplete="off"
            spellCheck={false}
            placeholder="Search notes"
            aria-label="Search notes"
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') onClose();
              if (e.key === 'Enter' && hits?.[0]) {
                input.current?.blur();
                onOpen(hits[0].path);
              }
            }}
          />
          {query && (
            <button
              className="ph-icon"
              aria-label="Clear"
              onClick={() => {
                onQuery('');
                input.current?.focus();
              }}
            >
              <X />
            </button>
          )}
        </div>
      </div>
      {!q ? (
        <div className="ph-empty" data-test="search-idle">
          <span>Search the titles and text of every note.</span>
        </div>
      ) : state && 'error' in state ? (
        <div className="ph-empty" role="alert">
          <b>Can't search your notes</b>
          <span>{state.error}</span>
        </div>
      ) : !hits || (busy && state?.query !== q && !hits.length) ? (
        <div className="ph-empty" aria-busy data-test="search-busy">
          <span>Searching…</span>
        </div>
      ) : hits.length === 0 ? (
        <div className="ph-empty" data-test="no-results">
          <SearchX className="ph-big" aria-hidden />
          <b>No notes match “{state!.query}”</b>
          <span>Check the spelling, or try fewer words.</span>
        </div>
      ) : (
        <>
          <div className="ph-count" role="status" data-test="count">
            {countNotes(hits.length)}
          </div>
          <div className="ph-list ph-results" role="list" data-test="results">
            {hits.map((h) => {
              const folder = parentOf(h.path);
              return (
                <div key={h.path} role="listitem">
                  <div
                    className={`ph-row ph-srow${selected === h.path ? ' sel' : ''}`}
                    role="button"
                    tabIndex={0}
                    data-path={h.path}
                    aria-label={`${titleOf(h.path)}${folder ? `, in ${folder}` : ''}`}
                    onClick={() => onOpen(h.path)}
                    onKeyDown={(e) => e.key === 'Enter' && onOpen(h.path)}
                  >
                    <div className="t">
                      <b>
                        <Marked text={h.title} query={state!.query} />
                      </b>
                      {h.modified !== undefined && <span>{rowTime(h.modified, now)}</span>}
                    </div>
                    {h.snippet && (
                      <div className="x">
                        <Marked text={h.snippet} query={state!.query} />
                      </div>
                    )}
                    {folder && <span className={`ph-tag${isInbox(folder) ? ' in' : ''}`}>{folder.split('/').pop()}</span>}
                  </div>
                </div>
              );
            })}
          </div>
        </>
      )}
    </div>
  );
}
