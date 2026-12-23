import { promises as fsp } from 'node:fs';
import path from 'node:path';
import type { Copy } from './copy.ts';
import { writeFileAtomic } from './atomic-file.ts';
import { RESTART_TRIES } from './download-parse.ts';
import { fetchFile, fetchText, renameOrKeep, RestartError, type RequestOpts } from './fetch-file.ts';

// Mirror a transcoded HLS stream to disk, the desktop equivalent of iOS's .movpkg / Android's
// ExoPlayer cache. The playlists are written first, then the segments in playback order across
// video and audio, so the start plays while the rest arrives and the backend's on-demand
// transcode advances linearly.

const MEDIA_EXTENSIONS = new Set(['.m4s', '.mp4', '.m4a', '.m4v', '.ts', '.aac', '.vtt', '.webvtt', '.srt']);
/** The child directories whose segments make up the picture and the sound. */
const PLAYED = /^(video|audio\d+)$/;

/** The server's file extension when it is a media one, else none: no other part of its name is reused locally. */
function extensionOf(uri: string): string {
  const ext = path.posix.extname(uri.split('?')[0]).toLowerCase();
  return MEDIA_EXTENSIONS.has(ext) ? ext : '';
}

/** `dir/name`, refusing a name that would land outside `dir` (`pathApi` lets tests use win32 rules). */
export function localPath(dir: string, name: string, pathApi: typeof path = path): string {
  const full = pathApi.resolve(dir, name);
  if (!full.startsWith(pathApi.resolve(dir) + pathApi.sep)) throw new Error(`unsafe local name: ${name}`);
  return full;
}

type Progress = (received: number, total: number) => void;

/** Absolutises a playlist-relative URI and carries the master's stream token forward. */
function resolveFrom(masterUrl: string, base: string, uri: string): string {
  const master = new URL(masterUrl);
  const token = master.searchParams.get('token') ?? '';
  const abs = /^https?:/i.test(uri) ? uri : uri.startsWith('/') ? master.origin + uri : new URL(uri, base).toString();
  if (!token) return abs;
  const u = new URL(abs);
  if (!u.searchParams.has('token')) u.searchParams.set('token', token);
  return u.toString();
}

const exists = (p: string): Promise<boolean> =>
  fsp.access(p).then(
    () => true,
    () => false,
  );

interface Part {
  url: string;
  dest: string;
  /** Playback time it starts at; init segments and subtitles come first. */
  at: number;
}

interface MirrorOpts extends RequestOpts {
  masterUrl: string;
  quality: string | undefined;
}

interface Playlist {
  url: string;
  /** The child directory it is mirrored into. */
  name: string;
}

/** Writes the local master into `dir`; returns the playlists it names. */
async function writeMaster(dir: string, { masterUrl, quality, ...opts }: MirrorOpts): Promise<Playlist[]> {
  const mlines = (await fetchText(masterUrl, opts)).split(/\r?\n/);

  // Pick one variant: the rung whose URI matches the requested quality, else
  // the first listed. Every audio / subtitle rendition is kept.
  const variants: string[] = [];
  for (let i = 0; i < mlines.length; i++) {
    if (mlines[i].startsWith('#EXT-X-STREAM-INF')) variants.push((mlines[i + 1] ?? '').trim());
  }
  const chosenUri = variants.find((u) => quality && u.includes(`/${quality}/`)) ?? variants[0];
  if (!chosenUri) throw new Error('no variant in master playlist');

  const children: Playlist[] = [{ url: resolveFrom(masterUrl, masterUrl, chosenUri), name: 'video' }];
  const masterOut: string[] = [];
  let audioN = 0;
  let subN = 0;
  for (let i = 0; i < mlines.length; i++) {
    const line = mlines[i];
    if (line.startsWith('#EXT-X-STREAM-INF')) {
      const uri = (mlines[i + 1] ?? '').trim();
      i++;
      if (uri === chosenUri) masterOut.push(line, 'video/index.m3u8');
      continue; // drop non-chosen rungs
    }
    if (line.startsWith('#EXT-X-MEDIA:')) {
      const uriM = /URI="([^"]+)"/.exec(line);
      const isAudio = /TYPE=AUDIO/.test(line);
      if (uriM && (isAudio || /TYPE=SUBTITLES/.test(line))) {
        const name = isAudio ? `audio${audioN++}` : `subs${subN++}`;
        children.push({ url: resolveFrom(masterUrl, masterUrl, uriM[1]), name });
        masterOut.push(line.replace(/URI="[^"]+"/, `URI="${name}/index.m3u8"`));
        continue;
      }
    }
    masterOut.push(line);
  }
  writeFileAtomic(path.join(dir, 'master.m3u8'), masterOut.join('\n'));
  return children;
}

