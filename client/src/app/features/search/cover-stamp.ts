import { clearPosterStamps, stampPosterNamed } from '../../shared/utils/view-transition';
import type { MusicItem } from './music-rows';

/** Names the cover about to open with the name of the page's own (`person-avatar-<id>`, `media-poster-<id>`); only that one carries it. */
export function stampCover(el: HTMLElement | null | undefined, i: Pick<MusicItem, 'kind' | 'mediaId' | 'personId'>): void {
  if (!el || !('startViewTransition' in document)) return;
  const name = i.kind === 'artist' ? (i.personId != null ? `person-avatar-${i.personId}` : null) : i.mediaId != null ? `media-poster-${i.mediaId}` : null;
  if (name) stampPosterNamed(el, name);
  else clearPosterStamps();
}
