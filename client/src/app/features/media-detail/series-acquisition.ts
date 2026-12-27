import { videoProfiled, type AcquisitionFacts } from '../../core/acquisition/acquisition-view';
import type { Media } from '../../core/services/api/media.service';

/** The facts of each season and episode of a series, built once for the summary, the season markers and the episode rows. */
export interface SeriesAcquisition {
  seasons: ReadonlyMap<number, AcquisitionFacts>;
  episodes: ReadonlyMap<number, AcquisitionFacts>;
  /** Every season, then the episodes without a file: what the hero summary reads. */
  summary: readonly AcquisitionFacts[];
}

export interface SeriesViewer {
  canRequest: boolean;
  watching: boolean;
  pendingSeasons: readonly number[];
}

export function seriesAcquisition(m: Media, viewer: SeriesViewer): SeriesAcquisition {
  const seasons = new Map<number, AcquisitionFacts>();
  const episodes = new Map<number, AcquisitionFacts>();
  const summary: AcquisitionFacts[] = [];
  const missing: AcquisitionFacts[] = [];
  for (const s of m.seasons ?? []) {
    const request = viewer.pendingSeasons.includes(s.seasonNumber) ? { at: null } : null;
    const common = { mediaId: m.id, mediaType: m.type, groupId: s.id, seasonNumber: s.seasonNumber, request, canRequest: viewer.canRequest, watching: viewer.watching, profiled: videoProfiled(m) };
    const season: AcquisitionFacts = {
      ...common,
      scope: 'season',
      seasonEpisodeCount: s.episodes.length,
      unit: s.acquisition,
      monitored: s.monitored,
      hasFile: s.episodes.length > 0 && s.episodes.every((e) => e.hasFile),
      incomplete: s.episodes.some((e) => !e.hasFile && e.monitored && !!e.airDate && Date.parse(e.airDate) <= Date.now()),
    };
    seasons.set(s.id, season);
    summary.push(season);
    for (const e of s.episodes) {
      const episode: AcquisitionFacts = {
        ...common,
        scope: 'episode',
        itemId: e.id,
        episodeNumber: e.episodeNumber,
        seasonEpisodeCount: s.episodes.length,
        unit: e.acquisition,
        parent: s.acquisition,
        airDate: e.airDate,
        hasFile: e.hasFile,
        monitored: e.monitored && s.monitored,
      };
      episodes.set(e.id, episode);
      if (!e.hasFile) missing.push(episode);
    }
  }
  return { seasons, episodes, summary: [...summary, ...missing] };
}
