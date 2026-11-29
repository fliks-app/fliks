/** Tries a download makes against a server at its download capacity (429) before it gives up. */
export const DOWNLOAD_CAPACITY_TRIES = 12;

/** `Retry-After` in milliseconds; 5 s when absent or not a number of seconds. */
export function retryAfterMs(header: string | null | undefined): number {
  const s = Number(header);
  return (Number.isFinite(s) && s > 0 ? s : 5) * 1000;
}
