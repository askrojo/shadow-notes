// Runs before the page paints, so a saved light/dark choice never flashes the other theme.
try {
  var t = localStorage.getItem('shadow.theme');
  if (t === 'light' || t === 'dark') document.documentElement.setAttribute('data-theme', t);
} catch (e) {}

// The first error on the page, for the Android device test's log (WebShell.kt reads it).
window.addEventListener('error', function (e) {
  if (!window.__shadowErr) window.__shadowErr = String(e.message) + ' @' + e.filename + ':' + e.lineno;
});
window.addEventListener('unhandledrejection', function (e) {
  if (!window.__shadowErr) window.__shadowErr = 'rejection: ' + String(e.reason && (e.reason.message || e.reason));
});

// When the page itself began, for the cold-start log (WebShell.kt).
try {
  if (window.ShadowAndroid) window.ShadowAndroid.postMessage(JSON.stringify({ type: 'mark', name: 'page' }));
} catch (e) {}
