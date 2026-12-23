import { existsSync, promises as fsp } from 'node:fs';
import path from 'node:path';
import { fetchFile, restartPath, type Headers, type RequestOpts } from './fetch-file.ts';
import { resolveExt } from './download-parse.ts';
import { playableSeconds } from './playable-length.ts';
import { mirrorCopy } from './hls-mirror.ts';

/** One offline copy on disk; an original is a single file, a transcoded rung an HLS bundle. */
export interface Copy {
  run(signal: AbortSignal, onProgress: (received: number, total: number) => void): Promise<{ path: string; size: number }>;
  /** What plays of an unfinished copy, from its start; null when nothing does. */
  partial(): Promise<{ path: string; playableUntilS: number } | null>;
  /** Everything the copy has on disk, finished or not. */
  delete(): Promise<void>;
}

/** The copy at `base`; without a request, the finished file or what is on disk says which kind it is. */
export function copyAt(base: string, req?: { url: string; quality?: string }, finished?: string): Copy {
  // A `.m3u8` source is a transcoded stream, mirrored as a bundle.
  const mirrored = req
    ? /\.m3u8(\?|$)/i.test(req.url)
    : finished
      ? path.basename(finished) === 'master.m3u8'
      : existsSync(base) || existsSync(`${base}.restart`);
  return mirrored
    ? mirrorCopy(base, { masterUrl: req?.url ?? '', quality: req?.quality })
    : originalCopy(req?.url ?? '', base, {}, finished);
}

/** `base` is the copy's path without extension, `finished` the file it landed in. */
export function originalCopy(url: string, base: string, opts: RequestOpts = {}, finished?: string): Copy {
  const part = `${base}.part`;
  return {
    run: (signal, onProgress) =>
      fetchFile({
        ...opts,
        url,
        part,
        signal,
        resume: true,
        onBytes: onProgress,
        dest: (headers: Headers) => `${base}${resolveExt(headers as Record<string, string | string[]>)}`,
      }),
    async partial() {
      const playableUntilS = await playableSeconds(part);
      return playableUntilS ? { path: part, playableUntilS } : null;
    },
    async delete() {
      for (const file of [part, restartPath(part), finished]) if (file) await fsp.rm(file, { force: true });
    },
  };
}
