import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { playableSeconds } from './playable-length.ts';

const dir = mkdtempSync(path.join(tmpdir(), 'len-'));
let n = 0;
function seconds(bytes: Buffer): Promise<number | null> {
  const file = path.join(dir, `${n++}.part`);
  writeFileSync(file, bytes);
  return playableSeconds(file);
}

const u32 = (...v: number[]) => Buffer.concat(v.map((x) => Buffer.from([x >>> 24, (x >>> 16) & 255, (x >>> 8) & 255, x & 255])));

// ── Matroska: ids with an 8-byte size, which any reader accepts.
const el = (id: number[], ...body: Buffer[]) => {
  const data = Buffer.concat(body);
  return Buffer.concat([Buffer.from(id), Buffer.from([1, 0, 0, 0]), u32(data.length), data]);
};
const cluster = (ms: number, payload: Buffer) =>
  el([0x1f, 0x43, 0xb6, 0x75], el([0xbf], u32(0)), el([0xe7], u32(ms)), el([0xa3], payload));

test('matroska: the last whole cluster timestamp, whatever the payload spells', async () => {
  const float = Buffer.alloc(4);
  float.writeFloatBE(10_000);
  const info = el([0x15, 0x49, 0xa9, 0x66], el([0x2a, 0xd7, 0xb1], u32(1_000_000)), el([0x44, 0x89], float));
  // A payload that reads as a cluster far beyond the duration.
  const fake = cluster(99_000_000, Buffer.alloc(4));
  const file = Buffer.concat([
    el([0x1a, 0x45, 0xdf, 0xa3]),
    el([0x18, 0x53, 0x80, 0x67], info, cluster(0, Buffer.alloc(64)), cluster(4000, fake)),
  ]);
  assert.equal(await seconds(file), 4);
  assert.equal(await seconds(file.subarray(0, file.length - fake.length - 40)), null);
  assert.equal(await seconds(file.subarray(0, 20)), null);
});

// ── MP4
const box = (type: string, ...body: Buffer[]) => {
  const data = Buffer.concat(body);
  return Buffer.concat([u32(data.length + 8), Buffer.from(type, 'latin1'), data]);
};

/** Ten one-second samples of 100 bytes, one chunk, its data at `offset`. */
function moov(offset: number): Buffer {
  const trak = box(
    'trak',
    box(
      'mdia',
      box('mdhd', u32(0, 0, 0, 1000, 10_000, 0)),
      box('hdlr', u32(0, 0), Buffer.from('vide', 'latin1')),
      box(
        'minf',
        box('stbl', box('stts', u32(0, 1, 10, 1000)), box('stsc', u32(0, 1, 1, 10, 1)), box('stsz', u32(0, 100, 10)), box('stco', u32(0, 1, offset))),
      ),
    ),
  );
  return box('moov', trak);
}

test('mp4: the samples present when the index is first, nothing when it is last', async () => {
  const ftyp = box('ftyp', u32(0, 0));
  const offset = ftyp.length + moov(0).length + 8;
  const front = Buffer.concat([ftyp, moov(offset), box('mdat', Buffer.alloc(1000))]);
  assert.equal(await seconds(front), 10);
  assert.equal(await seconds(front.subarray(0, offset + 350)), 3);
  assert.equal(await seconds(front.subarray(0, ftyp.length + 20)), null);

  const last = Buffer.concat([ftyp, box('mdat', Buffer.alloc(1000)), moov(ftyp.length + 8)]);
  assert.equal(await seconds(last.subarray(0, 600)), null);
});
