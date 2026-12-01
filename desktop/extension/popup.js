// The toolbar popup: whether saving works right now, and saves waiting to go through.

const $ = (id) => document.getElementById(id);

function show(s) {
  const state = $('state');
  if (s.connected) {
    state.className = 'state ok';
    $('state-title').textContent = 'Ready to save';
    $('state-detail').textContent = s.folder ? `Notes go to ${s.folder}${s.folder.includes('\\') ? '\\' : '/'}Inbox` : '';
  } else {
    state.className = 'state off';
    $('state-title').textContent = "Can't reach shadow notes";
    $('state-detail').textContent = 'Install shadow notes, or open it once so it can set this up. Saves wait here until then.';
  }
  $('waiting').hidden = !s.pending;
  $('waiting-text').textContent = s.pending === 1 ? '1 save is waiting' : `${s.pending} saves are waiting`;
}

chrome.runtime.sendMessage({ type: 'status' }, show);
$('retry').addEventListener('click', () => {
  $('retry').disabled = true;
  chrome.runtime.sendMessage({ type: 'retry' }, (s) => {
    $('retry').disabled = false;
    show(s);
  });
});
