import type { Media } from '../../core/services/api/media.service';

/** What a link to a title keeps in the browser history, which copies it: the long lists stay out.
 *  The whole title travels by reference in the navigation's `info`. */
export function historyCopy(media: Media): Media {
  return { ...media, files: undefined, seasons: undefined } as Media;
}
