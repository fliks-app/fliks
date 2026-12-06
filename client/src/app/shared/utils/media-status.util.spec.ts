import { describe, expect, it } from 'vitest';
import type { Media } from '../../core/services/api/media.service';
import { computeMediaBarStatus } from './media-status.util';

const album = (p: Partial<Media>) => ({ type: 'album', monitored: true, files: [], ...p }) as unknown as Media;

describe('computeMediaBarStatus', () => {
  it('reads an album with owned tracks from its stats, as a series', () => {
    expect(computeMediaBarStatus(album({ episodeStats: { totalEpisodes: 10, downloadedEpisodes: 3 } }))).toBe('downloaded-monitored');
  });

  it('calls an album unreleased until its release date', () => {
    expect(computeMediaBarStatus(album({ releaseDate: '2000-01-01' }))).toBe('missing-monitored');
    expect(computeMediaBarStatus(album({ releaseDate: '2999-01-01' }))).toBe('unreleased');
  });
});
