import type { DownloadTarget } from './download-manager.service';

/** Room left free on the device once the trip is downloaded. */
export const TRIP_RESERVE_BYTES = 1024 ** 3;

export interface TripCandidate extends DownloadTarget {
  mediaFileId: number;
  /** What is left to watch of it. */
  secondsLeft: number;
  onDevice: boolean;
}

/** Bytes of a download; `unknown` when the server gives no estimate, `unavailable` when there is nothing to download. */
export type TripSize = number | 'unknown' | 'unavailable';

/** `bytes` is null when the size is unknown. */
export type TripPick = TripCandidate & { bytes: number | null };

export interface TripPlan {
  /** What to download, in watching order. */
  picks: TripPick[];
  /** Watching time covered, what is already on the device included. */
  seconds: number;
  onDeviceSeconds: number;
  /** Something was left out for lack of space. */
  full: boolean;
}

/** Fills `targetSeconds`: started titles first, then one episode per series in turn, within the budget.
 *  `sizeOf` is undefined while a size has not been asked for. */
export function planTrip(
  started: readonly TripCandidate[],
  series: readonly (readonly TripCandidate[])[],
  targetSeconds: number,
  sizeOf: (mediaFileId: number) => TripSize | undefined,
  budgetBytes: number,
): TripPlan {
  const seen = new Set<string>();
  // Never two copies of one file, nor of one title in two versions.
  const fresh = (c: TripCandidate) => {
    const keys = [`file ${c.mediaFileId}`, `title ${c.mediaId} ${c.episodeId ?? ''}`];
    if (keys.some((k) => seen.has(k))) return false;
    keys.forEach((k) => seen.add(k));
    return c.secondsLeft > 0;
  };
  const queue = started.filter(fresh);
  const rest = series.map((s) => s.filter(fresh));
  for (let i = 0; rest.some((s) => i < s.length); i++) queue.push(...rest.flatMap((s) => s.slice(i, i + 1)));

  const picks: TripPick[] = [];
  // A series ends at its first episode that does not fit: the later ones make no sense without it.
  const ended = new Set<number>();
  let seconds = 0;
  let onDeviceSeconds = 0;
  let bytes = 0;
  let full = false;
  for (const c of queue) {
    if (seconds >= targetSeconds) break;
    if (ended.has(c.mediaId)) continue;
    if (c.onDevice) {
      onDeviceSeconds += c.secondsLeft;
    } else {
      const size = sizeOf(c.mediaFileId);
      if (size === 'unavailable') continue;
      const known = typeof size === 'number' ? size : 0;
      if (bytes + known > budgetBytes) {
        full = true;
        if (c.episodeId != null) ended.add(c.mediaId);
        continue;
      }
      bytes += known;
      picks.push({ ...c, bytes: typeof size === 'number' ? size : null });
    }
    seconds += c.secondsLeft;
  }
  return { picks, seconds, onDeviceSeconds, full };
}
