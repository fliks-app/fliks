import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
import { AcquisitionActionsService } from '../../../core/acquisition/acquisition-actions.service';
import type { AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { TvService } from '../../../core/services/tv.service';
import { HIDDEN_ACQUISITION_VIEW, type AcquisitionView } from '../../utils/acquisition-status';
import { AcquisitionRowComponent, stateRow, unitRow } from './acquisition-row';

const facts = { mediaId: 1, mediaType: 'movie', scope: 'title' } as AcquisitionFacts;
const view = (o: Partial<AcquisitionView>): AcquisitionView => ({ ...HIDDEN_ACQUISITION_VIEW, tone: 'info', ...o });

describe('AcquisitionRowComponent', () => {
  function render() {
    TestBed.configureTestingModule({
      providers: [
        provideTranslateService(),
        { provide: AcquisitionActionsService, useValue: {} },
        { provide: TvService, useValue: { isTv: signal(false) } },
      ],
    });
    const f = TestBed.createComponent(AcquisitionRowComponent);
    return (v: AcquisitionView, text: string) => {
      f.componentRef.setInput('row', unitRow('unit', 'Film', text, v, facts));
      f.detectChanges();
      const el = f.nativeElement as HTMLElement;
      return { bar: el.querySelector('progress'), state: el.querySelector('span.acquisition-state'), text: el.textContent };
    };
  }

  it('changes state in place: the bar stays, moving then filling, and only a new state fades in', () => {
    const show = render();
    const searching = show(view({ state: 'searching', bar: 'busy' }), 'Recherche');
    expect(searching.bar?.hasAttribute('value')).toBe(false);
    const started = show(view({ state: 'downloading', bar: 10 }), '10 %');
    expect(started.bar).toBe(searching.bar);
    expect(started.bar?.getAttribute('value')).toBe('10');
    expect(started.state).not.toBe(searching.state);
    const later = show(view({ state: 'downloading', bar: 20 }), '20 %');
    expect(later.state).toBe(started.state);
    expect(later.text).toContain('20 %');
    expect(show(view({ state: 'found_none', bar: null }), '').bar).toBeNull();
  });

  it('leads with the state on the page of the unit itself, the details after it', () => {
    const v = view({ state: 'downloading', bar: 45 });
    expect(stateRow('unit', 'Download · 45% · 6 min left', v, facts)).toMatchObject({ label: 'Download', text: '45% · 6 min left', own: true });
    expect(stateRow('unit', 'Not monitored', v, facts)).toMatchObject({ label: 'Not monitored', text: '' });
  });
});
