// smoke.mjs against a fake client and API in headless Chrome (CHROME): it must fail on a missing fixture, a route that
// lands elsewhere or on a not-found page, and name the routes it skips for an older client. Usage: node test/smoke.test.mjs
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const SMOKE = join(dirname(fileURLToPath(import.meta.url)), '..', 'smoke.mjs');

const MEDIA = {
  1: { id: 1, type: 'movie', title: 'Fake Movie One' },
  5: { id: 5, type: 'series', title: 'Fake Series Five',
    seasons: [{ seasonNumber: 1, episodes: [{ id: 31, episodeNumber: 2, title: 'Episode 2' }] }] },
  201: { id: 201, type: 'movie', title: 'Fake Wanted Movie' },
  202: { id: 202, type: 'movie', title: 'Fake Filed Movie' },
  211: { id: 211, type: 'book', title: 'Fake Book' },
};

// Like the client: a detail page shows its title, a series lists its episode titles, an episode adds its S01:E02 code.
// cfg: `redirect` moves to /not-found, `quiet` renders media-detail's in-place not-found, `seriesOnly` an episode as
// its series view.
const PAGE = `<!doctype html><html><head><title>Fake</title></head><body><div id="app"></div><script>
(async () => {
  const p = location.pathname;
  const app = document.getElementById('app');
  const cfg = await (await fetch('/fake/config')).json();
  if (p === '/login') {
    app.innerHTML = '<form><input formcontrolname="username"><input formcontrolname="password"><button type="submit">go</button></form>';
    app.querySelector('form').addEventListener('submit', (e) => { e.preventDefault(); location.href = '/'; });
    return;
  }
  if (cfg.redirect.includes(p)) {
    history.replaceState(null, '', '/not-found');
    app.innerHTML = '<app-not-found>Page not found</app-not-found>';
    return;
  }
  const m = p.match(/^\\/(?:movies|books|series)\\/(\\d+)(?:\\/episode\\/(\\d+))?$/);
  if (!m) { app.textContent = 'page ' + p; return; }
  const media = await (await fetch('/api/media/' + m[1])).json();
  if (cfg.quiet.includes(p)) { app.innerHTML = '<div><p>Content not found</p></div>'; return; }
  const s = media.seasons?.[0];
  const ep = m[2] && !cfg.seriesOnly.includes(p) && s.episodes.find((e) => String(e.id) === m[2]);
  const two = (n) => String(n).padStart(2, '0');
  app.textContent = media.title + (s ? ' ' + s.episodes.map((e) => e.title).join(' ') : '')
    + (ep ? ' S' + two(s.seasonNumber) + ':E' + two(ep.episodeNumber) : '');
})();
</script></body></html>`;

function fakeServer(cfg) {
  const pages = [];
  const json = (res, status, body) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(JSON.stringify(body)); };
  const server = createServer((req, res) => {
    const u = new URL(req.url, 'http://x');
    if (u.pathname === '/fake/config') return json(res, 200, cfg);
    if (u.pathname === '/api/auth/login') return json(res, 200, { accessToken: 'fake' });
    if (u.pathname === '/api/media') {
      const type = u.searchParams.get('type');
      return json(res, 200, cfg.empty.includes(type) ? [] : Object.values(MEDIA).filter((m) => m.type === type));
    }
    const id = u.pathname.match(/^\/api\/media\/(\d+)$/)?.[1];
    if (id) return MEDIA[id] && !cfg.gone.includes(Number(id)) ? json(res, 200, MEDIA[id]) : json(res, 404, {});
    if (u.pathname.startsWith('/api/')) return json(res, 200, []);
    if (u.pathname === '/favicon.ico') { res.writeHead(204); return res.end(); }
    pages.push(u.pathname);
    res.writeHead(200, { 'content-type': 'text/html' });
    res.end(PAGE);
  });
  return new Promise((ok) => server.listen(0, '127.0.0.1', () => ok({ server, pages, port: server.address().port })));
}

