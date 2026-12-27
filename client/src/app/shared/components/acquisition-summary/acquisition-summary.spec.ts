import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
import { AcquisitionFormatService } from '../../../core/acquisition/acquisition-format';
import { AcquisitionViewService, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { HIDDEN_ACQUISITION_VIEW, type AcquisitionState, type AcquisitionView } from '../../utils/acquisition-status';
import { AcquisitionSummaryComponent, episodeRanges } from './acquisition-summary';

describe('episodeRanges', () => {
  it('joins runs of consecutive episodes', () => {
    expect(episodeRanges([10, 5, 6, 7, 12, 13])).toBe('5–7, 10, 12–13');
    expect(episodeRanges([4])).toBe('4');
  });
});

describe('AcquisitionSummaryComponent', () => {
  const view = (state: AcquisitionState, viaPack: boolean): AcquisitionView => ({ ...HIDDEN_ACQUISITION_VIEW, state, viaPack });
  const season = { mediaId: 1, mediaType: 'series', scope: 'season', groupId: 7, seasonNumber: 3, seasonEpisodeCount: 2 } as AcquisitionFacts;
  const episode = (n: number): AcquisitionFacts => ({ ...season, scope: 'episode', itemId: 70 + n, episodeNumber: n });

  function rowsFor(views: Map<AcquisitionFacts, AcquisitionView>) {
    TestBed.configureTestingModule({
      providers: [
        provideTranslateService(),
        { provide: AcquisitionViewService, useValue: { describe: (f: AcquisitionFacts) => views.get(f) ?? view('unprofiled', false) } },
        { provide: AcquisitionFormatService, useValue: { format: { percent: (n: number) => `${n}%` } } },
      ],
    });
    const fixture = TestBed.createComponent(AcquisitionSummaryComponent);
    fixture.componentRef.setInput('facts', [...views.keys()]);
    return fixture.componentInstance['rows']();
  }

  it('keeps the episodes of a season search that has no pack row', () => {
    const [e1, e2] = [episode(1), episode(2)];
    const rows = rowsFor(new Map([[season, view('found_none', false)], [e1, view('found_none', true)], [e2, view('found_none', true)]]));
    expect(rows.map((r) => r.key)).toEqual(['7:episodes']);
    expect(rows[0].target).toBe(season);
  });

  it('leaves out the episodes its season pack row already stands for', () => {
    const [e1, e2] = [episode(1), episode(2)];
    const rows = rowsFor(new Map([[season, view('downloading', false)], [e1, view('downloading', true)], [e2, view('downloading', true)]]));
    expect(rows.map((r) => r.key)).toEqual(['7:']);
    expect(rows[0].label).toBe('acquisition.summary.season_pack');
  });

  it('stands for every season held back by a missing profile with one title row', () => {
    const other = { ...season, groupId: 8, seasonNumber: 4 };
    const e2 = { ...other, scope: 'episode', itemId: 80, episodeNumber: 1 } as AcquisitionFacts;
    const rows = rowsFor(new Map([[season, view('never', false)], [episode(1), view('unprofiled', false)], [other, view('never', false)], [e2, view('unprofiled', false)]]));
    expect(rows.map((r) => r.key)).toEqual(['title']);
    expect(rows[0].target.scope).toBe('title');
  });

  it('gives a unit one key from its search to its import, and a season search one row', () => {
    const e1 = episode(1);
    const states: AcquisitionState[] = ['searching', 'queued', 'downloading', 'paused', 'importing', 'found_none'];
    const keys = states.map((state) => {
      TestBed.resetTestingModule();
      return rowsFor(new Map([[season, view('never', false)], [e1, view(state, false)]])).map((r) => r.key);
    });
    expect(keys).toEqual(states.map(() => ['7:71']));
    TestBed.resetTestingModule();
    const [a, b] = [episode(1), episode(2)];
    const rows = rowsFor(new Map([[season, view('searching', false)], [a, view('searching', true)], [b, view('searching', true)]]));
    expect(rows.map((r) => r.key)).toEqual(['7:episodes']);
  });
});
