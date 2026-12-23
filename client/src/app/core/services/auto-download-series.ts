import type { Media } from './api/media.service';
import { episodeTarget } from './download-manager.service';
import { afterLastWatched } from '../utils/after-last-watched';

/** The first `keep` episodes with a file after the last watched one, in season then episode order; specials are skipped. */
export function pickNextEpisodes(media: Media, watched: ReadonlySet<number>, keep: number) {
  const episodes = [...(media.seasons ?? [])]
    .filter((s) => s.seasonNumber > 0)
    .sort((a, b) => a.seasonNumber - b.seasonNumber)
    .flatMap((s) =>
      [...(s.episodes ?? [])]
        .sort((a, b) => a.episodeNumber - b.episodeNumber)
        .map((episode) => ({ season: s.seasonNumber, episode })),
    );
  return afterLastWatched(episodes, ({ episode }) => watched.has(episode.id))
    .map(({ season, episode }) => episodeTarget(media, season, episode))
    .filter((t) => t !== null)
    .slice(0, keep);
}
