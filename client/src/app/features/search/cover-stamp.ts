import { clearPosterStamps, previewPosterName, renameStamp, stampPosterNamed } from '../../shared/utils/view-transition';
import { albumTarget, type MusicItem } from './music-rows';

/** The name of the page a row opens carries on its hero: the library's, else the catalog's. */
export function coverName(i: MusicItem): string | null {
  if (i.kind === 'artist') return i.personId != null ? `person-avatar-${i.personId}` : i.artist ? previewPosterName('artist', i.artist.provider, i.artist.externalId) : null;
  if (i.mediaId != null) return `media-poster-${i.mediaId}`;
  const t = albumTarget(i);
  return t ? previewPosterName('album', t.provider, t.externalId) : null;
}

/** Names the cover about to open with the name of the page's own; only that one carries it. */
export function stampCover(el: HTMLElement | null | undefined, i: MusicItem): void {
  if (!el || !('startViewTransition' in document)) return;
  const name = coverName(i);
  if (name) stampPosterNamed(el, name);
  else clearPosterStamps();
}

/** The row was resolved to other ids after the press: its cover takes the final page's name. */
export function restampCover(i: MusicItem): void {
  const name = coverName(i);
  if (name) renameStamp(name);
}
