import { pickNextEpisodes } from './auto-download-series';
import type { Media } from './api/media.service';

const ep = (id: number, episodeNumber: number) => ({ id, episodeNumber, title: null });
const file = (episodeId: number) => ({ id: episodeId + 900, episodeId });
const media = {
  id: 5,
  title: 'Show',
  type: 'series',
  posterUrl: null,
  seasons: [
    { seasonNumber: 2, episodes: [ep(21, 2), ep(20, 1)] },
    { seasonNumber: 0, episodes: [ep(1, 1)] },
    { seasonNumber: 1, episodes: [ep(12, 2), ep(11, 1), ep(13, 3)] },
  ],
  // Episode 13 has no file.
  files: [1, 11, 12, 20, 21].map(file),
} as unknown as Media;

const ids = (watched: number[], keep = 10) => pickNextEpisodes(media, new Set(watched), keep).map((t) => t.episodeId);

describe('pickNextEpisodes', () => {
  it('orders by season then episode, skips specials and file-less episodes', () => {
    expect(ids([])).toEqual([11, 12, 20, 21]);
  });
  it('takes the first N after the watched ones', () => {
    expect(ids([11], 2)).toEqual([12, 20]);
  });
  it('starts after the last watched episode, not at an earlier gap', () => {
    expect(ids([12])).toEqual([20, 21]);
  });
  it('carries what a download needs', () => {
    expect(pickNextEpisodes(media, new Set(), 1)[0]).toMatchObject({ mediaId: 5, mediaFileId: 911, episodeLabel: 'S01E01', title: 'Show' });
  });
});
