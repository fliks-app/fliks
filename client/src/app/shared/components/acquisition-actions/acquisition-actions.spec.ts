import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
import { AcquisitionActionsService } from '../../../core/acquisition/acquisition-actions.service';
import { TvService } from '../../../core/services/tv.service';
import type { AcquisitionAction, AcquisitionActionId } from '../../utils/acquisition-status';
import { AcquisitionActionsComponent } from './acquisition-actions';

const action = (id: AcquisitionActionId): AcquisitionAction => ({ id, lead: false, icon: 'Info', labelKey: id });

describe('AcquisitionActionsComponent', () => {
  function split(ids: AcquisitionActionId[], quiet = false) {
    TestBed.configureTestingModule({
      providers: [
        provideTranslateService(),
        { provide: AcquisitionActionsService, useValue: {} },
        { provide: TvService, useValue: { isTv: signal(false) } },
      ],
    });
    const c = TestBed.createComponent(AcquisitionActionsComponent);
    c.componentRef.setInput('actions', ids.map(action));
    c.componentRef.setInput('target', { mediaId: 1 });
    c.componentRef.setInput('quiet', quiet);
    return [c.componentInstance['shown'](), c.componentInstance['menu']()].map((l) => l.map((a) => a.id));
  }

  it('shows the first button and keeps the others in a menu', () => {
    expect(split(['details', 'search', 'cancel'])).toEqual([['details'], ['search', 'cancel']]);
  });

  it('keeps only the menu when nothing waits on the viewer', () => {
    expect(split(['details', 'cancel'], true)).toEqual([[], ['details', 'cancel']]);
  });

  it('makes no menu for a single action', () => {
    expect(split(['details'], true)).toEqual([['details'], []]);
  });
});
