import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { LibrariesApiService } from '../../../core/services/api/libraries-api.service';
import { MetadataService } from '../../../core/services/api/metadata.service';
import { ProfilesService } from '../../../core/services/api/profiles.service';
import { RequestsService, type FliksRequestRow } from '../../../core/services/api/requests.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { RequestApproveDialogComponent } from './request-approve-dialog.component';

HTMLDialogElement.prototype.showModal = vi.fn();
HTMLDialogElement.prototype.close = vi.fn();

const series = { id: 7, kind: 'add', mediaType: 'series', provider: 'tmdb', externalId: '1', title: 'Show', seasons: null, monitorNewSeasons: null };

async function open(row: Partial<FliksRequestRow>, stubs: () => Promise<{ seasonNumber: number }[]> = async () => [0, 1, 2].map((n) => ({ seasonNumber: n }))) {
  const getSeasonStubs = vi.fn(stubs);
  const approve = vi.fn(async () => ({}));
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: RequestsService, useValue: { approve } },
      { provide: MetadataService, useValue: { getSeasonStubs } },
      { provide: ProfilesService, useValue: { getQualityProfiles: async () => [], getLanguageProfiles: async () => [] } },
      { provide: LibrariesApiService, useValue: { listMine: async () => [] } },
      { provide: ConfirmationService, useValue: {} },
    ],
  });
  const fixture = TestBed.createComponent(RequestApproveDialogComponent);
  fixture.detectChanges();
  void fixture.componentInstance.approveRow({ ...series, ...row } as FliksRequestRow);
  await new Promise((r) => setTimeout(r));
  await fixture.whenStable();
  const el = fixture.nativeElement as HTMLElement;
  return { el, approve, getSeasonStubs, toggle: el.querySelector<HTMLInputElement>('input.toggle') };
}

describe('RequestApproveDialogComponent, follow new seasons', () => {
  it.each([
    ['the whole title', { seasons: null }, true],
    ['the latest season', { seasons: [2] }, true],
    ['an older season', { seasons: [1] }, false],
    ['a choice of the requester', { seasons: [2], monitorNewSeasons: false }, false],
  ])('shows and sends what applies to %s', async (_, row, follow) => {
    const { el, toggle, approve } = await open(row);
    expect(toggle!.checked).toBe(follow);
    expect(toggle!.indeterminate).toBe(false);
    expect(toggle!.disabled).toBe(false);
    el.querySelector<HTMLButtonElement>('button.btn-primary')!.click();
    expect(approve).toHaveBeenCalledWith(7, { monitorNewSeasons: follow });
  });

  it('starts off, still editable, when the seasons cannot be read', async () => {
    const { toggle } = await open({ seasons: [2] }, () => Promise.reject(new Error('down')));
    expect(toggle!.checked).toBe(false);
    expect(toggle!.disabled).toBe(false);
  });

  it('is not offered for a series that already follows new seasons', async () => {
    const { toggle, getSeasonStubs } = await open({ seasons: [1], followsNewSeasons: true });
    expect(toggle).toBeNull();
    expect(getSeasonStubs).not.toHaveBeenCalled();
  });
});
