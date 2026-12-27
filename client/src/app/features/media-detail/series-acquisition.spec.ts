import { describe, expect, it } from 'vitest';
import type { Media } from '../../core/services/api/media.service';
import { seriesAcquisition } from './series-acquisition';

const media = {
  id: 7,
  type: 'series',
  seasons: [
    {
      id: 11,
      seasonNumber: 1,
      monitored: true,
      acquisition: { lastSearch: null, transfer: null },
      episodes: [
        { id: 101, episodeNumber: 1, monitored: true, hasFile: true, airDate: '2020-01-01' },
        { id: 102, episodeNumber: 2, monitored: true, hasFile: false, airDate: '2020-01-08' },
      ],
    },
    { id: 12, seasonNumber: 2, monitored: false, episodes: [{ id: 201, episodeNumber: 1, monitored: true, hasFile: false, airDate: null }] },
  ],
} as unknown as Media;

const viewer = { canRequest: true, watching: false, pendingSeasons: [2] };

describe('seriesAcquisition', () => {
  const acq = seriesAcquisition(media, viewer);

  it('builds a season fact with its pack scope and count', () => {
    expect(acq.seasons.get(11)).toMatchObject({ scope: 'season', groupId: 11, seasonNumber: 1, seasonEpisodeCount: 2, hasFile: false, incomplete: true, monitored: true });
    expect(acq.seasons.get(12)?.incomplete).toBe(false);
  });

  it('builds an episode fact that reads its season and inherits its monitoring', () => {
    expect(acq.episodes.get(102)).toMatchObject({ scope: 'episode', groupId: 11, itemId: 102, episodeNumber: 2, hasFile: false, monitored: true });
    expect(acq.episodes.get(201)?.monitored).toBe(false);
  });

  it('marks the seasons the viewer requested', () => {
    expect(acq.seasons.get(11)?.request).toBeNull();
    expect(acq.episodes.get(201)?.request).toEqual({ at: null });
  });

  it('lists every season, then the episodes without a file', () => {
    expect(acq.summary.map((f) => `${f.scope}:${f.itemId ?? f.groupId}`)).toEqual(['season:11', 'season:12', 'episode:102', 'episode:201']);
  });
});
