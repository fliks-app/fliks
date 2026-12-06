import { TestBed } from '@angular/core/testing';
import { TranslateModule } from '@ngx-translate/core';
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
      imports: [TranslateModule.forRoot()],
      providers: [
        { provide: AcquisitionViewService, useValue: { describe: (f: AcquisitionFacts) => views.get(f)! } },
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
    expect(rows.map((r) => r.key)).toEqual(['7:found_none']);
    expect(rows[0].target).toBe(season);
  });

  it('leaves out the episodes its season pack row already stands for', () => {
    const [e1, e2] = [episode(1), episode(2)];
    const rows = rowsFor(new Map([[season, view('downloading', false)], [e1, view('downloading', true)], [e2, view('downloading', true)]]));
    expect(rows.map((r) => r.key)).toEqual(['7:']);
  });
});
