import { Media } from '../../core/services/api/media.service';
import { BarStatus } from '../components/media-card/media-card';
import { kindOf } from '../../core/media-kinds';

/** Compute the status bar state for a media item. */
export function computeMediaBarStatus(m: Media): BarStatus {
  const stats = m.episodeStats;
  const hasFiles = stats ? stats.downloadedEpisodes > 0 : !kindOf(m.type).hasSeasons && (m.files?.length ?? 0) > 0;
  const isReleased = isMediaReleased(m);

  if (hasFiles && m.monitored) return 'downloaded-monitored';
  if (hasFiles && !m.monitored) return 'downloaded-unmonitored';
  if (!isReleased) return 'unreleased';
  if (m.monitored) return 'missing-monitored';
  return 'missing-unmonitored';
}


function isMediaReleased(m: Media): boolean {
  if (kindOf(m.type).hasSeasons) {
    return m.status === 'continuing' || m.status === 'ended';
  }
  const now = new Date();
  const dates = [m.releaseDate, m.inCinemas, m.digitalRelease, m.physicalRelease].filter(Boolean);
  // Unreleased only with a real future date.
  return !dates.length || dates.some((d) => new Date(d!) <= now);
}
