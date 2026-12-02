// Drives headless Chrome over CDP through the main routes of the web client served at SMOKE_URL and fails on
// uncaught exceptions, console errors, failed /api responses, a missing seed fixture and a route that does not land
// on its own page. No dependency: Node's global WebSocket and fetch.
import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const URL_ = process.env.SMOKE_URL;
const OUT = process.env.SMOKE_OUT ?? 'smoke-out';
const CHROME = process.env.CHROME ?? process.env.CHROME_BIN ?? 'google-chrome';
const IDLE_MS = 600;
const NAV_TIMEOUT_MS = 30000;
const ARRIVE_MS = 10000;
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
  return { status: r.status, body: r.ok ? await r.json() : null };
};
const rows = (b) => (Array.isArray(b) ? b : (b?.items ?? b?.data ?? b?.results ?? []));

// Routes only some released clients have: visited when since <= SMOKE_CLIENT_TAG < until, otherwise skipped by name
// (an unknown tag skips them all).
const VERSIONED = {
  '/admin/settings/appearance': { since: 'v7.4.0' },
  '/admin/settings/api-keys': { since: 'v7.4.0' },
  '/admin/system': { until: 'v7.5.0' },
  '/admin/system/logs': { until: 'v7.5.0' },
  '/admin/activity': { since: 'v7.5.0' },
  '/admin/logs': { since: 'v7.5.0' },
};
const CLIENT_TAG = process.env.SMOKE_CLIENT_TAG ?? '';
const semver = (t) => t.replace(/^v/, '').split(/[.-]/).slice(0, 3).map(Number);
const olderThan = (a, b) => {
  const [x, y] = [semver(a), semver(b)];
  const i = x.findIndex((n, k) => n !== y[k]);
  return i >= 0 && x[i] < y[i];
};

// Every route entry: the path the page must stay on, and for detail pages the titles it must show.
async function routes(token) {
  const list = ['/', '/search', '/requests', '/acquisition/wanted', '/acquisition/queue', '/acquisition/history', '/history',
    '/pending-requests', '/calendar', '/playlists', '/persons', '/live-tv', '/downloads',
    '/account/general', '/account/devices', '/account/privacy', '/app-settings/player', '/app-settings/home',
    '/admin/statistics', '/admin/system', '/admin/system/logs', '/admin/activity', '/admin/logs', '/admin/streams',
    '/admin/playback-quality'];
  for (const s of ['general', 'appearance', 'quality-profiles', 'language-profiles', 'naming', 'notifications', 'media-servers',
    'plugins', 'libraries', 'users', 'roles', 'api-keys', 'acquisition', 'schedulers', 'auto-approval', 'metadata', 'cleanup',
    'streaming', 'engine', 'subtitles', 'live-tv/sources', 'custom-formats']) list.push(`/admin/settings/${s}`);
  const entries = list.map((path) => ({ path, titles: [] }));
  const missing = (what, path, status) => problems.push({ route: path, kind: 'fixture', text: `${what}: none from GET ${path} (${status})` });
  const first = async (what, q) => {
    const path = `/api/media?${q}&limit=5`;
    const r = await api(token, path);
    const m = rows(r.body)[0];
    if (!m?.id) missing(what, path, r.status);
    return m?.id ? m : null;
  };
  const byId = async (what, id) => {
    const path = `/api/media/${id}`;
    const r = await api(token, path);
    if (!r.body?.id) missing(what, path, r.status);
    return r.body?.id ? r.body : null;
  };
  const movie = await first('movie', 'type=movie');
  if (movie) entries.push({ path: `/movies/${movie.id}`, titles: [movie.title] });
  const book = await first('book', 'type=book');
  if (book) entries.push({ path: `/books/${book.id}`, titles: [book.title] });
  const series = await first('series', 'type=series');
  if (series) {
    entries.push({ path: `/series/${series.id}`, titles: [series.title] });
    const detail = await byId('series detail', series.id);
    const [season, ep] = (detail?.seasons ?? []).flatMap((s) => (s.episodes ?? []).map((e) => [s, e]))[0] ?? [];
    // the episode view's own S01:E02 code (episode-view-controller), which the series view does not show
    const two = (n) => String(n).padStart(2, '0');
    if (ep?.id) {
      entries.push({ path: `/series/${series.id}/episode/${ep.id}`,
        titles: [series.title, `S${two(season.seasonNumber)}:E${two(ep.episodeNumber)}`] });
    } else if (detail) missing('episode', `/api/media/${series.id}`, 200);
  }
  // the movie seeded as wanted and searched twice (lastSearch), the filed one, and the wire book (seed/wire.sql)
  for (const [what, id, path] of [['wanted movie', 201, '/movies/201'], ['filed movie', 202, '/movies/202'], ['wire book', 211, '/books/211']]) {
    const m = await byId(what, id);
    if (m) entries.push({ path, titles: [m.title] });
  }
  const seen = new Set();
  const out = [];
  for (const e of entries) {
    if (seen.has(e.path)) continue;
    seen.add(e.path);
    const v = VERSIONED[e.path];
    const range = v && [v.since && `since ${v.since}`, v.until && `until ${v.until}`].filter(Boolean).join(', ');
    if (v && !CLIENT_TAG) skipped.push({ route: e.path, text: `${range}, client tag unknown` });
    else if (v && ((v.since && olderThan(CLIENT_TAG, v.since)) || (v.until && !olderThan(CLIENT_TAG, v.until)))) {
      skipped.push({ route: e.path, text: `${range}, client ${CLIENT_TAG}` });
    } else out.push(e);
  }
  console.error(`routes: ${out.length} visited, ${skipped.length} skipped, client ${CLIENT_TAG || 'unknown'}`);
  return out;
}

