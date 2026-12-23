import assert from 'node:assert/strict';
import { createServer, request as httpRequest, type RequestListener } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test, { type TestContext } from 'node:test';
import { failureOf, fetchFile, renameOrKeep, restartPath } from './fetch-file.ts';

const SOURCE = '0123456789';

async function serve(t: TestContext, handler: RequestListener): Promise<string> {
  const server = createServer(handler);
  await new Promise<void>((r) => server.listen(0, r));
  t.after(() => server.close());
  return `http://127.0.0.1:${(server.address() as { port: number }).port}/f`;
}

function job(url: string, onBytes?: () => void) {
  const base = path.join(mkdtempSync(path.join(tmpdir(), 'fetch-')), 'm');
  const part = `${base}.part`;
  return { part, dest: `${base}.mkv`, run: () => fetchFile({ url, part, dest: () => `${base}.mkv`, resume: true, request: (u) => httpRequest(u), onBytes }) };
}

test('a .part is continued with a Range request', async (t) => {
  const url = await serve(t, (req, res) => {
    assert.equal(req.headers.range, 'bytes=4-');
    res.writeHead(206, { 'Content-Range': 'bytes 4-9/10' }).end(SOURCE.slice(4));
  });
  const { part, dest, run } = job(url);
  writeFileSync(part, SOURCE.slice(0, 4));
  assert.deepEqual(await run(), { path: dest, size: 10 });
  assert.equal(readFileSync(dest, 'utf8'), SOURCE);
});

for (const status of [416, 200]) {
  test(`a restart after a ${status} leaves the .part alone until the new file is whole`, async (t) => {
    const url = await serve(t, (req, res) => {
      if (req.headers.range && status === 416) res.writeHead(416).end();
      else res.writeHead(200, { 'Content-Length': '10' }).end(SOURCE);
    });
    let old = '';
    const { part, dest, run } = job(url, () => (old = readFileSync(part, 'utf8')));
    writeFileSync(part, 'stale-longer-than-source');
    await run();
    assert.equal(old, 'stale-longer-than-source');
    assert.equal(readFileSync(dest, 'utf8'), SOURCE);
    assert.ok(!existsSync(part) && !existsSync(restartPath(part)));
  });
}

test('a cut transfer keeps what arrived, and a full server is waited out', async (t) => {
  let n = 0;
  const url = await serve(t, (_req, res) => {
    if (n++ === 0) res.writeHead(429, { 'Retry-After': '1' }).end();
    else {
      res.writeHead(200, { 'Content-Length': '10' });
      res.write(SOURCE.slice(0, 4), () => setTimeout(() => res.destroy(), 20));
    }
  });
  const { part, run } = job(url);
  await assert.rejects(run(), (e) => failureOf(e) === 'network');
  assert.equal(readFileSync(part, 'utf8'), '0123');
});

test('failures carry their reason', async (t) => {
  for (const [status, body, failure] of [
    [403, '', 'refused'],
    [404, '', 'file_gone'],
    [410, '', 'file_gone'],
    [410, '{"code":"session_expired"}', 'session_lost'],
    [409, '{"code":"download_quota_reached"}', 'quota'],
    [429, '', 'network'],
    [500, '', 'unknown'],
    [502, '', 'network'],
    [503, '', 'network'],
    [504, '', 'network'],
  ] as const) {
    // A short `Retry-After`, so the capacity retries do not wait.
    const url = await serve(t, (_req, res) => void res.writeHead(status, { 'retry-after': '0.001' }).end(body));
    await assert.rejects(job(url).run(), (e) => failureOf(e) === failure, `${status}`);
  }
  assert.equal(failureOf(Object.assign(new Error('write'), { code: 'ENOSPC' })), 'no_space');
  assert.equal(failureOf(new Error('net::ERR_CONTENT_LENGTH_MISMATCH')), 'network');
  await assert.rejects(job('http://127.0.0.1:1/f').run(), (e) => failureOf(e) === 'network');
});

test('a locked file keeps its name instead of failing the download', async () => {
  const locked = () => Promise.reject(Object.assign(new Error('locked'), { code: 'EPERM' }));
  assert.equal(await renameOrKeep('a.part', 'a.mkv', locked, 0), 'a.part');
});
