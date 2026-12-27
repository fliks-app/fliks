import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AcquisitionActionsService } from '../../../core/acquisition/acquisition-actions.service';
import { TvService } from '../../../core/services/tv.service';
import type { AcquisitionAction, AcquisitionActionId } from '../../utils/acquisition-status';
import { AcquisitionActionsComponent } from './acquisition-actions';

const action = (id: AcquisitionActionId): AcquisitionAction => ({ id, lead: false, icon: 'Info', labelKey: id });

describe('AcquisitionActionsComponent', () => {
  afterEach(() => vi.unstubAllGlobals());

  function split(wide: boolean, ids: AcquisitionActionId[], quiet = false) {
    vi.stubGlobal('matchMedia', () => ({ matches: wide, addEventListener: vi.fn(), removeEventListener: vi.fn() }));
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

  it('shows every button on a large screen', () => {
    expect(split(true, ['details', 'search', 'cancel'], true)).toEqual([['details', 'search', 'cancel'], []]);
  });

  it('keeps the first button and a menu on a small screen', () => {
    expect(split(false, ['details', 'search', 'cancel'])).toEqual([['details'], ['search', 'cancel']]);
  });

  it('keeps only the menu when nothing waits on the viewer', () => {
    expect(split(false, ['details', 'cancel'], true)).toEqual([[], ['details', 'cancel']]);
  });

  it('makes no menu for a single action', () => {
    expect(split(false, ['details'], true)).toEqual([['details'], []]);
  });
});
