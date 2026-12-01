/** Tries a download makes against a server at its download capacity (429) before it gives up. */
export const DOWNLOAD_CAPACITY_TRIES = 12;

/** Restarts a download makes on `download_restart` (a relocated pinned session wrote a different init) before it gives up. */
export const DOWNLOAD_RESTART_TRIES = 5;

/** The wait between those tries when the server names none. */
export const DOWNLOAD_CAPACITY_WAIT_MS = 5000;

/** `Retry-After` in milliseconds; 5 s when absent or not a number of seconds. */
export function retryAfterMs(header: string | null | undefined): number {
  const s = Number(header);
  return Number.isFinite(s) && s > 0 ? s * 1000 : DOWNLOAD_CAPACITY_WAIT_MS;
}
