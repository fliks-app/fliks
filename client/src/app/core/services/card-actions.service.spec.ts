import { TestBed } from '@angular/core/testing';
import { describe, expect, it } from 'vitest';
import { CardActionsService } from './card-actions.service';
import { TvService } from './tv.service';

describe('CardActionsService', () => {
  it('reads the actions again as the panel opens', () => {
    TestBed.configureTestingModule({ providers: [{ provide: TvService, useValue: { isTv: () => false } }] });
    const service = TestBed.inject(CardActionsService);
    let label = 'record';
    const read = () => [{ labelKey: label, run: () => {} }];
    service.register({ actions: read(), refresh: read, anchor: document.createElement('div') });
    label = 'cancel';
    service.show();
    expect(service.actions()?.[0].labelKey).toBe('cancel');
  });
});
