import { useEffect, useRef, useState } from 'react';
import {
  ChevronRight,
  FileText,
  Folder,
  FolderOpen,
  FilePlus,
  FolderPlus,
  MoreHorizontal,
  Pencil,
  Search,
  Trash2,
  Bot,
  Plus,
  X,
} from 'lucide-react';
import { isInboxFolder, parentOf, type Entry, type Trashed } from './vault';
import { SidebarFooter } from './SidebarFooter';

type Props = {
  tree: Entry[];
  openPath: string | null;
  expanded: Set<string>;
  onOpen: (path: string) => void;
  onToggle: (path: string) => void;
  onSearch: () => void;
  onNewNote: (folder?: string) => void;
  onNewFolder: (folder?: string) => void;
  onRename: (path: string, name: string) => void;
  onMove: (paths: string[], folder: string) => void;
  onDelete: (paths: string[]) => void;
  trash: Trashed[];
  trashOpen: boolean;
  onToggleTrash: () => void;
  onRestore: (id: string) => void;
  onDeleteForever: (id: string) => void;
  onEmptyTrash: () => void;
  /** A folder that was just created: its name opens for typing. */
  justCreated: { path: string } | null;
  /** Notes changed outside the app (by an agent, usually) since they were last opened. */
  changed: Set<string>;
  /** Shows the welcome tour again. */
  onShowWelcome: () => void;
  onShowShortcuts: () => void;
  onCheckUpdates: () => void;
  onShowSync: () => void;
  updateReady: string | null;
};

const DRAG_TYPE = 'application/x-shadow-path';
/** How far each folder level is indented, in pixels. */
const INDENT = 23;
const isAgentFile = (p: string) => /^(AGENTS|CLAUDE)\.md$/i.test(p);

type Menu = { entry: Entry; x: number; y: number };

const isUnder = (path: string, dir: string) => path === dir || path.startsWith(dir + '/');

// Whether "For your agents" is open, remembered between launches. Folded until opened.
const AGENTS_KEY = 'shadow.agentsOpen';
function loadAgentsOpen(): boolean {
  try {
    return localStorage.getItem(AGENTS_KEY) === '1';
  } catch {
    return false;
  }
}

