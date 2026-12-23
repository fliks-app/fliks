import type { TransferFailure as Failure } from '../download-status';
import { urlExpired } from './held-url';

/** What an HTTP answer, or the lack of one (status 0), says about a transfer a page runs itself. */
export function failureOfStatus(status: number, body = ''): Failure {
  // 429: the server is at its download capacity, a slot frees by itself. 502, 504, starting: it is restarting.
  if ([0, 429, 502, 504].includes(status) || (status === 503 && body.includes('errors.starting'))) return 'network';
  if (status === 401 || status === 403) return 'refused';
  // A restarted server dropped the session the URL names.
  if (status === 410 && body.includes('session_expired')) return 'session_lost';
  if (status === 404 || status === 410) return 'file_gone';
  return status === 409 && body.includes('download_quota_reached') ? 'quota' : 'unknown';
}

export function failureOfError(error: unknown): Failure {
  const e = error as { name?: string; message?: string; status?: unknown; error?: unknown };
  if (e?.name === 'QuotaExceededError') return 'no_space';
  // An `HttpErrorResponse`, from the token mint of a book file.
  if (typeof e?.status === 'number') return failureOfStatus(e.status, JSON.stringify(e.error ?? ''));
  // `fetch` rejects with a TypeError when nothing answered; the book store reports a status as "429 …".
  if (e?.name === 'TypeError') return 'network';
  const status = /^(\d{3}) /.exec(e?.message ?? '');
  return status ? failureOfStatus(Number(status[1])) : 'unknown';
}

/** A refusal of an expired URL is a wait: resuming renews it. */
export const heldFailure = (url: string | undefined, failure: Failure): Failure =>
  failure === 'refused' && urlExpired(url) ? 'network' : failure;
