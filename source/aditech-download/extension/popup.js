const $ = i => document.getElementById(i), m = k => chrome.i18n.getMessage(k);
for (const k of ['on', 'small']) {
  $('t-' + k).textContent = m(k);
  chrome.storage.local.get({ [k]: true }).then(s => { $(k).checked = s[k]; });
  $(k).onchange = () => chrome.storage.local.set({ [k]: $(k).checked });
}
chrome.runtime.sendMessage('state').then(ok => { $('s').textContent = m(ok ? 'open' : 'closed'); $('s').className = ok ? 'ok' : ''; });
