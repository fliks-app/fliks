import type { DownloadFailure } from '../download-status';

/** What an HTTP answer, or the lack of one (status 0), says about a transfer a page runs itself. */
export function failureOfStatus(status: number): DownloadFailure | 'network' {
  if (status === 0) return 'network';
  if (status === 401 || status === 403) return 'refused';
  if (status === 404 || status === 410) return 'file_gone';
  return status === 429 ? 'quota' : 'unknown';
}

export function failureOfError(error: unknown): DownloadFailure | 'network' {
  const e = error as { name?: string; message?: string };
  if (e?.name === 'QuotaExceededError') return 'no_space';
  // `fetch` rejects with a TypeError when nothing answered; the book store reports a status as "429 …".
  if (e?.name === 'TypeError') return 'network';
  const status = /^(\d{3}) /.exec(e?.message ?? '');
  return status ? failureOfStatus(Number(status[1])) : 'unknown';
}
