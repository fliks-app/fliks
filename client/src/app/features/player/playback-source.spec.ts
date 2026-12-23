import { describe, expect, it } from 'vitest';
import { copyCovers, copyReach, localSource, copyRanOut } from './playback-source';

describe('localSource', () => {
  it('gives the downloaded crop, markers and tracks in playback-info shape', async () => {
    const crop = { x: 0, y: 140, width: 1920, height: 800, sourceWidth: 1920, sourceHeight: 1080 };
    const markers = { intro: { startSeconds: 1, endSeconds: 2 } };
    const source = localSource(
      { url: 'file' },
      { offlineCrop: crop, offlineMarkers: markers, audioStreams: [{ language: 'fr' }], media: { type: 'series' } } as never,
      async () => [{ url: 'a.vtt', language: 'fr', label: 'FR' } as never],
    );
    expect(source.served).toBe(false);
    expect(source.mediaType).toBe('series');
    expect(source.info()).toMatchObject({ videoCopyStream: true, markers, source: { width: 1920, height: 1080, crop } });
    expect(source.audioStreams()).toEqual([{ language: 'fr' }]);
    expect(await source.sidecars()).toEqual([{ url: 'a.vtt', language: 'fr', label: 'FR', forced: false }]);
  });

  it('knows nothing of a copy that has no task', () => {
    const source = localSource({ url: 'file' }, undefined, async () => []);
    expect(source.info()?.source).toBeUndefined();
    expect(source.audioStreams()).toEqual([]);
  });

  it('gives an unfinished copy its end, its chapters and its previews', async () => {
    const chapters = [{ startSeconds: 0, endSeconds: 5 }];
    const source = localSource(
      { url: 'file', playableUntilS: 90 },
      { chapters, spriteKey: 'sheet' } as never,
      async () => [],
      async (key) => `page://${key}`,
    );
    expect(source.playableUntilS).toBe(90);
    expect(source.info()?.chapters).toEqual(chapters);
    expect(await source.previews()).toEqual({ sheet: 'page://sheet', metadata: 'page://sheet-meta' });
    expect([copyCovers(source, 86), copyCovers(source, 87), copyCovers({}, 1e6)]).toEqual([true, false, true]);
  });

  it('reads how far a download reaches from its task', () => {
    const task = (status: string, playableUntilS?: number) => ({ status, playableUntilS, durationS: 600 }) as never;
    expect([
      copyReach(undefined),
      copyReach(task('ready')),
      copyReach(task('downloading')),
      copyReach(task('downloading', 90)),
      copyReach(task('downloading', 598)),
    ]).toEqual([undefined, Infinity, 0, 90, Infinity]);
  });

  it('follows the download where the player reads what lands after the load', () => {
    let live = 90;
    const source = (grows?: boolean) =>
      localSource({ url: 'file', playableUntilS: 90, grows }, undefined, async () => [], undefined, () => live);
    const [growing, frozen] = [source(true), source()];
    live = 300;
    expect([growing.playableUntilS, frozen.playableUntilS, growing.loadedUntilS]).toEqual([300, 90, 90]);
    live = Infinity;
    expect(growing.playableUntilS).toBeUndefined();
  });
});

describe('copyRanOut', () => {
  const part = (playableUntilS?: number) =>
    localSource({ url: 'file', playableUntilS }, { durationS: 600 } as never, async () => []);

  it("holds past the loaded part, never at the media's own end", () => {
    expect([40, 89, 592, 599].map((at) => copyRanOut(part(90), at))).toEqual([false, true, true, false]);
    expect(copyRanOut(part(), 599)).toBe(false);
  });
});
