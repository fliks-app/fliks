import type { StreamingApiService } from '../api/streaming-api.service';
import type { DownloadTask } from '../download-cache.service';
import { jwtTimes } from '../../utils/jwt';

/** A stream token closer than this to its end is renewed: `ensureStreamToken` mints below it. */
export const URL_RENEW_MS = 30 * 60 * 1000;
/** How long the server revives a dropped download session (engine `pinned_revive_ttl_ms`). */
const SESSION_REVIVE_MS = 24 * 3600 * 1000;

const queryOf = (url: string | undefined) => new URLSearchParams(url?.split('?')[1]);

const timesOf = (url: string | undefined) => jwtTimes(queryOf(url).get('token'));

export const urlExpired = (url: string | undefined): boolean => (timesOf(url)?.expiresAt ?? Infinity) <= Date.now();

/** A held URL dies with its token. Within `margin` of that: a new token on the same session while the server can still
 *  revive it, else what `reopen` gives. Null while the URL has time left. */
export async function renewUrl(
  task: DownloadTask,
  margin: number,
  api: StreamingApiService,
  reopen: () => Promise<Partial<DownloadTask>>,
  newToken?: () => Promise<string | null>,
): Promise<Partial<DownloadTask> | null> {
  const times = timesOf(task.hlsUrl);
  const expiresAt = task.downloadToken?.expiresAt ?? times?.expiresAt;
  if (expiresAt == null || expiresAt - Date.now() >= margin) return null;
  // The token was minted while the session lived, so a younger one than the window means it still revives.
  if (newToken && task.hlsUrl && (!task.sessionId || Date.now() - (times?.issuedAt ?? 0) < SESSION_REVIVE_MS)) {
    const token = await newToken();
    if (!token) throw new Error('no token to renew the download with');
    const query = queryOf(task.hlsUrl);
    query.set('token', token);
    return { hlsUrl: `${task.hlsUrl.split('?')[0]}?${query}` };
  }
  const opened = await reopen();
  if (task.sessionId) api.stopSession(task.sessionId).catch(() => {});
  return opened;
}
