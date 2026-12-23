import { promises as fsp } from 'node:fs';

// Seconds playable from the start of an original that is still downloading. Matroska and MP4 with
// its index first; `null` otherwise. Never more than the truth.

type FileHandle = Awaited<ReturnType<typeof fsp.open>>;

async function read(fh: FileHandle, position: number, length: number): Promise<Buffer> {
  const buf = Buffer.alloc(Math.max(0, length));
  const { bytesRead } = await fh.read(buf, 0, buf.length, position);
  return buf.subarray(0, bytesRead);
}

// ── Matroska ──

const SEGMENT = 0x18538067;
const INFO = 0x1549a966;
const TIMESTAMP_SCALE = 0x2ad7b1;
const DURATION = 0x4489;
const CLUSTER = Buffer.from([0x1f, 0x43, 0xb6, 0x75]);
const CLUSTER_TIMESTAMP = 0xe7;

/** A variable-length integer; ids keep their marker bit. */
function vint(b: Buffer, at: number, keepMarker: boolean): { value: number; length: number } | null {
  const first = b[at];
  if (!first) return null;
  const length = Math.clz32(first) - 23;
  if (at + length > b.length) return null;
  let value = keepMarker ? first : first & (0xff >> length);
  for (let i = 1; i < length; i++) value = value * 256 + b[at + i];
  return { value, length };
}

function element(b: Buffer, at: number): { id: number; size: number; data: number } | null {
  const id = vint(b, at, true);
  const size = id && vint(b, at + id.length, false);
  return id && size ? { id: id.value, size: size.value, data: at + id.length + size.length } : null;
}

const uint = (b: Buffer): number => b.reduce((n, byte) => n * 256 + byte, 0);

/** Seconds per tick and total ticks, from the segment's Info. */
function matroskaInfo(head: Buffer): { scale: number; duration: number } | null {
  let at = 0;
  let inSegment = false;
  for (let el = element(head, at); el; el = element(head, at)) {
    if (el.id === SEGMENT) {
      inSegment = true;
      at = el.data;
      continue;
    }
    if (inSegment && el.id === INFO) {
      let scale = 1_000_000;
      let duration = 0;
      const end = el.data + el.size;
      for (let c = element(head, el.data); c && c.data + c.size <= end; c = element(head, c.data + c.size)) {
        const value = head.subarray(c.data, c.data + c.size);
        if (c.id === TIMESTAMP_SCALE) scale = uint(value);
        else if (c.id === DURATION) duration = c.size === 4 ? value.readFloatBE(0) : value.readDoubleBE(0);
      }
      return { scale: scale / 1e9, duration };
    }
    at = el.data + el.size;
  }
  return null;
}

/** The timestamp of the last cluster in `tail`, in ticks; random payload bytes can spell a cluster id. */
function lastClusterTime(tail: Buffer, duration: number): number | null {
  for (let at = tail.lastIndexOf(CLUSTER); at >= 0; at = at > 0 ? tail.lastIndexOf(CLUSTER, at - 1) : -1) {
    const cluster = element(tail, at);
    if (!cluster) continue;
    // mkvmerge writes the timestamp first, FFmpeg after a CRC.
    let child = element(tail, cluster.data);
    for (let i = 0; child && i < 3; i++, child = element(tail, child.data + child.size)) {
      if (child.id !== CLUSTER_TIMESTAMP) continue;
      if (child.size > 8 || child.data + child.size > tail.length) break;
      const time = uint(tail.subarray(child.data, child.data + child.size));
      if (!duration || time <= duration) return time;
      break;
    }
  }
  return null;
}

async function matroskaSeconds(fh: FileHandle, size: number): Promise<number | null> {
  const info = matroskaInfo(await read(fh, 0, Math.min(size, 1 << 20)));
  if (!info) return null;
  // A very high bitrate can make a cluster larger than the first window.
  for (const window of [8 << 20, 64 << 20]) {
    const tail = await read(fh, Math.max(0, size - window), Math.min(size, window));
    const time = lastClusterTime(tail, info.duration);
    if (time !== null) return time * info.scale;
    if (size <= window) break;
  }
  return null;
}

// ── MP4 ──

interface Box {
  type: string;
  body: Buffer;
}

