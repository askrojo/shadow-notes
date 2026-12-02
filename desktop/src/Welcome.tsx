import { useEffect, useState, type ReactNode } from 'react';
import { ArrowRight, FileText, Folder, Globe, Image, Laptop, Share2, Smartphone, Trash2, Wifi, X } from 'lucide-react';
import { isMobile } from './platform';

// Shown once, the first time the app opens. Settings can show it again.
const SEEN_KEY = 'shadow.welcomed';

export function welcomeSeen(): boolean {
  try {
    return localStorage.getItem(SEEN_KEY) === '1';
  } catch {
    return true;
  }
}

function markSeen() {
  try {
    localStorage.setItem(SEEN_KEY, '1');
  } catch {
    /* storage unavailable: it may show again next time */
  }
}

type Step = { title: string; text: ReactNode; scene: ReactNode; sync?: boolean };

const desktopSteps: Step[] = [
  {
    title: 'Your notes are plain files',
    text: (
      <>
        Everything you write is a <b>.md</b> file in one <b>Shadow</b> folder on your computer. No account and no cloud, so
        your notes stay yours.
      </>
    ),
    scene: <FilesScene />,
  },
  {
    title: 'Write, paste, keep',
    text: <>Type freely, or paste screenshots, links and files straight into a note. Pictures are kept next to your notes.</>,
    scene: <PasteScene />,
  },
  {
    title: 'Drag to organise',
    text: (
      <>
        Drag notes into folders. Drag one onto <b>Trash</b> to delete it, and restore it from there if you change your mind.
      </>
    ),
    scene: <DragScene />,
  },
  {
    title: 'Save from your browser',
    text: (
      <>
        Highlight text on any page and choose <b>Save to Shadow</b>. It lands in Inbox with a link back to the page. Set it
        up from Settings, Browser extension.
      </>
    ),
    scene: <BrowserScene />,
  },
  {
    title: 'Let your agent tidy up',
    text: (
      <>
        Point Claude Code, Codex, Gemini or Antigravity at your <b>Shadow</b> folder and ask it to sort your notes. Notes it
        changed get a blue dot.
      </>
    ),
    scene: <AgentScene />,
  },
  {
    title: 'Sync with your phone',
    text: (
      <>
        Pair your phone once and your notes copy across whenever both are on the same Wi-Fi. Straight between your devices: no cloud,
        no account.
      </>
    ),
    scene: <SyncScene />,
    sync: true,
  },
];

const mobileSteps: Step[] = [
  {
    title: 'Your notes are plain files',
    text: (
      <>
        Everything you write is a <b>.md</b> file in the <b>Shadow</b> folder in your phone's Documents. No account and no cloud, so
        your notes stay yours.
      </>
    ),
    scene: <FilesScene />,
  },
  {
    title: 'Share from any app',
    text: (
      <>
        Select text in Chrome or any app, tap <b>Share</b>, then <b>shadow notes</b>. It lands in Inbox with a link back. Highlights
        from the same page go into one note.
      </>
    ),
    scene: <ShareScene />,
  },
  {
    title: 'Sync with your computer',
    text: (
      <>
        Install shadow notes on your computer and pair it once. Your notes copy across whenever both are on the same Wi-Fi, or your
        phone's hotspot. No cloud.
      </>
    ),
    scene: <SyncScene />,
    sync: true,
  },
];

const steps = isMobile ? mobileSteps : desktopSteps;

/** A short animated tour of what the app does, shown on first run. */
export function Welcome({ onClose, onSync }: { onClose: () => void; onSync?: () => void }) {
  const [at, setAt] = useState(0);
  const last = at === steps.length - 1;
  const done = () => {
    markSeen();
    onClose();
  };
  const next = () => (last ? done() : setAt(at + 1));
  const back = () => setAt(Math.max(0, at - 1));

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') done();
      else if (e.key === 'ArrowRight') next();
      else if (e.key === 'ArrowLeft') back();
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  });

  const step = steps[at];
  return (
    <div className="overlay welcome-overlay">
      <div className="palette welcome" role="dialog" aria-modal="true" aria-label="Welcome to shadow notes">
        <button className="icon-btn welcome-skip" onClick={done} title="Skip the tour (Esc)" aria-label="Skip the tour">
          <X />
        </button>
        {/* Keyed by step, so the scene's animation starts over each time. */}
        <div className="welcome-stage" key={at} aria-hidden>
          {step.scene}
        </div>
        <div className="welcome-body" key={`t${at}`}>
          <p className="welcome-count">
            {at + 1} of {steps.length}
          </p>
          <h2>{step.title}</h2>
          <p className="welcome-text">{step.text}</p>
          {step.sync && onSync && (
            <button
              className="ext-btn welcome-sync"
              onClick={() => {
                done();
                onSync();
              }}
            >
              <Wifi aria-hidden />
              Pair a device now
            </button>
          )}
        </div>
        <div className="welcome-foot">
          <div className="welcome-dots" role="tablist" aria-label="Steps">
            {steps.map((s, i) => (
              <button
                key={s.title}
                role="tab"
                aria-selected={i === at}
                aria-label={`Step ${i + 1}: ${s.title}`}
                className={i === at ? 'on' : ''}
                onClick={() => setAt(i)}
              />
            ))}
          </div>
          {at > 0 && (
            <button className="welcome-btn" onClick={back}>
              Back
            </button>
          )}
          <button className="welcome-btn primary" onClick={next} autoFocus>
            {last ? 'Start writing' : 'Next'}
          </button>
        </div>
      </div>
    </div>
  );
}