/** Writes one local child playlist and returns the files it names, with their playback time. */
async function writePlaylist(dir: string, child: Playlist, { masterUrl, ...opts }: MirrorOpts): Promise<Part[]> {
  const text = await fetchText(child.url, opts);
  const cdir = path.join(dir, child.name);
  const parts: Part[] = [];
  let at = 0;
  let seconds = 0;
  let n = 0;
  // Local names come from the position in the playlist, never from the server's text.
  const rewritten = text.split(/\r?\n/).map((line) => {
    const t = line.trim();
    const map = /^#EXT-X-MAP:URI="([^"]+)"/.exec(t)?.[1];
    if (map) {
      const name = `init${extensionOf(map)}`;
      parts.push({ url: resolveFrom(masterUrl, child.url, map), dest: localPath(cdir, name), at: -1 });
      return line.replace(/URI="[^"]+"/, `URI="${name}"`);
    }
    if (t.startsWith('#EXTINF:')) seconds = Number.parseFloat(t.slice(8)) || 0;
    if (!t || t.startsWith('#')) return line;
    const name = `seg-${String(++n).padStart(5, '0')}${extensionOf(t)}`;
    parts.push({ url: resolveFrom(masterUrl, child.url, t), dest: localPath(cdir, name), at });
    at += seconds;
    return name;
  });
  writeFileAtomic(path.join(cdir, 'index.m3u8'), rewritten.join('\n'));
  return parts;
}

/** Fetches into `dir`: video and audio in playback order, the subtitles beside them as they can take minutes. */
async function mirrorInto(dir: string, opts: MirrorOpts & { signal: AbortSignal }, onProgress: Progress): Promise<void> {
  const children = await writeMaster(dir, opts);
  const played: Part[] = [];
  for (const child of children.filter((c) => PLAYED.test(c.name))) played.push(...(await writePlaylist(dir, child, opts)));
  played.sort((a, b) => a.at - b.at);
  const subtitles = children.filter((c) => !PLAYED.test(c.name));

  // A subtitle rendition counts as one step: its files are only known once its playlist answers.
  const total = played.length + subtitles.length;
  let received = 0;
  const failed = new AbortController();
  const run = { ...opts, signal: AbortSignal.any([opts.signal, failed.signal]) };
  const fetchPart = async (part: Part): Promise<void> => {
    run.signal.throwIfAborted();
    // A file already on disk was completed by an earlier run (writes are atomic).
    if (!(await exists(part.dest))) await fetchFile({ ...run, url: part.url, part: `${part.dest}.part`, dest: () => part.dest });
  };
  const lane = (work: () => Promise<void>): Promise<void> =>
    work().catch((e) => {
      failed.abort(e);
      throw e;
    });
  // Both lanes are awaited, so nothing still writes once this returns.
  await Promise.allSettled([
    lane(async () => {
      for (const part of played) {
        await fetchPart(part);
        onProgress(++received, total);
      }
    }),
    lane(async () => {
      for (const child of subtitles) {
        for (const part of await writePlaylist(dir, child, run)) await fetchPart(part);
        onProgress(++received, total);
      }
    }),
  ]);
  opts.signal.throwIfAborted();
  failed.signal.throwIfAborted();
}

/** Seconds of `dir`'s playlist whose segments are all on disk, from the start. */
async function contiguousSeconds(dir: string): Promise<number> {
  const text = await fsp.readFile(path.join(dir, 'index.m3u8'), 'utf8');
  let total = 0;
  let seconds = 0;
  for (const line of text.split('\n')) {
    const t = line.trim();
    const map = /^#EXT-X-MAP:URI="([^"]+)"/.exec(t)?.[1];
    if (map && !(await exists(path.join(dir, map)))) return 0;
    if (t.startsWith('#EXTINF:')) seconds = Number.parseFloat(t.slice(8)) || 0;
    if (!t || t.startsWith('#')) continue;
    if (!(await exists(path.join(dir, t)))) break;
    total += seconds;
  }
  return total;
}

/** `dir` holds the bundle; a restart mirrors beside it and swaps at the end, as the old one may be playing. */
export function mirrorCopy(dir: string, opts: MirrorOpts): Copy {
  const restartDir = `${dir}.restart`;
  return {
    async run(signal, onProgress) {
      for (let restarts = 0; ; restarts++) {
        const target = (await exists(restartDir)) ? restartDir : dir;
        try {
          await mirrorInto(target, { ...opts, signal }, onProgress);
          let landed = target;
          if (target !== dir) {
            await fsp.rm(dir, { recursive: true, force: true }).catch(() => {});
            landed = await renameOrKeep(target, dir).catch(() => target);
          }
          return { path: path.join(landed, 'master.m3u8'), size: 0 };
        } catch (e) {
          if (!(e instanceof RestartError) || restarts >= RESTART_TRIES) throw e;
          await fsp.rm(restartDir, { recursive: true, force: true });
          await fsp.mkdir(restartDir, { recursive: true });
        }
      }
    },
    async partial() {
      try {
        const played = (await fsp.readdir(dir)).filter((name) => PLAYED.test(name));
        const seconds = await Promise.all(played.map((name) => contiguousSeconds(path.join(dir, name))));
        const playableUntilS = seconds.length ? Math.min(...seconds) : 0;
        return playableUntilS > 0 ? { path: path.join(dir, 'master.m3u8'), playableUntilS } : null;
      } catch {
        return null;
      }
    },
    async delete() {
      await fsp.rm(dir, { recursive: true, force: true });
      await fsp.rm(restartDir, { recursive: true, force: true });
    },
  };
}
