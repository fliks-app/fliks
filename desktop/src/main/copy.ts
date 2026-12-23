import { promises as fsp } from 'node:fs';
import { fetchFile, restartPath, type Headers, type RequestOpts } from './fetch-file.ts';
import { resolveExt } from './download-parse.ts';
import { playableSeconds } from './playable-length.ts';

/** One offline copy on disk; an original is a single file, a transcoded rung an HLS bundle. */
export interface Copy {
  run(signal: AbortSignal, onProgress: (received: number, total: number) => void): Promise<{ path: string; size: number }>;
  /** What plays of an unfinished copy, from its start; null when nothing does. */
  partial(): Promise<{ path: string; playableUntilS: number } | null>;
  /** Deletes what an unfinished run left. */
  discard(): Promise<void>;
}

/** `base` is the copy's path without extension. */
export function originalCopy(url: string, base: string, opts: RequestOpts = {}): Copy {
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
    async discard() {
      await fsp.rm(part, { force: true });
      await fsp.rm(restartPath(part), { force: true });
    },
  };
}
