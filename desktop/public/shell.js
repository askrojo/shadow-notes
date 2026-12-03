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
    el.style.cssText = 'position:fixed;top:0;left:0;right:0;bottom:0;z-index:2147483000;';
    el.innerHTML = saved.html;
    document.body.appendChild(el);
    window.__shadowShell = true;
    if (window.performance && performance.mark) performance.mark('shell');
    // The cold start's end, as the app reports it (WebShell.kt logs it).
    var b = window.ShadowAndroid;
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
