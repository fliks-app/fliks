import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { vi } from 'vitest';
import { AcquisitionFormatService } from './acquisition-format';
import { aimedWants, acquirable, acquisitionWhen, targetFor } from './acquisition';
import { acquisitionLeaves, type AcquisitionFacts } from './acquisition-view';
import type { DownloadLeaf, MediaDownloadProgress } from '../services/download-progress.service';
import type { Want } from '../services/api/wants-api.service';
import type { WantAcquisition } from '../services/api/acquisition.model';
import { unitWant } from '../../shared/utils/acquisition-status';

const want = (o: Partial<Want>): Want =>
  ({ id: 1, family: 'text', language: null, qualityProfileId: 1, folderId: null, satisfied: false, ...o }) as Want;

describe('acquisition context', () => {
  it('is acquirable when at least one want carries a quality profile, whatever the kind', () => {
    expect(acquirable([])).toBe(false);
    expect(acquirable([want({ qualityProfileId: null })])).toBe(false);
    expect(acquirable([want({ qualityProfileId: null }), want({ family: 'audio' })])).toBe(true);
  });

  it('aims a work at its unsatisfied profiled wants, else at every profiled one', () => {
    const text = want({ id: 1, satisfied: true });
    const audio = want({ id: 2, family: 'audio' });
    const bare = want({ id: 3, family: 'audio', language: 'fr', qualityProfileId: null });
    expect(aimedWants({ level: 'work', wants: [text, audio, bare] })).toEqual([audio]);
    expect(aimedWants({ level: 'work', wants: [text, bare] })).toEqual([text]);
  });

  it('aims a replace at its transfer\'s own want only', () => {
    const text = want({ id: 1 });
    const audio = want({ id: 2, family: 'audio' });
    const audioFr = want({ id: 3, family: 'audio', language: 'fr' });
    expect(aimedWants({ level: 'work', wants: [text, audio, audioFr] }, { family: 'audio', language: null })).toEqual([audio]);
    expect(aimedWants({ level: 'work', wants: [text, audio, audioFr] }, { family: 'audio', language: 'fr' })).toEqual([audioFr]);
    expect(aimedWants({ level: 'work', wants: [text, want({ id: 2, family: 'audio', satisfied: true })] }, { family: 'audio', language: null })).toEqual([
      want({ id: 2, family: 'audio', satisfied: true }),
    ]);
  });

  it('gives an episode the downloads of its own season, the specials (season 0) included', () => {
    const leaf: DownloadLeaf = { ref: 'a', percent: 46, state: 'active', episodeNumber: 1 };
    const progress = { seasons: new Map([[1, { leaves: new Map([['ref:a', leaf]]) }]]) } as unknown as MediaDownloadProgress;
    const leaves = (facts: Partial<AcquisitionFacts>) => acquisitionLeaves(progress, facts as AcquisitionFacts);
    expect(leaves({ scope: 'episode', seasonNumber: 1, episodeNumber: 1 })).toEqual([leaf]);
    expect(leaves({ scope: 'episode', seasonNumber: 0, episodeNumber: 1 })).toEqual([]);
    expect(leaves({ scope: 'title' })).toEqual([leaf]);
  });

  it('names the book want a unit stands for, none for any other unit', () => {
    const unit = { lastSearch: null, transfer: null };
    expect(unitWant({ ...unit, family: 'audio', language: 'fr', hasFile: false } as WantAcquisition)).toEqual({ family: 'audio', language: 'fr' });
    expect(unitWant(unit)).toBeNull();
  });

  it('never filters a group or an item on its work satisfaction', () => {
    const done = want({ satisfied: true });
    expect(aimedWants({ level: 'group', wants: [done] })).toEqual([done]);
    expect(aimedWants({ level: 'item', wants: [done] })).toEqual([done]);
  });

  it('feeds the when vocabulary: level, acquirable, and isEpisode only for a series item', () => {
    const base = { wants: [want({})], hasFiles: false, identified: true };
    expect(acquisitionWhen({ ...base, level: 'item' }, 'series')).toMatchObject({ level: 'item', hasQualityProfile: true, isEpisode: true });
    expect(acquisitionWhen({ ...base, level: 'item' }, 'comic').isEpisode).toBe(false);
    expect(acquisitionWhen({ ...base, level: 'work' }, 'series').isEpisode).toBe(false);
  });

  it('aims a base at one want by its family and language', () => {
    const base = { mediaId: 4, kind: 'book' as const, level: 'work' as const };
    expect(targetFor(base, want({ family: 'audio', language: 'fr' }))).toEqual({ ...base, family: 'audio', language: 'fr' });
  });
});

describe('AcquisitionFormatService', () => {
  it('writes a duration where Intl has no unit style (Chromium 76)', () => {
    TestBed.configureTestingModule({
      providers: [{ provide: TranslateService, useValue: { currentLang: () => 'en', instant: (k: string, p: object) => `${k} ${JSON.stringify(p)}` } }],
    });
    vi.spyOn(Intl, 'NumberFormat').mockImplementation(function () {
      throw new RangeError();
    } as never);
    expect(TestBed.inject(AcquisitionFormatService).format.duration(120)).toBe('acquisition.duration_minute {"n":2}');
    vi.restoreAllMocks();
  });
});
