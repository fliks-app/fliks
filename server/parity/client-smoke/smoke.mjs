// Drives headless Chrome over CDP through the main routes of the web client served at SMOKE_URL and fails on
// uncaught exceptions, console errors and failed /api responses. No dependency: Node's global WebSocket and fetch.
import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const URL_ = process.env.SMOKE_URL;
const OUT = process.env.SMOKE_OUT ?? 'smoke-out';
const CHROME = process.env.CHROME ?? process.env.CHROME_BIN ?? 'google-chrome';
const IDLE_MS = 600;
const NAV_TIMEOUT_MS = 30000;
mkdirSync(OUT, { recursive: true });

// 4xx a seeded server without provider keys or artwork answers on purpose (method, path, status, route)
const EXPECTED = [
  [null, /^\/api\//, 401, '/login'],
  ['GET', /^\/api\/images\//, 404],
  ['GET', /^\/api\/metadata\//, 404],
];

const login = async (username, password) => {
  const r = await fetch(`${URL_}/api/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ username, password }),
  });
  if (!r.ok) throw new Error(`login ${username}: ${r.status}`);
  return r.json();
};
const api = async (token, path) => {
  const r = await fetch(`${URL_}${path}`, { headers: { authorization: `Bearer ${token}` } });
  return r.ok ? r.json() : null;
};
const rows = (b) => (Array.isArray(b) ? b : (b?.items ?? b?.data ?? b?.results ?? []));

async function routes(token) {
  const pick = async (q) => rows(await api(token, `/api/media?${q}&limit=5`))[0];
  const list = ['/', '/search', '/requests', '/acquisition/wanted', '/acquisition/queue', '/acquisition/history', '/history',
    '/pending-requests', '/calendar', '/playlists', '/persons', '/live-tv', '/downloads',
    '/account/general', '/account/devices', '/account/privacy', '/app-settings/player', '/app-settings/home',
    '/admin/statistics', '/admin/system', '/admin/system/logs', '/admin/streams', '/admin/playback-quality'];
  for (const s of ['general', 'appearance', 'quality-profiles', 'language-profiles', 'naming', 'notifications', 'media-servers',
    'plugins', 'libraries', 'users', 'roles', 'api-keys', 'acquisition', 'schedulers', 'auto-approval', 'metadata', 'cleanup',
    'streaming', 'engine', 'subtitles', 'live-tv/sources', 'custom-formats']) list.push(`/admin/settings/${s}`);
  const found = {};
  for (const [kind, q, path] of [['movie', 'type=movie', 'movies'], ['series', 'type=series', 'series'],
    ['book', 'type=book', 'books'], ['album', 'type=album', 'albums']]) {
    const m = await pick(q);
    if (m) { found[kind] = m.id; list.push(`/${path}/${m.id}`); }
  }
  // the movie seeded as wanted and searched twice (lastSearch), and a request on it
  list.push('/movies/201', '/movies/202', '/books/211');
  if (found.series) {
    const detail = await api(token, `/api/media/${found.series}`);
    const ep = (detail?.seasons ?? []).flatMap((s) => s.episodes ?? [])[0] ?? detail?.episodes?.[0];
    if (ep) { found.episode = ep.id; list.push(`/series/${found.series}/episode/${ep.id}`); }
  }
  console.error(`routes: ${list.length} (${Object.keys(found).join(', ')} discovered)`);
  return [...new Set(list)];
}

const chromeDir = process.env.SMOKE_CHROME_PROFILE ?? mkdtempSync(join(tmpdir(), 'smoke-chrome-'));
const chrome = spawn(CHROME, ['--headless=new', '--no-sandbox', '--disable-gpu', '--remote-debugging-port=0',
  `--user-data-dir=${chromeDir}`, '--window-size=1440,900', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
const wsUrl = await new Promise((res, rej) => {
  let buf = '';
  chrome.stderr.on('data', (d) => { buf += d; const m = buf.match(/ws:\/\/\S+/); if (m) res(m[0]); });
  chrome.on('exit', (c) => rej(new Error(`chrome exited ${c}: ${buf}`)));
  setTimeout(() => rej(new Error('chrome did not start')), 30000);
});

const ws = new WebSocket(wsUrl);
await new Promise((r) => ws.addEventListener('open', r, { once: true }));
let seq = 0;
const pending = new Map();
const listeners = new Set();
ws.addEventListener('message', (e) => {
  const m = JSON.parse(e.data);
  if (m.id && pending.has(m.id)) { const [ok, ko] = pending.get(m.id); pending.delete(m.id); m.error ? ko(new Error(m.error.message)) : ok(m.result); }
  else listeners.forEach((l) => l(m));
});
const send = (method, params = {}, sessionId) => new Promise((ok, ko) => {
  const id = ++seq;
  pending.set(id, [ok, ko]);
  ws.send(JSON.stringify({ id, method, params, sessionId }));
});

const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
const cdp = (m, p) => send(m, p, sessionId);
await Promise.all(['Page', 'Runtime', 'Network', 'Log'].map((d) => cdp(`${d}.enable`)));

const problems = [];
let current = '';
let inflight = new Set();
let lastActivity = Date.now();
const reqInfo = new Map();
listeners.add((m) => {
  if (m.sessionId !== sessionId) return;
  const p = m.params;
  switch (m.method) {
    case 'Runtime.exceptionThrown': {
      const d = p.exceptionDetails;
      problems.push({ route: current, kind: 'exception', text: d.exception?.description ?? d.text });
      break;
    }
    case 'Runtime.consoleAPICalled':
      if (p.type === 'error') problems.push({ route: current, kind: 'console.error', text: p.args.map((a) => a.value ?? a.description).join(' ').slice(0, 600) });
      break;
    case 'Network.requestWillBeSent':
      reqInfo.set(p.requestId, { method: p.request.method, url: p.request.url });
      if (p.type !== 'EventSource' && p.type !== 'WebSocket') { inflight.add(p.requestId); lastActivity = Date.now(); }
      break;
    case 'Network.responseReceived': {
      const r = reqInfo.get(p.requestId);
      const u = new URL(p.response.url);
      if (r && u.pathname.startsWith('/api/') && p.response.status >= 400 &&
        !EXPECTED.some(([me, re, st, rt]) => (!me || me === r.method) && re.test(u.pathname) && st === p.response.status && (!rt || rt === current))) {
        problems.push({ route: current, kind: 'api', text: `${r.method} ${u.pathname}${u.search} -> ${p.response.status}` });
      }
      break;
    }
    case 'Network.loadingFinished': case 'Network.loadingFailed':
      inflight.delete(p.requestId); lastActivity = Date.now(); break;
  }
});

const settle = async () => {
  const end = Date.now() + NAV_TIMEOUT_MS;
  while (Date.now() < end) {
    if (inflight.size === 0 && Date.now() - lastActivity >= IDLE_MS) return true;
    await new Promise((r) => setTimeout(r, 100));
  }
  return false;
};
const visit = async (path) => {
  current = path;
  inflight = new Set();
  lastActivity = Date.now();
  await cdp('Page.navigate', { url: URL_ + path });
  if (!(await settle())) problems.push({ route: path, kind: 'timeout', text: `network not idle after ${NAV_TIMEOUT_MS} ms` });
};
const shot = async (name) => {
  const { data } = await cdp('Page.captureScreenshot', { format: 'png' });
  writeFileSync(join(OUT, `${name}.png`), Buffer.from(data, 'base64'));
};
const evaluate = (expression) => cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });

let exitCode = 0;
try {
  const { accessToken, token } = await login('admin', 'admin-pass');
  await visit('/login');
  // the seeded admin signs in through the form
  await evaluate(`(async () => {
    const set = (sel, v) => { const i = document.querySelector(sel); i.value = v; i.dispatchEvent(new Event('input', { bubbles: true })); };
    set('input[formcontrolname=username]', 'admin'); set('input[formcontrolname=password]', 'admin-pass');
    document.querySelector('form button[type=submit]').click();
  })()`);
  await new Promise((r) => setTimeout(r, 300)); // the submit starts requests settle() then waits for
  await settle();
  const here = (await evaluate('location.pathname')).result.value;
  if (here === '/login') problems.push({ route: '/login', kind: 'login', text: 'still on /login after submit' });
  for (const path of await routes(accessToken ?? token)) {
    await visit(path);
    await shot(path.replace(/\W+/g, '_') || 'home');
  }
} catch (e) {
  problems.push({ route: current, kind: 'smoke', text: String(e.stack ?? e) });
} finally {
  const seen = new Set();
  const uniq = problems.filter((p) => { const k = `${p.kind}|${p.text}`; return seen.has(k) ? false : seen.add(k); });
  writeFileSync(join(OUT, 'errors.json'), JSON.stringify(uniq, null, 2));
  for (const p of uniq) console.log(`${p.kind.padEnd(13)} ${p.route}  ${p.text.split('\n')[0]}`);
  console.log(uniq.length ? `client-smoke: ${uniq.length} problem(s)` : 'client-smoke: clean');
  exitCode = uniq.length ? 1 : 0;
  ws.close();
  // Chrome keeps writing its profile until it has exited.
  if (chrome.exitCode === null && chrome.signalCode === null) {
    await new Promise((res) => { chrome.once('exit', res); chrome.kill('SIGTERM'); });
  }
  if (!process.env.SMOKE_CHROME_PROFILE) rmSync(chromeDir, { recursive: true, force: true });
}
process.exit(exitCode);
