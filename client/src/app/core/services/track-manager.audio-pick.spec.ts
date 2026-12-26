import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TrackManagerService, streamIndexForTrack, trackForStreamIndex } from './track-manager.service';
import { PlayerSettingsService } from './player-settings.service';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { AppSettingsService } from './app-settings.service';
import { TranslateService } from '@ngx-translate/core';

/** `streamInfo.audio` order (the backend's list) — always aligned by position
 *  with the engine when it doesn't fold. */
const streams = [
  { language: 'eng', channels: 2 },
  { language: 'fra', channels: 6 },
  { language: 'fra', channels: 2 },
];

/** webOS-shaped engine tracks: one entry per LANGUAGE, folding the two
 *  French streams above into a single track — shorter than `streams`. */
const foldedTracks = [
  { id: 'audio-0', language: 'eng' },
  { id: 'audio-1', language: 'fra' },
];

function setup() {
  TestBed.resetTestingModule();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      PlayerSettingsService,
      { provide: SubtitlesApiService, useValue: {} },
      { provide: AppSettingsService, useValue: {} },
      { provide: TranslateService, useValue: { instant: (k: string) => k } },
    ],
  });
  return TestBed.inject(TrackManagerService);
}

describe('TrackManagerService audio track mapping — engine folds by language', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('saveAudioSelection remembers the picked track by its own language when positions do not align', () => {
    const service = setup();
    vi.spyOn(service['playerSettings'], 'get').mockReturnValue(
      { rememberAudioSelections: true } as any,
    );
    const save = vi.spyOn(service['playerSettings'], 'saveRememberedAudioTrack');
    // Picking audio-1 (folded "fra") must remember the fra:main:6 stream (by
    // language), not streams[1] read positionally — which happens to also be
    // fra:main:6 here, so use a reordered streams list to prove it is not luck.
    const reordered = [streams[1], streams[0], streams[2]]; // fra:6, eng:2, fra:2
    service.saveAudioSelection('audio-1', foldedTracks as any, 1, reordered);
    expect(save).toHaveBeenCalledWith(1, 'fr:main:6');
  });

  it('keeps positional mapping when the lists align (no folding)', () => {
    const service = setup();
    vi.spyOn(service['playerSettings'], 'get').mockReturnValue(
      { rememberAudioSelections: true } as any,
    );
    const save = vi.spyOn(service['playerSettings'], 'saveRememberedAudioTrack');
    const alignedTracks = [
      { id: 'audio-0', language: 'eng' },
      { id: 'audio-1', language: 'fra' },
      { id: 'audio-2', language: 'fra' },
    ];
    service.saveAudioSelection('audio-2', alignedTracks as any, 1, streams);
    expect(save).toHaveBeenCalledWith(1, 'fr:main:2');
  });
});

describe('audio track <-> stream index mapping', () => {
  it('maps by position when the lists align, both ways', () => {
    const tracks = [{ id: 'avplay-audio-1', language: 'eng' }, { id: 'avplay-audio-2', language: 'fra' }];
    expect(trackForStreamIndex(1, streams.slice(0, 2), tracks)?.id).toBe('avplay-audio-2');
    expect(streamIndexForTrack('avplay-audio-2', tracks, streams.slice(0, 2))).toBe(1);
  });

  it('maps a folded track to a stream of its language, keeping the stream already targeted', () => {
    expect(streamIndexForTrack('audio-1', foldedTracks, streams)).toBe(1);
    expect(streamIndexForTrack('audio-1', foldedTracks, streams, 2)).toBe(2);
    // A hint from another language never wins.
    expect(streamIndexForTrack('audio-1', foldedTracks, streams, 0)).toBe(1);
  });

  it('maps by language when the engine reorders tracks of distinct languages', () => {
    // webOS lists the DEFAULT rendition first: here the second stream.
    const reordered = [{ id: 'audio-0', language: 'eng' }, { id: 'audio-1', language: 'ita' }];
    const file = [{ language: 'ita', channels: 2 }, { language: 'eng', channels: 2 }];
    expect(trackForStreamIndex(1, file, reordered)?.id).toBe('audio-0');
    expect(streamIndexForTrack('audio-0', reordered, file)).toBe(1);
    expect(streamIndexForTrack('audio-1', reordered, file)).toBe(0);
  });

  it('keeps the position for same-language tracks the engine lists one by one', () => {
    const aligned = [{ id: 'a0', language: 'eng' }, { id: 'a1', language: 'fra' }, { id: 'a2', language: 'fra' }];
    expect(trackForStreamIndex(2, streams, aligned)?.id).toBe('a2');
    expect(streamIndexForTrack('a1', aligned, streams)).toBe(1);
  });

  it('knows nothing of an unknown track or a file without streamInfo', () => {
    expect(streamIndexForTrack('nope', foldedTracks, streams)).toBeUndefined();
    expect(streamIndexForTrack('audio-1', foldedTracks, [])).toBeUndefined();
    expect(trackForStreamIndex(0, [], foldedTracks)).toBeUndefined();
  });
});