const chromeDir = process.env.SMOKE_CHROME_PROFILE ?? mkdtempSync(join(tmpdir(), 'smoke-chrome-'));
// Headless Chrome reports `(pointer: none)`, which the client reads as a TV and noTvGuard bounces /admin and
// /downloads to /: report a mouse, as a desktop browser does.
const chrome = spawn(CHROME, ['--headless=new', '--no-sandbox', '--disable-gpu', '--remote-debugging-port=0',
  '--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2',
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
const skipped = [];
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
// Where the visit landed: a redirect, the not-found page or a detail page without its title is a miss, not a pass.
const arrival = (titles) => evaluate(`(() => {
  const titles = ${JSON.stringify(titles.map((t) => String(t).toLowerCase()))};
  const attrs = [...document.querySelectorAll('[alt],[aria-label],[title]')]
    .flatMap((e) => ['alt', 'aria-label', 'title'].map((a) => e.getAttribute(a) ?? ''));
  // rendered text only: textContent would also read inline scripts and hidden templates
  const visible = (document.body?.innerText ?? '').toLowerCase();
  const text = [document.title, visible, ...attrs].join(' ').toLowerCase();
  return {
    path: location.pathname,
    // the routed not-found page, or media-detail's in-place state (media_detail.not_found, en)
    notFound: !!document.querySelector('app-not-found, [data-testid=not-found]') || visible.includes('content not found'),
    absent: titles.filter((t) => !text.includes(t)),
  };
})()`).then((r) => r.result.value ?? { path: `(evaluate failed: ${r.exceptionDetails?.text})`, notFound: false, absent: titles });
const reached = async ({ path, titles }) => {
  const end = Date.now() + ARRIVE_MS;
  let a;
  for (;;) {
    a = await arrival(titles);
    if (a.path === path && !a.notFound && a.absent.length === 0) return;
    if (Date.now() >= end) break;
    await new Promise((r) => setTimeout(r, 100));
  }
  const why = a.path !== path ? `landed on ${a.path}` : a.notFound ? 'not-found page'
    : `no ${a.absent.map((t) => JSON.stringify(t)).join(', ')} on the page`;
  problems.push({ route: path, kind: 'route', text: `${path}: ${why}` });
};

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
  for (const entry of await routes(accessToken ?? token)) {
    await visit(entry.path);
    await reached(entry);
    await shot(entry.path.replace(/\W+/g, '_') || 'home');
  }
} catch (e) {
  problems.push({ route: current, kind: 'smoke', text: String(e.stack ?? e) });
} finally {
  const seen = new Set();
  const uniq = problems.filter((p) => { const k = `${p.kind}|${p.text}`; return seen.has(k) ? false : seen.add(k); });
  writeFileSync(join(OUT, 'errors.json'), JSON.stringify(uniq, null, 2));
  for (const p of skipped) console.log(`${'skipped'.padEnd(13)} ${p.route}  ${p.text}`);
  for (const p of uniq) console.log(`${p.kind.padEnd(13)} ${p.route}  ${p.text.split('\n')[0]}`);
  const skips = skipped.length ? `, ${skipped.length} route(s) skipped for client ${CLIENT_TAG || '(tag unknown)'}` : '';
  console.log(uniq.length ? `client-smoke: ${uniq.length} problem(s)${skips}` : `client-smoke: clean${skips}`);
  exitCode = uniq.length ? 1 : 0;
  // Chrome keeps writing its profile until it has exited; Browser.close also stops its helpers, SIGTERM may not.
  if (chrome.exitCode === null && chrome.signalCode === null) {
    const exited = new Promise((res) => chrome.once('exit', res));
    send('Browser.close').catch(() => {});
    const timer = setTimeout(() => chrome.kill('SIGTERM'), 5000);
    await exited;
    clearTimeout(timer);
  }
  ws.close();
  // its helper processes can outlive it and still write there (ENOTEMPTY), which must not fail a clean smoke
  if (!process.env.SMOKE_CHROME_PROFILE) {
    try { rmSync(chromeDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); }
    catch (e) { console.error(`client-smoke: profile ${chromeDir} left behind: ${e.code ?? e}`); }
  }
}
process.exit(exitCode);
