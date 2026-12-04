// Which device the app runs on. The phone app is the same page as the desktop
// app, laid out for a small touch screen.

const ua = typeof navigator !== 'undefined' ? navigator.userAgent : '';
export const isAndroid = /Android/i.test(ua);

/**
 * The phone layout: on Android, and in the browser preview with `?mobile` in the
 * address (handy for working on it at a desk).
 */
export const isMobile = isAndroid || (typeof location !== 'undefined' && new URLSearchParams(location.search).has('mobile'));

// Link cards fetch the page they show, which costs mobile data and tells the site
// the phone's address, so on the phone they are off until switched on.
const CARDS_KEY = 'shadow.linkCards';
export function linkCardsOn(): boolean {
  try {
    const v = localStorage.getItem(CARDS_KEY);
    return v === null ? !isMobile : v === '1';
  } catch {
    return !isMobile;
  }
}
export function setLinkCards(on: boolean) {
  try {
    localStorage.setItem(CARDS_KEY, on ? '1' : '0');
  } catch {
    /* storage unavailable: the default stays */
  }
}
