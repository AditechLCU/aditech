// Hands downloads to Aditech Download on this computer. Nothing is sent anywhere else.
const PORTS = [47811, 47812, 47813];
let port = 0;

async function call(path, data, p) {
  const c = new AbortController();
  const t = setTimeout(() => c.abort(), 1500);
  try {
    const r = await fetch(`http://127.0.0.1:${p}${path}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(data ?? {}), signal: c.signal });
    return r.ok && (await r.json()).app === 'aditech-download';
  } catch { return false; } finally { clearTimeout(t); }
}
async function find() {
  for (const p of [port, ...PORTS]) if (p && await call('/ping', {}, p)) { port = p; return true; }
  port = 0;
  return false;
}
const settings = () => chrome.storage.local.get({ on: true, small: true });

async function pack(url, more) {
  const n = { url, agent: navigator.userAgent, ...more };
  try {
    const c = await chrome.cookies.getAll({ url });
    if (c.length) n.cookie = c.map(x => `${x.name}=${x.value}`).join('; ');
  } catch { /* no cookies then */ }
  return n;
}
async function send(list) { return (await find()) && call('/add', list, port); }

const ours = new Set();   // downloads given back to the browser
chrome.downloads.onDeterminingFilename.addListener((d, suggest) => {
  (async () => {
    const s = await settings();
    // the address that was clicked: the one it led to may work only once
    const url = d.url;
    if (!s.on || d.incognito || ours.has(url) || d.byExtensionId === chrome.runtime.id || !/^https?:/.test(url)) return;
    if (s.small && d.totalBytes > 0 && d.totalBytes < 1048576) return;
    if (!await find()) return;
    const n = await pack(url, { referer: d.referrer || undefined, name: d.filename.split(/[\\/]/).pop(), size: d.totalBytes > 0 ? d.totalBytes : undefined });
    try { await chrome.downloads.cancel(d.id); } catch { return; }
    chrome.downloads.erase({ id: d.id });
    if (!await call('/add', [n], port)) {
      ours.add(url);
      setTimeout(() => ours.delete(url), 30000);
      chrome.downloads.download({ url });
    }
  })().finally(() => suggest());
  return true;
});

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => chrome.contextMenus.create({ id: 'get', title: chrome.i18n.getMessage('link'), contexts: ['link', 'image', 'video', 'audio'] }));
});
chrome.contextMenus.onClicked.addListener(async i => {
  const url = i.linkUrl || i.srcUrl;
  if (!url || !/^https?:/.test(url)) return;
  if (!await send([await pack(url, { referer: i.pageUrl })])) chrome.downloads.download({ url });
});
chrome.runtime.onMessage.addListener((m, _, answer) => { if (m === 'state') { find().then(answer); return true; } });