async function smoke(name, cfg, tag) {
  const fake = await fakeServer({ redirect: [], quiet: [], seriesOnly: [], empty: [], gone: [], ...cfg });
  const out = mkdtempSync(join(tmpdir(), `smoke-test-${name}-`));
  const child = spawn(process.execPath, [SMOKE], {
    env: { ...process.env, SMOKE_URL: `http://127.0.0.1:${fake.port}`, SMOKE_OUT: out, SMOKE_CLIENT_TAG: tag ?? '' },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let stdout = '';
  let stderr = '';
  child.stdout.on('data', (d) => { stdout += d; });
  child.stderr.on('data', (d) => { stderr += d; });
  const code = await new Promise((ok) => child.on('exit', ok));
  fake.server.close();
  rmSync(out, { recursive: true, force: true });
  return { name, code, stdout, stderr, pages: fake.pages };
}

const line = (r, kind, route, text) => r.stdout.split('\n').some((l) => l.startsWith(kind) && l.includes(` ${route} `) && l.includes(text));
const checks = [];
const check = (label, ok) => checks.push([label, ok]);

// two Chromes at a time: four at once flaked on two cores
const [happy, old] = await Promise.all([smoke('happy', {}, 'v7.4.0'), smoke('old', {}, 'v7.3.1')]);
const [missing, landing] = await Promise.all([
  smoke('missing', { empty: ['series'], gone: [211] }),
  smoke('landing', { redirect: ['/movies/201', '/admin/settings/appearance'], quiet: ['/movies/202'],
    seriesOnly: ['/series/5/episode/31'] }, 'v7.5.0'),
]);
const GATED = ['/admin/settings/appearance', '/admin/settings/api-keys', '/admin/system', '/admin/system/logs',
  '/admin/activity', '/admin/logs'];
const visited = (r, paths) => paths.every((p) => r.pages.includes(p));
const unvisited = (r, paths) => paths.every((p) => !r.pages.includes(p));

check('happy: exits 0, clean', happy.code === 0 && happy.stdout.includes('client-smoke: clean'));
check('happy: every detail page visited', visited(happy, ['/movies/1', '/series/5', '/series/5/episode/31', '/books/211',
  '/movies/201', '/movies/202']));
check('happy: v7.4.0 routes visited, v7.5.0 ones skipped', visited(happy, GATED.slice(0, 4)) && unvisited(happy, GATED.slice(4))
  && line(happy, 'skipped', '/admin/activity', 'since v7.5.0, client v7.4.0'));

check('old client: exits 0 and reports four skips', old.code === 0 && old.stdout.includes('4 route(s) skipped for client v7.3.1'));
check('old client: names each skipped route', line(old, 'skipped', '/admin/settings/appearance', 'since v7.4.0, client v7.3.1')
  && line(old, 'skipped', '/admin/settings/api-keys', 'since v7.4.0, client v7.3.1')
  && line(old, 'skipped', '/admin/logs', 'since v7.5.0, client v7.3.1'));
check('old client: skipped routes never requested', unvisited(old, ['/admin/settings/appearance', '/admin/settings/api-keys',
  '/admin/activity', '/admin/logs']) && visited(old, ['/admin/system', '/admin/system/logs']));

check('missing fixture: exits 1', missing.code === 1);
check('missing fixture: series lookup reported', line(missing, 'fixture', '/api/media?type=series&limit=5', 'series: none from GET'));
check('missing fixture: wire book reported', line(missing, 'fixture', '/api/media/211', 'wire book: none from GET /api/media/211 (404)'));
check('missing fixture: no series page visited', !missing.pages.some((p) => p.startsWith('/series/')));
check('unknown tag: every versioned route skipped by name', unvisited(missing, GATED)
  && GATED.every((p) => line(missing, 'skipped', p, 'client tag unknown')));

check('landing: exits 1', landing.code === 1);
check('landing: detail redirected to not-found', line(landing, 'route', '/movies/201', 'landed on /not-found'));
check('landing: a route the tagged client should have', line(landing, 'route', '/admin/settings/appearance', 'landed on /not-found'));
check('landing: v7.5.0 routes swapped', visited(landing, ['/admin/activity', '/admin/logs'])
  && line(landing, 'skipped', '/admin/system/logs', 'until v7.5.0, client v7.5.0'));
check('landing: in-place not-found detail', line(landing, 'route', '/movies/202', '/movies/202: not-found page'));
check('landing: episode route showing the series view', line(landing, 'route', '/series/5/episode/31', 'no "s01:e02" on the page'));
check('landing: other routes pass', (landing.stdout.match(/^route /gm) ?? []).length === 4);

for (const [label, ok] of checks) console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}`);
const failed = checks.filter(([, ok]) => !ok).length;
if (failed) for (const r of [happy, old, missing, landing]) console.log(`== ${r.name} (exit ${r.code})\n${r.stdout}${r.stderr}`);
console.log(failed ? `smoke.test.mjs: ${failed} failure(s)` : 'smoke.test.mjs: all passed');
process.exit(failed ? 1 : 0);
