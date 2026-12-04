// Light or dark. public/theme.js applies a saved choice before the first paint;
// with nothing saved the app follows Windows.

export type Theme = 'light' | 'dark';
const KEY = 'shadow.theme';

export function currentTheme(): Theme {
  const set = document.documentElement.getAttribute('data-theme');
  if (set === 'light' || set === 'dark') return set;
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

export function applyTheme(theme: Theme, remember = true): void {
  document.documentElement.setAttribute('data-theme', theme);
  if (remember) {
    try {
      localStorage.setItem(KEY, theme);
    } catch {
      /* not remembered, still applied */
    }
  }
  // Match the Windows title bar to the app.
  if ('__TAURI_INTERNALS__' in window) {
    void import('@tauri-apps/api/window').then(({ getCurrentWindow }) => getCurrentWindow().setTheme(theme)).catch(() => {});
  }
}

/** On start, give the title bar the saved theme (the page itself is already styled). */
export function syncTitleBar(): void {
  const set = document.documentElement.getAttribute('data-theme');
  if (set === 'light' || set === 'dark') applyTheme(set, false);
}

/** Settings › Theme on the phone: follow the system, or always light or dark. */
export type ThemeChoice = 'system' | Theme;

export function themeChoice(): ThemeChoice {
  const set = document.documentElement.getAttribute('data-theme');
  return set === 'light' || set === 'dark' ? set : 'system';
}

export function chooseTheme(choice: ThemeChoice): void {
  if (choice !== 'system') return applyTheme(choice);
  document.documentElement.removeAttribute('data-theme');
  try {
    localStorage.removeItem(KEY);
  } catch {
    /* nothing was remembered */
  }
}
