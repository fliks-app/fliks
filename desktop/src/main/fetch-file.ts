import { createWriteStream, promises as fsp } from 'node:fs';
import path from 'node:path';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import type { ClientRequest } from 'node:http';
import type { DesktopDownloadFailure } from '../shared/contract.ts';
import { retryAfterMs, retryTries } from './download-parse.ts';

// The only HTTP-to-disk code of the downloads: retries, Range resume, atomic rename.

export type Headers = Record<string, string | string[] | undefined>;
export type RequestFn = (url: string) => Pick<ClientRequest, 'on' | 'end' | 'abort' | 'setHeader'>;

export interface RequestOpts {
  signal?: AbortSignal;
  /** Request factory; defaults to Electron's net (overridden by tests). */
  request?: RequestFn;
}

export class DownloadError extends Error {
  readonly failure: DesktopDownloadFailure;
  constructor(message: string, failure: DesktopDownloadFailure = 'unknown') {
    super(message);
    this.failure = failure;
  }
}

/** A 409 `download_restart`: the pinned session's init changed, the mirrored files no longer match. */
export class RestartError extends DownloadError {}

const NETWORK_CODES = new Set([
  'ECONNABORTED', 'ECONNREFUSED', 'ECONNRESET', 'EHOSTUNREACH', 'ENETDOWN', 'ENETUNREACH',
  'ENOTFOUND', 'EAI_AGAIN', 'EPIPE', 'ETIMEDOUT', 'ERR_STREAM_PREMATURE_CLOSE',
]);

export function failureOf(e: unknown): DesktopDownloadFailure {
  if (e instanceof DownloadError) return e.failure;
  const { code = '', message = '' } = (e ?? {}) as NodeJS.ErrnoException;
  if (code === 'ENOSPC' || code === 'EDQUOT') return 'no_space';
  // Electron's net reports `net::ERR_*`, Node a socket code.
  return message.startsWith('net::') || NETWORK_CODES.has(code) ? 'network' : 'unknown';
}

// Loaded lazily so the module imports under plain node.
const netRequest: RequestFn = (url) => {
  const { net } = require('electron') as typeof import('electron');
  const { fliksClientHeader } = require('./client-header') as typeof import('./client-header');
  return net.request({ url, headers: fliksClientHeader() }) as unknown as ReturnType<RequestFn>;
};

interface Response {
  status: number;
  headers: Headers;
  body: Readable;
}

function send(url: string, range: number, { signal, request = netRequest }: RequestOpts): Promise<Response> {
  return new Promise((resolve, reject) => {
    signal?.throwIfAborted();
    const req = request(url);
    let body: Readable | null = null;
    const abort = (): void => {
      try {
        req.abort();
      } catch {
        /* already ended */
      }
      body?.destroy(signal?.reason as Error);
      reject(signal?.reason);
    };
    // One signal serves every request of a copy: each takes its listener back.
    const release = (): void => signal?.removeEventListener('abort', abort);
    signal?.addEventListener('abort', abort, { once: true });
    if (range > 0) req.setHeader('Range', `bytes=${range}-`);
    req.on('response', (res) => {
      // Electron's IncomingMessage is a Readable at runtime; its types omit the stream methods.
      body = res as unknown as Readable;
      body.on('end', release).on('error', release);
      resolve({ status: res.statusCode ?? 0, headers: res.headers as Headers, body });
    });
    // Electron reports a connection cut mid-body here, and nothing on the body.
    req.on('error', (e) => {
      release();
      body?.destroy(e);
      reject(e);
    });
    req.end();
  });
}

async function text(body: Readable): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const c of body) chunks.push(c as Buffer);
  return Buffer.concat(chunks).toString('utf8');
}

async function refusal(res: Response): Promise<DownloadError> {
  const message = `HTTP ${res.status}`;
  if (res.status === 409) {
    const body = await text(res.body).catch(() => '');
    if (body.includes('download_restart')) return new RestartError('download_restart');
    return new DownloadError(message, body.includes('download_quota_reached') ? 'quota' : 'unknown');
  }
  if (res.status === 410 && (await text(res.body).catch(() => '')).includes('session_expired')) {
    return new DownloadError(message, 'session_lost');
  }
  res.body.resume();
  // The server is full, relocating or restarting, retries spent: a wait.
  if ([429, 502, 503, 504].includes(res.status)) return new DownloadError(message, 'network');
  const gone = res.status === 404 || res.status === 410;
  return new DownloadError(message, res.status === 401 || res.status === 403 ? 'refused' : gone ? 'file_gone' : 'unknown');
}

