/** What follows the last watched one, where Continue watching goes on: an earlier gap is not gone back to. */
export function afterLastWatched<T>(items: readonly T[], watched: (item: T) => boolean): T[] {
  return items.slice(items.reduce((from, item, i) => (watched(item) ? i + 1 : from), 0));
}
