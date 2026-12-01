// Runs before the page paints, so a saved light/dark choice never flashes the other theme.
try {
  var t = localStorage.getItem('shadow.theme');
  if (t === 'light' || t === 'dark') document.documentElement.setAttribute('data-theme', t);
} catch (e) {}
