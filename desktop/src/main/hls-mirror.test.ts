import assert from 'node:assert/strict';
import { request as httpRequest, createServer } from 'node:http';
import { existsSync, mkdtempSync, readdirSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { localPath, mirrorCopy } from './hls-mirror.ts';

const mirror = (masterUrl: string, destDir: string) =>
  mirrorCopy(destDir, { masterUrl, quality: undefined, request: (u) => httpRequest(u) });
const never = new AbortController().signal;

test('mirrorHls resumes without refetching completed segments', async () => {
  const hits = new Map<string, number>();
  const server = createServer((req, res) => {
    const url = req.url ?? '';
    hits.set(url, (hits.get(url) ?? 0) + 1);
    if (url.startsWith('/master.m3u8')) {
      res.end('#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n/v/index.m3u8\n');
    } else if (url.startsWith('/v/index.m3u8')) {
      res.end('#EXTM3U\n#EXT-X-MAP:URI="init.mp4"\n#EXTINF:1,\ns0.m4s\n#EXTINF:1,\ns1.m4s\n#EXTINF:1,\ns2.m4s\n');
    } else res.end('data');
  });
  await new Promise<void>((r) => server.listen(0, r));
  const port = (server.address() as { port: number }).port;
  const masterUrl = `http://127.0.0.1:${port}/master.m3u8`;
  const destDir = mkdtempSync(path.join(tmpdir(), 'hls-'));
  const stop = new AbortController();
  const calls: [number, number][] = [];
  await assert.rejects(
    mirror(masterUrl, destDir).run(stop.signal, (r, t) => {
      calls.push([r, t]);
      if (r >= 2) stop.abort();
    }),
    /abort/i,
  );
  await mirror(masterUrl, destDir).run(never, (r, t) => calls.push([r, t]));
  server.close();

  for (const f of ['init.mp4', 's0.m4s', 's1.m4s', 's2.m4s']) assert.equal(hits.get(`/v/${f}`), 1, f);
  assert.deepEqual(readdirSync(path.join(destDir, 'video')).sort(), ['index.m3u8', 'init.mp4', 'seg-00001.m4s', 'seg-00002.m4s', 'seg-00003.m4s']);
  assert.deepEqual(calls.at(-1), [4, 4]);
  const files = readdirSync(path.join(destDir, 'video'));
  assert.ok(!files.some((f) => f.endsWith('.part')));
  assert.ok(files.includes('index.m3u8'));
});

test('a server-chosen name never decides where a segment lands', async () => {
  const evil = '..\\..\\..\\Startup\\x.bat';
  const server = createServer((req, res) => {
    const url = req.url ?? '';
    if (url.startsWith('/master.m3u8')) res.end('#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n/v/index.m3u8\n');
    else if (url.startsWith('/v/index.m3u8')) res.end(`#EXTM3U\n#EXTINF:1,\n${evil}\n#EXTINF:1,\ns1.m4s;rm\n`);
    else res.end('data');
  });
  await new Promise<void>((r) => server.listen(0, r));
  const port = (server.address() as { port: number }).port;
  const destDir = mkdtempSync(path.join(tmpdir(), 'hls-'));
  await mirror(`http://127.0.0.1:${port}/master.m3u8`, destDir).run(never, () => {});
  server.close();
  assert.deepEqual(readdirSync(path.join(destDir, 'video')).sort(), ['index.m3u8', 'seg-00001', 'seg-00002']);
});

test('localPath refuses Windows traversal names', () => {
  const dir = 'C:\\Users\\u\\AppData\\Roaming\\Fliks\\downloads\\1\\video';
  assert.equal(localPath(dir, 'seg-00001.m4s', path.win32), `${dir}\\seg-00001.m4s`);
  for (const name of ['..\\..\\x.bat', '..\\x.bat', '.', '', 'C:\\x.bat', '\\\\host\\share\\x']) {
    assert.throws(() => localPath(dir, name, path.win32), /unsafe local name/, name);
  }
});

test('mirrorHls waits out a 503 and starts over after download_restart', async () => {
  const hits = new Map<string, number>();
  const server = createServer((req, res) => {
    const url = req.url ?? '';
    const n = (hits.get(url) ?? 0) + 1;
    hits.set(url, n);
    if (url.startsWith('/master.m3u8')) {
      if (n === 1) {
        res.writeHead(503, { 'Retry-After': '1' }).end();
        return;
      }
      res.end('#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n/v/index.m3u8\n');
    } else if (url.startsWith('/v/index.m3u8')) {
      res.end('#EXTM3U\n#EXTINF:1,\ns0.m4s\n#EXTINF:1,\ns1.m4s\n');
    } else if (url.startsWith('/v/s1.m4s') && n === 1) {
      res.writeHead(409, { 'Content-Type': 'application/json' }).end('{"code":"download_restart"}');
    } else res.end('data');
  });
  await new Promise<void>((r) => server.listen(0, r));
  const port = (server.address() as { port: number }).port;
  const destDir = mkdtempSync(path.join(tmpdir(), 'hls-'));
  await mirror(`http://127.0.0.1:${port}/master.m3u8`, destDir).run(never, () => {});
  server.close();
  assert.equal(hits.get('/master.m3u8'), 3);
  assert.equal(hits.get('/v/s0.m4s'), 2);
  assert.deepEqual(readdirSync(path.join(destDir, 'video')).sort(), ['index.m3u8', 'seg-00001.m4s', 'seg-00002.m4s']);
});

test('video and audio playlists come first, then their segments in playback order, and the start plays early', async () => {
  const order: string[] = [];
  const server = createServer((req, res) => {
    const url = req.url ?? '';
    order.push(url);
    if (url === '/master.m3u8') {
      res.end(
        '#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",URI="/a/index.m3u8"\n#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="s",URI="/s/index.m3u8"\n#EXT-X-STREAM-INF:BANDWIDTH=1\n/v/index.m3u8\n',
      );
    } else if (url === '/v/index.m3u8') res.end('#EXTM3U\n#EXTINF:4,\nv0.m4s\n#EXTINF:4,\nv1.m4s\n');
    else if (url === '/a/index.m3u8') res.end('#EXTM3U\n#EXTINF:3,\na0.m4s\n#EXTINF:3,\na1.m4s\n#EXTINF:2,\na2.m4s\n');
    else if (url === '/s/index.m3u8') res.end('#EXTM3U\n#EXTINF:8,\ns0.vtt\n');
    else res.end('data');
  });
  await new Promise<void>((r) => server.listen(0, r));
  const port = (server.address() as { port: number }).port;
  const destDir = mkdtempSync(path.join(tmpdir(), 'hls-'));
  const copy = mirror(`http://127.0.0.1:${port}/master.m3u8`, destDir);
  assert.equal(await copy.partial(), null);

  const stop = new AbortController();
  await assert.rejects(copy.run(stop.signal, () => existsSync(path.join(destDir, 'audio0', 'seg-00001.m4s')) && stop.abort()), /abort/i);
  server.close();

  assert.deepEqual(order.filter((u) => /^\/[va]\//.test(u) && !u.endsWith('m3u8')), ['/v/v0.m4s', '/a/a0.m4s']);
  assert.deepEqual(await copy.partial(), { path: path.join(destDir, 'master.m3u8'), playableUntilS: 3 });
  assert.match(readFileSync(path.join(destDir, 'video', 'index.m3u8'), 'utf8'), /seg-00002\.m4s/);
});

test('a subtitle that never answers does not hold the picture back', async (t) => {
  const server = createServer((req, res) => {
    const url = req.url ?? '';
    if (url === '/master.m3u8') {
      res.end('#EXTM3U\n#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="s",URI="/s/index.m3u8"\n#EXT-X-STREAM-INF:BANDWIDTH=1\n/v/index.m3u8\n');
    } else if (url === '/v/index.m3u8') res.end('#EXTM3U\n#EXTINF:4,\nv0.m4s\n#EXTINF:4,\nv1.m4s\n');
    else if (url !== '/s/index.m3u8') res.end('data');
  });
  await new Promise<void>((r) => server.listen(0, r));
  t.after(() => {
    server.closeAllConnections();
    server.close();
  });
  const port = (server.address() as { port: number }).port;
  const destDir = mkdtempSync(path.join(tmpdir(), 'hls-'));
  const copy = mirror(`http://127.0.0.1:${port}/master.m3u8`, destDir);

  const stop = new AbortController();
  let both = () => {};
  const arrived = new Promise<void>((r) => (both = r));
  const run = copy.run(stop.signal, (received, total) => received === total - 1 && both());
  await arrived;
  assert.equal((await copy.partial())?.playableUntilS, 8);
  stop.abort();
  await assert.rejects(run, /abort/i);
});
