import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { copyAt } from './copy.ts';

const base = () => path.join(mkdtempSync(path.join(tmpdir(), 'copy-')), '7');

test('a mirror that could not be swapped in is deleted with its whole bundle', async () => {
  const dir = base();
  mkdirSync(`${dir}.restart/video`, { recursive: true });
  writeFileSync(`${dir}.restart/video/seg-00001.m4s`, 'x');
  await copyAt(dir, undefined, path.join(`${dir}.restart`, 'master.m3u8')).delete();
  assert.ok(!existsSync(`${dir}.restart`));
});

test('an original is deleted finished or not', async () => {
  const dir = base();
  for (const file of [`${dir}.mkv`, `${dir}.part`, `${dir}.part.restart`]) writeFileSync(file, 'x');
  await copyAt(dir, undefined, `${dir}.mkv`).delete();
  assert.ok(![`${dir}.mkv`, `${dir}.part`, `${dir}.part.restart`].some((file) => existsSync(file)));
});
