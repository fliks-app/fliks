import { promises as fsp } from 'node:fs';
import path from 'node:path';
import type { Copy } from './copy.ts';
import { writeFileAtomic } from './atomic-file.ts';
import { RESTART_TRIES } from './download-parse.ts';
import { fetchFile, fetchText, renameOrKeep, RestartError, type RequestOpts } from './fetch-file.ts';

// Mirror a transcoded HLS stream to disk, the desktop equivalent of iOS's .movpkg / Android's
// ExoPlayer cache. Every playlist is written first, then the segments in playback order across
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

/** Writes the playlists into `dir` and returns every file they name, in fetch order. */
async function plan(dir: string, { masterUrl, quality, ...opts }: MirrorOpts): Promise<Part[]> {
  const origin = new URL(masterUrl).origin;
  const token = new URL(masterUrl).searchParams.get('token') ?? '';

  // Absolutise a playlist-relative URI and carry the stream token forward.
  const resolveFrom = (base: string, uri: string): string => {
    const abs = /^https?:/i.test(uri) ? uri : uri.startsWith('/') ? origin + uri : new URL(uri, base).toString();
    if (!token) return abs;
    const u = new URL(abs);
    if (!u.searchParams.has('token')) u.searchParams.set('token', token);
    return u.toString();
  };

  const mlines = (await fetchText(masterUrl, opts)).split(/\r?\n/);

  // Pick one variant: the rung whose URI matches the requested quality, else
  // the first listed. Every audio / subtitle rendition is kept.
  const variants: string[] = [];
  for (let i = 0; i < mlines.length; i++) {
    if (mlines[i].startsWith('#EXT-X-STREAM-INF')) variants.push((mlines[i + 1] ?? '').trim());
  }
  const chosenUri = variants.find((u) => quality && u.includes(`/${quality}/`)) ?? variants[0];
  if (!chosenUri) throw new Error('no variant in master playlist');

  const children: { url: string; dir: string }[] = [{ url: resolveFrom(masterUrl, chosenUri), dir: 'video' }];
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
        children.push({ url: resolveFrom(masterUrl, uriM[1]), dir: name });
        masterOut.push(line.replace(/URI="[^"]+"/, `URI="${name}/index.m3u8"`));
        continue;
      }
    }
    masterOut.push(line);
  }

  const parts: Part[] = [];
  for (const c of children) {
    const text = await fetchText(c.url, opts);
    const cdir = path.join(dir, c.dir);
    const played = PLAYED.test(c.dir);
    let at = 0;
    let seconds = 0;
    let n = 0;
    // Local names come from the position in the playlist, never from the server's text.
    const rewritten = text.split(/\r?\n/).map((line) => {
      const t = line.trim();
      const map = /^#EXT-X-MAP:URI="([^"]+)"/.exec(t)?.[1];
      if (map) {
        const name = `init${extensionOf(map)}`;
        parts.push({ url: resolveFrom(c.url, map), dest: localPath(cdir, name), at: -1 });
        return line.replace(/URI="[^"]+"/, `URI="${name}"`);
      }
      if (t.startsWith('#EXTINF:')) seconds = Number.parseFloat(t.slice(8)) || 0;
      if (!t || t.startsWith('#')) return line;
      const name = `seg-${String(++n).padStart(5, '0')}${extensionOf(t)}`;
      parts.push({ url: resolveFrom(c.url, t), dest: localPath(cdir, name), at: played ? at : -2 });
      at += seconds;
      return name;
    });
    writeFileAtomic(path.join(cdir, 'index.m3u8'), rewritten.join('\n'));
  }
  writeFileAtomic(path.join(dir, 'master.m3u8'), masterOut.join('\n'));
  return parts.sort((a, b) => a.at - b.at);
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
      const run = { ...opts, signal };
      for (let restarts = 0; ; restarts++) {
        const target = (await exists(restartDir)) ? restartDir : dir;
        try {
          const parts = await plan(target, run);
          let received = 0;
          for (const part of parts) {
            signal.throwIfAborted();
            // A file already on disk was completed by an earlier run (writes are atomic).
            if (!(await exists(part.dest))) {
              await fetchFile({ ...run, url: part.url, part: `${part.dest}.part`, dest: () => part.dest });
            }
            onProgress(++received, parts.length);
          }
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
    async discard() {
      await fsp.rm(dir, { recursive: true, force: true });
      await fsp.rm(restartDir, { recursive: true, force: true });
    },
  };
}