function* boxes(b: Buffer): Generator<Box> {
  for (let at = 0; at + 8 <= b.length; ) {
    let size = b.readUInt32BE(at);
    let header = 8;
    if (size === 1 && at + 16 <= b.length) {
      size = Number(b.readBigUInt64BE(at + 8));
      header = 16;
    }
    if (size < header) return;
    yield { type: b.toString('latin1', at + 4, at + 8), body: b.subarray(at + header, at + size) };
    at += size;
  }
}

function child(b: Buffer | undefined, ...path: string[]): Buffer | undefined {
  for (const type of path) {
    if (!b) return undefined;
    b = [...boxes(b)].find((x) => x.type === type)?.body;
  }
  return b;
}

/** Entries of a sample table: `count` at `skip - 4`, then `width` 32-bit words each. */
function table(b: Buffer, width: number, skip = 8): number[][] {
  const count = b.readUInt32BE(skip - 4);
  return Array.from({ length: count }, (_, i) => Array.from({ length: width }, (_, j) => b.readUInt32BE(skip + (i * width + j) * 4)));
}

/** Seconds of one track whose samples all lie below `have` bytes. */
function trackSeconds(trak: Buffer, have: number): number | null {
  const mdia = child(trak, 'mdia');
  const mdhd = child(mdia, 'mdhd');
  const stbl = child(mdia, 'minf', 'stbl');
  const stts = child(stbl, 'stts');
  const stsc = child(stbl, 'stsc');
  const stsz = child(stbl, 'stsz');
  const stco = child(stbl, 'stco');
  const co64 = child(stbl, 'co64');
  if (!mdhd || !stts || !stsc || !stsz || (!stco && !co64)) return null;

  const timescale = mdhd.readUInt32BE(mdhd[0] === 1 ? 20 : 12);
  const offsets = stco ? table(stco, 1).map(([o]) => o) : table(co64!, 2).map(([hi, lo]) => hi * 2 ** 32 + lo);
  const uniform = stsz.readUInt32BE(4);
  const count = stsz.readUInt32BE(8);
  const chunks = table(stsc, 3);
  // A fragmented file keeps its samples elsewhere.
  if (!count || !timescale) return null;

  let sample = 0;
  let entry = 0;
  chunked: for (let chunk = 0; chunk < offsets.length; chunk++) {
    while (entry + 1 < chunks.length && chunks[entry + 1][0] <= chunk + 1) entry++;
    let at = offsets[chunk];
    for (let i = 0; i < chunks[entry][1]; i++) {
      if (sample >= count) break chunked;
      at += uniform || stsz.readUInt32BE(12 + sample * 4);
      if (at > have) break chunked;
      sample++;
    }
  }

  let ticks = 0;
  let left = sample;
  for (const [n, delta] of table(stts, 2)) {
    const used = Math.min(n, left);
    ticks += used * delta;
    left -= used;
  }
  return ticks / timescale;
}

async function mp4Seconds(fh: FileHandle, size: number): Promise<number | null> {
  for (let at = 0; at + 8 <= size; ) {
    const head = await read(fh, at, 16);
    let length = head.readUInt32BE(0);
    if (length === 1 && head.length === 16) length = Number(head.readBigUInt64BE(8));
    if (length < 8) return null;
    if (head.toString('latin1', 4, 8) === 'moov') {
      if (at + length > size) return null;
      const moov = child(await read(fh, at, length), 'moov')!;
      const tracks = [...boxes(moov)]
        .filter((b) => b.type === 'trak')
        // Chapter and subtitle tracks are sparse: they would not say what plays.
        .filter((t) => ['vide', 'soun'].includes(child(t.body, 'mdia', 'hdlr')?.toString('latin1', 8, 12) ?? ''))
        .map((t) => trackSeconds(t.body, size));
      return tracks.length && tracks.every((s) => s !== null) ? Math.min(...(tracks as number[])) : null;
    }
    at += length;
  }
  return null;
}

export async function playableSeconds(file: string): Promise<number | null> {
  const fh = await fsp.open(file, 'r').catch(() => null);
  if (!fh) return null;
  try {
    const { size } = await fh.stat();
    const magic = await read(fh, 0, 8);
    if (magic.length < 8) return null;
    const seconds =
      magic.readUInt32BE(0) === 0x1a45dfa3
        ? await matroskaSeconds(fh, size)
        : magic.toString('latin1', 4, 8) === 'ftyp'
          ? await mp4Seconds(fh, size)
          : null;
    return seconds && seconds > 0 ? seconds : null;
  } catch {
    // A truncated header reads out of bounds: not playable yet.
    return null;
  } finally {
    await fh.close();
  }
}