export function Sidebar(p: Props) {
  const [editing, setEditing] = useState<string | null>(null);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const dragging = useRef<string[] | null>(null);
  // Rows picked with Ctrl+click or Shift+click, to drag or delete together.
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const anchor = useRef<string | null>(null);
  // Where the mouse went down on a row. A click whose mouse moves a few pixels
  // becomes a drag in the browser; these let such a click still count as a click.
  const press = useRef<{ path: string; x: number; y: number; ctrl: boolean; shift: boolean } | null>(null);
  // Set when a drag was turned back into a click, so the click that may follow is not counted twice.
  const handled = useRef<string | null>(null);
  const clearSelection = () => setSelected(new Set());
  const [agentsOpen, setAgentsOpen] = useState(loadAgentsOpen);
  const toggleAgents = () =>
    setAgentsOpen((o) => {
      try {
        localStorage.setItem(AGENTS_KEY, o ? '0' : '1');
      } catch {
        /* storage unavailable: the choice just won't be remembered */
      }
      return !o;
    });

  // Rows in the order they show on screen, for Shift+click ranges.
  const visible: string[] = [];
  const walk = (es: Entry[]) =>
    es.forEach((e) => {
      visible.push(e.path);
      if (e.kind === 'folder' && p.expanded.has(e.path) && e.children) walk(e.children);
    });
  walk(p.tree.filter((e) => !isAgentFile(e.path)));
  if (agentsOpen) walk(p.tree.filter((e) => isAgentFile(e.path)));
  // Paths can go stale after a rename, move or delete; only count rows still on screen.
  const picked = visible.filter((v) => selected.has(v));

  useEffect(() => {
    if (!selected.size) return;
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') clearSelection();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [selected]);

  /** Ctrl+click adds or removes a row; Shift+click selects every row from the last one clicked. */
  const pick = (path: string, range: boolean) => {
    const base = selected.size ? new Set(picked) : new Set(p.openPath && visible.includes(p.openPath) ? [p.openPath] : []);
    if (range) {
      const from = visible.indexOf(anchor.current ?? p.openPath ?? path);
      const to = visible.indexOf(path);
      const [a, b] = from < 0 ? [to, to] : [Math.min(from, to), Math.max(from, to)];
      setSelected(new Set(visible.slice(a, b + 1)));
      return;
    }
    if (!base.delete(path)) base.add(path);
    anchor.current = path;
    setSelected(base);
  };

  /** What a drag or Delete acts on: the whole selection if the row is part of it. */
  const itemsFor = (path: string) => (selected.has(path) && picked.length > 1 ? picked : [path]);

  // A new folder starts with its name selected, ready to type.
  useEffect(() => {
    if (p.justCreated) setEditing(p.justCreated.path);
  }, [p.justCreated]);

  const canDropInto = (folder: string) => {
    const items = dragging.current;
    return !!items && items.every((s) => !isUnder(folder, s)) && items.some((s) => parentOf(s) !== folder);
  };
  const dropped = (ev: React.DragEvent) => {
    const data = ev.dataTransfer.getData(DRAG_TYPE);
    return data ? data.split('\n') : dragging.current;
  };
  /** True if the mouse is still about where it went down: a click that wobbled, not a drag. */
  const nearPress = (ev: React.DragEvent) => {
    const pr = press.current;
    return !!pr && Math.hypot(ev.clientX - pr.x, ev.clientY - pr.y) < 12;
  };
  const dropProps = (folder: string) => ({
    onDragOver: (ev: React.DragEvent) => {
      if (!canDropInto(folder)) {
        // Over the folder the items are already in: no drop here, and not in the
        // folder around it either (that used to move a note to the top level).
        ev.stopPropagation();
        return;
      }
      ev.preventDefault();
      ev.stopPropagation();
      ev.dataTransfer.dropEffect = 'move';
      setDropTarget(folder);
    },
    onDragLeave: (ev: React.DragEvent) => {
      if (!ev.currentTarget.contains(ev.relatedTarget as Node)) setDropTarget((t) => (t === folder ? null : t));
    },
    onDrop: (ev: React.DragEvent) => {
      ev.preventDefault();
      ev.stopPropagation();
      const items = dropped(ev);
      setDropTarget(null);
      if (items && canDropInto(folder) && !nearPress(ev)) {
        p.onMove(items, folder);
        clearSelection();
      }
    },
  });

  const openMenu = (entry: Entry, x: number, y: number) => setMenu({ entry, x, y });

  const TRASH = '\0trash';
  const trashDropProps = {
    onDragOver: (ev: React.DragEvent) => {
      if (!dragging.current) return;
      ev.preventDefault();
      ev.dataTransfer.dropEffect = 'move';
      setDropTarget(TRASH);
    },
    onDragLeave: () => setDropTarget((t) => (t === TRASH ? null : t)),
    onDrop: (ev: React.DragEvent) => {
      ev.preventDefault();
      const items = dropped(ev);
      setDropTarget(null);
      if (items && !nearPress(ev)) {
        p.onDelete(items);
        clearSelection();
      }
    },
  };

  /** A plain click on a row: open the note, or open or close the folder. */
  const activate = (e: Entry) => {
    anchor.current = e.path;
    if (selected.size) clearSelection();
    if (e.kind === 'folder') p.onToggle(e.path);
    else p.onOpen(e.path);
  };

  const row = (e: Entry, depth: number) => {
    const isFolder = e.kind === 'folder';
    const open = isFolder && p.expanded.has(e.path);
    const active = !isFolder && p.openPath === e.path;
    const label = isFolder ? e.name : e.name.replace(/\.md$/i, '');
    const Icon = isFolder ? (open ? FolderOpen : Folder) : isAgentFile(e.path) ? Bot : FileText;
    // A dot on a changed note, and on a closed folder that has one inside.
    const marked = isFolder ? !open && [...p.changed].some((c) => c.startsWith(e.path + '/')) : p.changed.has(e.path);
    return (
      <li key={e.path} {...(isFolder ? dropProps(e.path) : {})}>
        <div
          className={`row${active ? ' active' : ''}${selected.has(e.path) ? ' selected' : ''}${dropTarget === e.path ? ' drop' : ''}${menu?.entry.path === e.path ? ' menu-open' : ''}`}
          aria-selected={selected.has(e.path)}
          style={{ paddingLeft: 6 + depth * INDENT }}
          title={
            (isAgentFile(e.path) ? `${e.path}: instructions your coding agents read first` : e.path) +
            (marked ? (isFolder ? '\nHas notes changed outside the app' : '\nChanged outside the app') : '')
          }
          draggable={editing !== e.path}
          onMouseDown={(ev) => {
            handled.current = null;
            if (ev.button === 0)
              press.current = { path: e.path, x: ev.clientX, y: ev.clientY, ctrl: ev.ctrlKey || ev.metaKey, shift: ev.shiftKey };
          }}
          onDragStart={(ev) => {
            const pr = press.current;
            if (pr?.path === e.path && (pr.ctrl || pr.shift)) {
              // Ctrl+click and Shift+click pick rows. A wobble of the mouse while
              // clicking must not turn that into a drag and lose the pick.
              ev.preventDefault();
              handled.current = e.path;
              pick(e.path, pr.shift);
              return;
            }
            const items = itemsFor(e.path);
            if (items.length === 1 && selected.size) clearSelection();
            dragging.current = items;
            ev.dataTransfer.setData(DRAG_TYPE, items.join('\n'));
            ev.dataTransfer.effectAllowed = 'move';
            if (items.length > 1) {
              // Show how many are being dragged instead of a picture of one row.
              const ghost = document.createElement('div');
              ghost.className = 'drag-ghost';
              ghost.textContent = `${items.length} items`;
              document.body.appendChild(ghost);
              ev.dataTransfer.setDragImage(ghost, 14, 14);
              window.setTimeout(() => ghost.remove(), 0);
            }
          }}
          onDragEnd={(ev) => {
            dragging.current = null;
            setDropTarget(null);
            // Let go a few pixels from where it started (any drop there is ignored): that was a click.
            if (press.current?.path === e.path && nearPress(ev)) {
              handled.current = e.path;
              activate(e);
            }
          }}
          onClick={(ev) => {
            if (handled.current === e.path) {
              handled.current = null;
              return;
            }
            if (ev.shiftKey || ev.ctrlKey || ev.metaKey) return pick(e.path, ev.shiftKey);
            activate(e);
          }}
          onDoubleClick={() => setEditing(e.path)}
          onContextMenu={(ev) => {
            ev.preventDefault();
            openMenu(e, ev.clientX, ev.clientY);
          }}
          onKeyDown={(ev) => {
            if (ev.key === 'F2') setEditing(e.path);
            if (ev.key === 'Delete') {
              p.onDelete(itemsFor(e.path));
              clearSelection();
            }
            if (ev.key === 'Enter') isFolder ? p.onToggle(e.path) : p.onOpen(e.path);
          }}
          tabIndex={0}
        >
          <span className={`chev${open ? ' open' : ''}`} aria-hidden>
            {isFolder && <ChevronRight />}
          </span>
          <Icon className={`icon ${e.kind}`} aria-hidden />
          {editing === e.path ? (
            <input
              className="rename"
              autoFocus
              defaultValue={label}
              onClick={(ev) => ev.stopPropagation()}
              onFocus={(ev) => ev.currentTarget.select()}
              onBlur={(ev) => {
                setEditing(null);
                const v = ev.currentTarget.value.trim();
                if (v && v !== label) p.onRename(e.path, v);
              }}
              onKeyDown={(ev) => {
                ev.stopPropagation();
                if (ev.key === 'Enter') ev.currentTarget.blur();
                if (ev.key === 'Escape') {
                  ev.currentTarget.value = label;
                  ev.currentTarget.blur();
                }
              }}
            />
          ) : (
            <span className={`name ${e.kind}`}>{label}</span>
          )}
          {marked && editing !== e.path && <span className="changed-dot" aria-label="changed outside the app" />}
          {isFolder && (
            <button
              className="row-action"
              title={`New note in ${label}`}
              aria-label={`New note in ${label}`}
              onClick={(ev) => {
                ev.stopPropagation();
                p.onNewNote(e.path);
              }}
            >
              <Plus />
            </button>
          )}
          <button
            className="row-action"
            title="More"
            aria-label={`More actions for ${label}`}
            onClick={(ev) => {
              ev.stopPropagation();
              const r = ev.currentTarget.getBoundingClientRect();
              openMenu(e, r.left, r.bottom + 2);
            }}
          >
            <MoreHorizontal />
          </button>
        </div>
        {open && e.children && e.children.length > 0 && (
          // The guide line sits under this folder's arrow: row margin + padding + half the arrow.
          <ul className="children" style={{ '--guide-x': `${8 + 6 + depth * INDENT + 7}px` } as React.CSSProperties}>
            {e.children.map((c) => row(c, depth + 1))}
          </ul>
        )}
      </li>
    );
  };

  return (
    <nav className="sidebar">
      <div className="sidebar-head">
        <button className="search-btn" onClick={p.onSearch} title="Find a note (Ctrl+P)">
          <Search aria-hidden />
          <span>Search</span>
          <kbd>Ctrl P</kbd>
        </button>
        <div className="head-actions">
          <button className="new-btn primary" onClick={() => p.onNewNote()} title="New note (Ctrl+N)">
            <FilePlus aria-hidden />
            <span className="btn-label">New note</span>
          </button>
          <button className="new-btn secondary" onClick={() => p.onNewFolder()} title="New folder" aria-label="New folder">
            <FolderPlus aria-hidden />
            <span className="btn-label">New folder</span>
          </button>
        </div>
      </div>
      <ul className={`tree${dropTarget === '' ? ' drop' : ''}`} {...dropProps('')}>
        {p.tree.filter((e) => !isAgentFile(e.path)).map((e) => row(e, 0))}
      </ul>
      {picked.length > 0 && (
        <div className="selection-bar" role="status">
          <span title="Drag them to Trash or into a folder">{picked.length} selected</span>
          <button
            className="danger"
            onClick={() => {
              p.onDelete(picked);
              clearSelection();
            }}
          >
            <Trash2 aria-hidden />
            Move to trash
          </button>
          <button className="icon-btn" title="Clear selection (Esc)" aria-label="Clear selection" onClick={clearSelection}>
            <X aria-hidden />
          </button>
        </div>
      )}
      {p.tree.some((e) => isAgentFile(e.path)) && (
        <div className={`agent-files${agentsOpen ? ' open' : ''}`}>
          <button
            className="section-label section-toggle"
            onClick={toggleAgents}
            aria-expanded={agentsOpen}
            title="Your coding agents read these first. Edit them to tell agents how to treat your notes."
          >
            <span className={`chev${agentsOpen ? ' open' : ''}`} aria-hidden>
              <ChevronRight />
            </span>
            For your agents
          </button>
          <div className={`collapse${agentsOpen ? ' open' : ''}`} inert={!agentsOpen}>
            <ul className="tree-plain">{p.tree.filter((e) => isAgentFile(e.path)).map((e) => row(e, 0))}</ul>
          </div>
        </div>
      )}
      <SidebarFooter
        trash={p.trash}
        open={p.trashOpen}
        onToggle={p.onToggleTrash}
        dropActive={dropTarget === TRASH}
        dropProps={trashDropProps}
        onRestore={p.onRestore}
        onDeleteForever={p.onDeleteForever}
        onEmpty={p.onEmptyTrash}
        onShowWelcome={p.onShowWelcome}
        onShowShortcuts={p.onShowShortcuts}
        onCheckUpdates={p.onCheckUpdates}
        onShowSync={p.onShowSync}
        updateReady={p.updateReady}
      />
      {menu && (
        <RowMenu
          menu={menu}
          onClose={() => setMenu(null)}
          onRename={() => setEditing(menu.entry.path)}
          onNewFolder={() => p.onNewFolder(menu.entry.path)}
          onMoveToTop={parentOf(menu.entry.path) ? () => p.onMove([menu.entry.path], '') : undefined}
          onDelete={isInboxFolder(menu.entry.path) ? undefined : () => p.onDelete([menu.entry.path])}
        />
      )}
    </nav>
  );
}

function RowMenu(props: {
  menu: Menu;
  onClose: () => void;
  onRename: () => void;
  onNewFolder: () => void;
  onMoveToTop?: () => void;
  /** Left out for the Inbox, which can't be deleted. */
  onDelete?: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const { entry, x, y } = props.menu;
  const isFolder = entry.kind === 'folder';

  useEffect(() => {
    const close = (ev: Event) => {
      if (ev instanceof KeyboardEvent ? ev.key === 'Escape' : !ref.current?.contains(ev.target as Node)) props.onClose();
    };
    window.addEventListener('mousedown', close);
    window.addEventListener('keydown', close);
    window.addEventListener('blur', props.onClose);
    return () => {
      window.removeEventListener('mousedown', close);
      window.removeEventListener('keydown', close);
      window.removeEventListener('blur', props.onClose);
    };
  }, [props]);

  const item = (label: string, Icon: typeof Pencil, action: () => void, danger = false) => (
    <button
      role="menuitem"
      className={danger ? 'danger' : ''}
      onClick={() => {
        props.onClose();
        action();
      }}
    >
      <Icon aria-hidden />
      {label}
    </button>
  );

  // Keep the menu on screen.
  const left = Math.min(x, window.innerWidth - 200);
  const top = Math.min(y, window.innerHeight - 190);
  return (
    <div className="menu" role="menu" ref={ref} style={{ left, top }}>
      {isFolder && item('New subfolder', FolderPlus, props.onNewFolder)}
      {item('Rename', Pencil, props.onRename)}
      {props.onMoveToTop && item('Move to top level', Folder, props.onMoveToTop)}
      {props.onDelete && item('Move to trash', Trash2, props.onDelete, true)}
    </div>
  );
}
