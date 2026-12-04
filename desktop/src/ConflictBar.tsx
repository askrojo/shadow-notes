import { vault, parentOf, titleOf } from './vault';

/** "Plan (conflict, Pixel 8).md" and "Plan (conflict 2, Pixel 8).md": sync's copy of a note changed on two devices at once. */
const COPY = /^(.*) \(conflict(?: \d+)?, (.+)\)\.md$/i;

export function conflictOf(path: string): { original: string; device: string } | null {
  const name = path.split('/').pop() ?? path;
  const m = COPY.exec(name);
  if (!m) return null;
  const dir = parentOf(path);
  return { original: `${dir ? dir + '/' : ''}${m[1]}.md`, device: m[2] };
}

/**
 * Shown over a note that was changed on two devices at once, in the same lines,
 * before they could sync. Sync keeps both versions; this lets the person pick.
 */
export function ConflictBar({
  path,
  notes,
  onOpen,
  onNotice,
  onBeforeChange,
}: {
  path: string;
  notes: string[];
  onOpen: (path: string) => void;
  onNotice: (text: string) => void;
  /** Saves the open note first. */
  onBeforeChange: () => Promise<unknown>;
}) {
  const copyOf = conflictOf(path);
  const copies = copyOf ? [] : notes.filter((n) => conflictOf(n)?.original === path);
  if (!copyOf && !copies.length) return null;

  const act = async (f: () => Promise<void>) => {
    try {
      await onBeforeChange();
      await f();
    } catch (e) {
      onNotice(String(e));
    }
  };

  if (copyOf) {
    const hasOriginal = notes.includes(copyOf.original);
    const useThis = () =>
      act(async () => {
        const text = await vault.read(path);
        if (hasOriginal) {
          // The version being replaced can be restored from the trash.
          await vault.trashCopy(copyOf.original, await vault.read(copyOf.original));
        }
        await vault.write(copyOf.original, text);
        await vault.remove(path);
        onOpen(copyOf.original);
        onNotice(`"${titleOf(copyOf.original)}" now has ${copyOf.device}'s version. The other one is in the trash.`);
      });
    const drop = () =>
      act(async () => {
        await vault.remove(path);
        if (hasOriginal) onOpen(copyOf.original);
        onNotice(`Kept the other version of "${titleOf(copyOf.original)}". This copy is in the trash.`);
      });
    return (
      <div className="clash sync-clash" role="status">
        <p>
          This is <b>{copyOf.device}</b>'s version of "{titleOf(copyOf.original)}". Both devices changed the same lines before they could
          sync, so both versions were kept.
        </p>
        <div className="clash-actions">
          <button onClick={() => void useThis()} title={`Put this text in "${titleOf(copyOf.original)}". The text there now goes to the trash.`}>
            Use this version
          </button>
          {hasOriginal && <button onClick={() => onOpen(copyOf.original)}>Open the other</button>}
          <button onClick={() => void drop()} title="Move this copy to the trash.">
            Delete this copy
          </button>
        </div>
      </div>
    );
  }

  const first = copies[0];
  const device = conflictOf(first)!.device;
  return (
    <div className="clash sync-clash" role="status">
      <p>
        <b>{device}</b> changed the same lines of this note at the same time. Its version is kept next to this one.
      </p>
      <div className="clash-actions">
        <button onClick={() => onOpen(first)}>See its version</button>
        <button
          onClick={() =>
            void act(async () => {
              for (const c of copies) await vault.remove(c);
              onNotice(`Kept this version. The other is in the trash.`);
            })
          }
          title="Move the other version to the trash."
        >
          Keep this one
        </button>
      </div>
    </div>
  );
}