/* The scenes: small drawings of the app made from boxes and lines, animated with CSS. */

function FilesScene() {
  return (
    <div className="sc sc-files">
      <div className="mini-card mini-note">
        <div className="ln title" />
        <div className="ln type" style={{ '--w': '86%' } as React.CSSProperties} />
        <div className="ln type d2" style={{ '--w': '64%' } as React.CSSProperties} />
        <div className="ln type d3" style={{ '--w': '74%' } as React.CSSProperties} />
      </div>
      <ArrowRight className="sc-arrow" />
      <div className="mini-card mini-folder">
        <div className="mini-head">
          <Folder className="accent" /> Shadow
        </div>
        <div className="mini-file f1">
          <FileText /> Ideas.md
        </div>
        <div className="mini-file f2">
          <FileText /> Reading list.md
        </div>
        <div className="mini-file f3">
          <FileText /> Trip plan.md
        </div>
      </div>
    </div>
  );
}

function PasteScene() {
  return (
    <div className="sc sc-paste">
      <div className="mini-card mini-doc">
        <div className="ln title" />
        <div className="ln" style={{ width: '88%' }} />
        <div className="ln" style={{ width: '70%' }} />
        <div className="mini-shot">
          <Image />
        </div>
        <div className="mini-link">
          <Globe />
          <span>
            <i className="ln" style={{ width: '80%' }} />
            <i className="ln faint" style={{ width: '55%' }} />
          </span>
        </div>
      </div>
      <kbd className="sc-key">Ctrl V</kbd>
    </div>
  );
}

function DragScene() {
  return (
    <div className="sc sc-drag">
      <div className="mini-card mini-side">
        <div className="mini-row r-proj">
          <Folder className="accent" /> Projects
        </div>
        <div className="mini-row">
          <Folder className="accent" /> Recipes
        </div>
        <div className="mini-row r-draft">
          <FileText /> Launch draft
        </div>
        <div className="mini-row r-old">
          <FileText /> Old list
        </div>
        <div className="mini-trash">
          <Trash2 /> Trash <span className="mini-count">1</span>
        </div>
      </div>
    </div>
  );
}

function BrowserScene() {
  return (
    <div className="sc sc-browser">
      <div className="mini-card mini-browser">
        <div className="mini-bar">
          <i />
          <i />
          <i />
          <span className="mini-url" />
        </div>
        <div className="mini-page">
          <div className="ln" style={{ width: '62%' }} />
          <div className="ln" style={{ width: '90%' }} />
          <div className="ln mark" style={{ width: '76%' }} />
          <div className="ln" style={{ width: '84%' }} />
          <div className="ln" style={{ width: '48%' }} />
          <div className="mini-menu">Save to Shadow</div>
        </div>
      </div>
      <div className="mini-toast">Saved to Inbox</div>
    </div>
  );
}

function AgentScene() {
  return (
    <div className="sc sc-agent">
      <div className="mini-term">
        <span className="prompt">&gt;</span>
        <span className="typed">tidy my Inbox</span>
        <span className="out">Sorted 3 notes</span>
      </div>
      <div className="mini-card mini-side small">
        <div className="mini-before">
          <div className="mini-row">
            <FileText /> Pasta recipe
          </div>
          <div className="mini-row">
            <FileText /> Sprint notes
          </div>
          <div className="mini-row">
            <FileText /> Soup recipe
          </div>
        </div>
        <div className="mini-after">
          <div className="mini-row">
            <Folder className="accent" /> Recipes <span className="mini-dot" />
          </div>
          <div className="mini-row">
            <Folder className="accent" /> Work <span className="mini-dot" />
          </div>
        </div>
      </div>
    </div>
  );
}

function ShareScene() {
  return (
    <div className="sc sc-share">
      <div className="mini-card mini-phone">
        <div className="ln" style={{ width: '70%' }} />
        <div className="ln mark" style={{ width: '86%' }} />
        <div className="ln" style={{ width: '58%' }} />
        <div className="mini-sheet">
          <span className="mini-sheet-title">
            <Share2 /> Share
          </span>
          <span className="mini-sheet-row">
            <i className="mini-app" /> Messages
          </span>
          <span className="mini-sheet-row on">
            <i className="mini-app accent" /> shadow notes
          </span>
        </div>
      </div>
      <div className="mini-toast">Saved to Inbox</div>
    </div>
  );
}

function SyncScene() {
  return (
    <div className="sc sc-sync">
      <div className="mini-card mini-device">
        <Laptop />
        <div className="mini-file">
          <FileText /> Ideas.md
        </div>
      </div>
      <div className="mini-wire">
        <Wifi />
        <i className="mini-packet" />
      </div>
      <div className="mini-card mini-device">
        <Smartphone />
        <div className="mini-file late">
          <FileText /> Ideas.md
        </div>
      </div>
    </div>
  );
}
