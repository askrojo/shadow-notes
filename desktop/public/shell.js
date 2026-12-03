// The phone's first screen, before the app's code loads: Home as the app left it
// (saved by PhoneApp.tsx), drawn from a copy of its markup so a cold start shows
// notes at once. The app covers it with the live Home and removes it as soon as
// that has rows. Only on Android (or the browser preview with ?mobile&shell), and
// only for the window width it was saved at.
(function () {
  try {
    var android = /Android/i.test(navigator.userAgent);
    var q = location.search;
    if (!android && !(q.indexOf('mobile') >= 0 && q.indexOf('shell') >= 0)) return;
    var saved = JSON.parse(localStorage.getItem('shadow.shell') || 'null');
    if (!saved || saved.v !== 1 || saved.w !== window.innerWidth || typeof saved.html !== 'string') return;
    var el = document.createElement('div');
    el.id = 'shadow-shell';
    el.setAttribute('aria-hidden', 'true');
    // Taps go through to the app underneath; the copy only shows.
    el.style.cssText = 'position:fixed;top:0;left:0;right:0;bottom:0;z-index:2147483000;pointer-events:none;';
    el.innerHTML = saved.html;
    // The page's policy drops style attributes in markup, so they were saved as
    // data-s and are set here through the style object, which it allows.
    var styled = el.querySelectorAll('[data-s]');
    for (var i = 0; i < styled.length; i++) styled[i].style.cssText = styled[i].getAttribute('data-s');
    document.body.appendChild(el);
    // Never left behind, whatever happens to the app.
    setTimeout(function () {
      if (!el.parentNode) return;
      el.parentNode.removeChild(el);
      if (b) b.postMessage(JSON.stringify({ type: 'mark', name: 'saved first screen timed out' }));
    }, 8000);
    window.__shadowShell = true;
    if (window.performance && performance.mark) performance.mark('shell');
    // The cold start's end, as the app reports it (WebShell.kt logs it).
    var b = window.ShadowAndroid;
    if (b) b.postMessage(JSON.stringify({ type: 'mark', name: 'saved first screen shown (' + saved.rows + ' rows)' }));
    if (saved.rows > 0 && b) {
      requestAnimationFrame(function () {
        setTimeout(function () {
          if (window.__shadowFirstRow) return;
          window.__shadowFirstRow = true;
          b.postMessage(JSON.stringify({ type: 'firstRow', notes: saved.notes, saved: true }));
        }, 0);
      });
    }
  } catch (e) {}
})();
