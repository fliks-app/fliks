import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import type { FliksRequestRow } from '../../../core/services/api/requests.service';
import { RequestVolumesComponent } from './request-volumes';

const row = (extra: Partial<FliksRequestRow>) =>
  ({ id: 1, progress: { total: 2, available: 1, processing: 0, declined: 1 }, ...extra }) as FliksRequestRow;

function render(r: FliksRequestRow, folded = true) {
  TestBed.configureTestingModule({
    imports: [RequestVolumesComponent],
    providers: [
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({ errors: { volume_import_failed: 'Could not add' } }) } },
      }),
    ],
  });
  const f = TestBed.createComponent(RequestVolumesComponent);
  f.componentRef.setInput('request', r);
  f.componentRef.setInput('folded', folded);
  f.detectChanges();
  return f.nativeElement as HTMLElement;
}

describe('RequestVolumesComponent', () => {
  it('shows the progress line from `progress`', () => {
    expect(render(row({})).querySelector('[data-testid="request-progress"]')).not.toBeNull();
  });

  it('folds the volume list under the progress, with the translated decline reason', () => {
    const el = render(
      row({ volumes: [{ requestId: 2, externalId: 'w1', title: 'V1', status: 'declined', mediaId: null, declinedReason: 'errors.volume_import_failed' }] }),
    );
    expect(el.querySelector('[data-testid="request-volumes"]')?.textContent).toContain('Could not add');
  });

  it('leaves the list out when not folded', () => {
    const el = render(row({ volumes: [{ requestId: 2, externalId: 'w1', title: 'V1', status: 'available', mediaId: 3, declinedReason: null }] }), false);
    expect(el.querySelector('[data-testid="request-volumes"]')).toBeNull();
  });

  it('shows the follow line, inactive or not', () => {
    expect(render(row({ follow: { inactive: true } })).querySelector('[data-testid="request-follow"]')).not.toBeNull();
  });
});
