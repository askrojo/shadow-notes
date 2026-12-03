import './polyfills';
import { startShell, mark } from './android';
import './styles.css';
// In the first stylesheet, so the saved first screen (public/shell.js) is styled before any code loads.
import './phone/phone.css';

startShell();
mark('script');

// This entry stays small and React loads after it: a browser paints only once the
// page's first scripts have run, so with the saved first screen up (public/shell.js)
// it gets one frame on screen before the app's code starts.
const boot = () => void import('./boot');
if ((window as unknown as { __shadowShell?: boolean }).__shadowShell) requestAnimationFrame(() => window.setTimeout(boot, 0));
else boot();
