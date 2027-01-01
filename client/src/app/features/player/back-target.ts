export interface BackTargetInput {
  /** Page that opened the player, null on a deep link or reload. */
  origin: string | null;
  mediaId: number;
  /** The title's own page, as the playback source spells it. */
  detail: string;
}

/** Where leaving the player goes: the page that opened it, except from the media's own detail pages, which land on
 *  the episode to resume or watch next. */
export function backTarget(i: BackTargetInput): string {
  if (!i.mediaId) return i.origin ?? '/';
  if (!i.origin) return i.detail;
  const path = i.origin.split(/[?#]/)[0];
  const own = [`/movies/${i.mediaId}`, `/series/${i.mediaId}`];
  const ownDetail = own.includes(path) || path.startsWith(`/series/${i.mediaId}/episode/`);
  return ownDetail ? i.detail : i.origin;
}
