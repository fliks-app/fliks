import assert from 'node:assert/strict';
import { promises as fsp } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileExists } from './file-exists.ts';

test('a file is missing only when its folder is there', async (t) => {
  const dir = await fsp.mkdtemp(path.join(os.tmpdir(), 'fliks-exists-'));
  t.after(() => fsp.rm(dir, { recursive: true, force: true }));
  const file = path.join(dir, 'book');
  assert.equal(await fileExists(file), false);
  await fsp.writeFile(file, 'x');
  assert.equal(await fileExists(file), true);
  await assert.rejects(fileExists(path.join(dir, 'unmounted', 'book')), { code: 'ENOENT' });
  // A path through a file: any other error says nothing about it either.
  await assert.rejects(fileExists(path.join(file, 'book')), { code: 'ENOTDIR' });
});
