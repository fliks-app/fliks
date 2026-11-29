import type { Media } from '../../../core/services/api/media.service';
import type { AudioRequest } from '../../../core/services/audio-player/audio-player.service';
import type { PodcastDetail, PodcastEpisode } from '../../../core/services/api/podcast.models';

/** The MD of a podcast show: `podcast` is absent on other kinds, and a card handoff carries the list shape without episodes. */
export type PodcastMedia = Media & { podcast: PodcastDetail };

export function asPodcastMedia(m: Media | null): PodcastMedia | null {
  return m?.type === 'podcast' && Array.isArray((m as Partial<PodcastMedia>).podcast?.episodes) ? (m as PodcastMedia) : null;
}

const NEW_DAYS = 7;

/** An episode nobody started, published within the last week. */
export function isNewEpisode(e: PodcastEpisode, now = Date.now()): boolean {
  return !e.played && e.positionSeconds === 0 && !!e.publishedAt && now - Date.parse(e.publishedAt) <= NEW_DAYS * 86_400_000;
}

/** What the audio player plays of an episode: the show as its artist and cover. */
export function episodeRequest(m: Media, e: PodcastEpisode): AudioRequest {
  return { mediaId: m.id, itemId: e.itemId, title: e.title, artist: m.title, coverUrl: m.posterUrl };
}
