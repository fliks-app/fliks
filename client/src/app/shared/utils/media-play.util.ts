import type { PlaylistItem } from '../../core/services/api/playlists-api.service';
import type { Media } from '../../core/services/api/media.service';
import type { PlaybackMedia } from '../../core/services/playback/playback-access';
import type { NextUp } from '../../core/services/api/streaming-api.service';
import { QueueItem } from '../../core/services/playback-queue.service';
import { kindOf } from '../../core/media-kinds';

/** One entry of {@link Media.files}. */
export type MediaFile = NonNullable<Media['files']>[number];

/** Resolve the playable file: the episode's when `episodeId` is given, otherwise the movie's own; null when none matches. */
export function resolvePlayableFile<F extends { episodeId?: number | null }>(
  m: { files?: F[] },
  episodeId?: number,
): F | null {
  const files = m.files ?? [];
  if (!files.length) return null;
  if (episodeId != null) {
    return files.find((f) => f.episodeId === episodeId) ?? null;
  }
  return files.find((f) => f.episodeId == null) ?? files[0] ?? null;
}

/** `S1:E2 - title`, the episode line of the player header and the queue. */
export function seriesEpisodeLabel(season: number | null, episode: number, title?: string | null, end?: number | null): string {
  const code = `${season == null ? '' : `S${season}:`}E${episode}${end && end !== episode ? `-${end}` : ''}`;
  return `${code}${title ? ` - ${title}` : ''}`;
}

/** The episode line of a playlist entry; undefined for anything else. */
export function playlistEpisodeLabel({ episode: ep }: PlaylistItem): string | undefined {
  return ep ? seriesEpisodeLabel(ep.season?.seasonNumber ?? null, ep.episodeNumber, ep.title, ep.endEpisodeNumber) : undefined;
}

export function playlistQueueItem(it: PlaylistItem): QueueItem {
  return {
    mediaId: it.media.id,
    episodeId: it.episode?.id,
    title: it.media.title,
    episodeTitle: playlistEpisodeLabel(it),
    fanartUrl: it.media.fanartUrl,
    stillUrl: it.episode?.stillUrl,
  };
}

interface SeriesEpisode {
  season: number | null;
  episode: number | null;
  episodeId: number;
  mediaFileId: number;
  title?: string | null;
  stillUrl?: string | null;
}

/** Playable episodes as queue items in S/E order, without specials or episodes whose season is unknown. */
export function toSeriesQueue(media: Pick<QueueItem, 'mediaId' | 'title' | 'fanartUrl'>, episodes: SeriesEpisode[]): QueueItem[] {
  return episodes
    .filter((e): e is SeriesEpisode & { season: number } => (e.season ?? 0) > 0)
    .sort((a, b) => a.season - b.season || (a.episode ?? 0) - (b.episode ?? 0))
    .map((e) => ({
      ...media,
      episodeId: e.episodeId,
      mediaFileId: e.mediaFileId,
      episodeTitle: seriesEpisodeLabel(e.season, e.episode ?? 0, e.title),
      stillUrl: e.stillUrl ?? null,
    }));
}

/** The series' episodes that have a file, as queue items; empty for non-series. */
export function buildSeriesQueueItems(m: PlaybackMedia): QueueItem[] {
  if (!kindOf(m.type).hasSeasons || !m.seasons?.length) return [];
  const episodes: SeriesEpisode[] = [];
  for (const s of m.seasons) {
    for (const ep of s.episodes ?? []) {
      const file = (m.files ?? []).find((f) => f.episodeId === ep.id);
      if (!file) continue;
      episodes.push({
        season: s.seasonNumber,
        episode: ep.episodeNumber ?? 0,
        episodeId: ep.id,
        mediaFileId: file.id,
        title: ep.title,
        stillUrl: ep.stillUrl,
      });
    }
  }
  return toSeriesQueue({ mediaId: m.id, title: m.title, fanartUrl: m.fanartUrl }, episodes);
}

/** The episode's header label, "S1:E2 - title", or null when the media has no such episode. */
export function episodeLabel(m: Pick<PlaybackMedia, 'seasons'>, episodeId: number): string | null {
  for (const season of m.seasons ?? []) {
    const ep = season.episodes?.find((e) => e.id === episodeId);
    if (ep) return seriesEpisodeLabel(season.seasonNumber, ep.episodeNumber, ep.title);
  }
  return null;
}

/** Files explicitly linked to this episode (episodeId). */
export function filesForEpisode(files: Media['files'], episodeId: number): MediaFile[] {
  return (files ?? []).filter((f) => f.episodeId != null && Number(f.episodeId) === episodeId);
}

/** "S02E07", the compact code of an episode. */
export function episodeCode(n: Pick<NextUp, 'seasonNumber' | 'episodeNumber'>): string {
  return `S${String(n.seasonNumber).padStart(2, '0')}E${String(n.episodeNumber).padStart(2, '0')}`;
}