/** The response of `url`, waiting out 429 and 503; any other error status throws, except the 416 of a ranged request. */
async function open(url: string, range: number, opts: RequestOpts): Promise<Response> {
  for (let tries = 1; ; tries++) {
    const res = await send(url, range, opts);
    if (res.status < 400 || (res.status === 416 && range > 0)) return res;
    if (tries >= retryTries(res.status)) throw await refusal(res);
    res.body.resume();
    await new Promise<void>((resolve) => {
      const done = (): void => {
        clearTimeout(timer);
        opts.signal?.removeEventListener('abort', done);
        resolve();
      };
      const timer = setTimeout(done, retryAfterMs(res.headers['retry-after']));
      opts.signal?.addEventListener('abort', done, { once: true });
    });
    opts.signal?.throwIfAborted();
  }
}

export async function fetchText(url: string, opts: RequestOpts = {}): Promise<string> {
  return text((await open(url, 0, opts)).body);
}

const sizeOf = (p: string): Promise<number | null> => fsp.stat(p).then((s) => s.size, () => null);

/** Renames, waiting out a Windows lock; returns where the file is, `from` when the lock held. */
export async function renameOrKeep(from: string, to: string, rename = fsp.rename, waitMs = 200): Promise<string> {
  for (let tries = 1; ; tries++) {
    try {
      await rename(from, to);
      return to;
    } catch (e) {
      if (!['EPERM', 'EACCES', 'EBUSY'].includes((e as NodeJS.ErrnoException).code ?? '')) throw e;
      if (tries >= 5) return from;
      await new Promise((r) => setTimeout(r, waitMs));
    }
  }
}

export interface FetchFileOpts extends RequestOpts {
  url: string;
  /** Where the bytes land while the transfer runs; kept on failure when `resume` is set. */
  part: string;
  dest: (headers: Headers) => string;
  /** Continue a `.part` left by an earlier run. */
  resume?: boolean;
  onBytes?: (received: number, total: number) => void;
}

/** A transfer that cannot continue its `.part` writes here: the `.part` may be playing. */
export const restartPath = (part: string): string => `${part}.restart`;

export async function fetchFile(opts: FetchFileOpts): Promise<{ path: string; size: number }> {
  const { url, part, resume } = opts;
  const restart = restartPath(part);
  let target = resume && (await sizeOf(restart)) !== null ? restart : part;
  let offset = resume ? ((await sizeOf(target)) ?? 0) : 0;
  await fsp.mkdir(path.dirname(part), { recursive: true });

  let res = await open(url, offset, opts);
  // 416, or a 200 to a ranged request: the source no longer continues what is on disk.
  if (offset > 0 && res.status !== 206) {
    if (res.status === 416) {
      res.body.resume();
      res = await open(url, 0, opts);
    }
    target = restart;
    offset = 0;
  }

  const range = String(res.headers['content-range'] ?? '');
  const total = offset > 0 ? Number(/\/(\d+)\s*$/.exec(range)?.[1] ?? 0) : Number(res.headers['content-length'] ?? 0);
  let received = offset;
  try {
    await pipeline(
      res.body,
      async function* (chunks: AsyncIterable<Buffer>) {
        for await (const c of chunks) {
          received += c.length;
          opts.onBytes?.(received, total);
          yield c;
        }
      },
      createWriteStream(target, { flags: offset > 0 ? 'a' : 'w' }),
      { signal: opts.signal },
    );
  } catch (e) {
    if (!resume) await fsp.rm(target, { force: true });
    throw e;
  }

  const dest = opts.dest(res.headers);
  const landed = await renameOrKeep(target, dest);
  // A segment or sidecar is named by its playlist or key: it cannot stay a `.part`.
  if (landed !== dest && !resume) throw new DownloadError(`rename refused: ${path.basename(dest)}`);
  if (target === restart) await fsp.rm(part, { force: true }).catch(() => {});
  return { path: landed, size: received };
}
