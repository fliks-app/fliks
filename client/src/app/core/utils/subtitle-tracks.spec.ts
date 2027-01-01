import { describe, expect, it } from 'vitest';
import { buildSubtitleTracks, burnsInTrack, embeddedSubtitleTitle, subtitleManifestRank, subtitleTrackKey } from './subtitle-tracks';

describe('subtitle track identity', () => {
  it('keys a sidecar by its DB id and an in-container track by its stream index', () => {
    expect(subtitleTrackKey({ id: 12, external: true, streamIndex: null })?.key).toBe('ext-12');
    expect(subtitleTrackKey({ id: 12, external: false, streamIndex: 3 })?.key).toBe('emb-3');
    expect(subtitleTrackKey({ id: 12, external: false })).toBeNull();
  });

  it('ranks embedded tracks by stream index, ahead of sidecars by DB id', () => {
    const keys = ['ext-9', 'emb-4', 'ext-2', 'emb-1'];
    expect([...keys].sort((a, b) => subtitleManifestRank(a) - subtitleManifestRank(b))).toEqual([
      'emb-1', 'emb-4', 'ext-2', 'ext-9',
    ]);
  });
});

describe('embedded subtitle titles', () => {
  const streams = [{ streamIndex: 10, title: 'Latin American' }, { streamIndex: 11 }];
  const row = (id: number, streamIndex: number | null, relativePath: string | null = null) =>
    ({ id, mediaFileId: 1, language: 'spa', streamIndex, relativePath, external: !!relativePath });

  it('reads the title from the stream with the same index', () => {
    expect(embeddedSubtitleTitle(row(1, 10), streams)).toBe('Latin American');
    expect(embeddedSubtitleTitle(row(2, 11), streams)).toBeNull();
    expect(embeddedSubtitleTitle(row(3, 10), undefined)).toBeNull();
  });

  it('leaves a sidecar file untitled', () => {
    expect(embeddedSubtitleTitle(row(4, 10, 'a.srt'), streams)).toBeNull();
  });

  it('carries the title onto the built tracks', () => {
    const tracks = buildSubtitleTracks([row(1, 10), row(2, 11)], 1, streams);
    expect(tracks.map((t) => [t.key, t.title])).toEqual([['emb-10', 'Latin American'], ['emb-11', null]]);
  });
});

describe('burn-in by track type', () => {
  const row = (id: number, codec: string, burnIn: boolean) =>
    ({ id, mediaFileId: 1, language: 'en', streamIndex: id, codec, burnIn, external: false });

  it('marks a track styled when the server burns it in and it is not a bitmap', () => {
    const tracks = buildSubtitleTracks([row(1, 'ass', true), row(2, 'ass', false), row(3, 'hdmv_pgs_subtitle', true)], 1);
    expect(tracks.map((t) => [t.isImage, t.styled])).toEqual([[false, true], [false, false], [true, false]]);
  });

  it('burns a bitmap in unless drawn, and styled text unless drawn', () => {
    const none = { image: false, styled: false };
    expect([burnsInTrack({ isImage: true }, none), burnsInTrack({ styled: true }, none), burnsInTrack({}, none)]).toEqual([true, true, false]);
    expect([burnsInTrack({ isImage: true }, { image: true, styled: false }), burnsInTrack({ styled: true }, { image: false, styled: true })]).toEqual([false, false]);
  });
});
