import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MusicApiService } from '../../../core/services/api/music-api.service';
import { DeviceService } from '../../../core/services/device.service';
import { KaraokeRequestsService } from '../../../core/services/karaoke/karaoke-requests.service';
import { KaraokeSearchComponent } from './karaoke-search';

const native = { showModal: HTMLDialogElement.prototype.showModal, close: HTMLDialogElement.prototype.close };
beforeEach(() => {
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
    this.setAttribute('open', '');
  };
  HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
    this.removeAttribute('open');
    this.dispatchEvent(new Event('close'));
  };
});
afterEach(() => Object.assign(HTMLDialogElement.prototype, native));

const track = { itemId: 4, title: 'Local', artists: [{ name: 'Ana', creditedName: null, joinPhrase: '' }], albumTitle: 'LP', posterUrl: null, hasFile: true, durationSeconds: 100, mediaId: 1, karaoke: { state: 'ready', progress: null } };
const hit = { provider: 'deezer', externalId: 'r1', title: 'Catalog', artists: ['Bo'], durationMs: 1000, album: { provider: 'deezer', externalId: 'a1', title: 'Al' }, release: null, existingMediaId: null, state: null, trackId: null };

function setup() {
  const searchOpen = signal(false);
  const request = vi.fn(async () => ({}));
  const search = vi.fn(async () => ({ library: { albums: [], tracks: [track], artists: [] }, catalog: { albums: [], artists: [], recordings: [hit] }, provider: 'deezer', catalogFailed: false }));
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: KaraokeRequestsService, useValue: { searchOpen, request, activeFor: () => undefined, stateLabel: () => '' } },
      { provide: MusicApiService, useValue: { search } },
      { provide: DeviceService, useValue: { isTouch: () => false } },
    ],
  });
  const f = TestBed.createComponent(KaraokeSearchComponent);
  return { f, el: f.nativeElement as HTMLElement, searchOpen, request, search };
}

describe('KaraokeSearchComponent', () => {
  it('opens with the service flag and searches after a pause', async () => {
    const { f, el, searchOpen, search } = setup();
    await f.whenStable();
    searchOpen.set(true);
    await f.whenStable();
    expect(el.querySelector('dialog')!.open).toBe(true);
    const input = el.querySelector<HTMLInputElement>('[data-testid=karaoke-search-input]')!;
    input.value = 'so';
    input.dispatchEvent(new Event('input'));
    expect(search).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(search).toHaveBeenCalled());
    await f.whenStable();
    expect(search).toHaveBeenCalledWith('so', { limit: 20, catalog: true, kinds: 'tracks' }, expect.anything());
    expect(el.querySelectorAll('[data-testid=karaoke-search-row]')).toHaveLength(2);
  });

  it('says the catalog is unavailable instead of no songs', async () => {
    const { f, el, searchOpen, search } = setup();
    search.mockResolvedValueOnce({ library: { albums: [], tracks: [], artists: [] }, catalog: { albums: [], artists: [], recordings: [] }, provider: 'deezer', catalogFailed: true } as never);
    await f.whenStable();
    searchOpen.set(true);
    await f.whenStable();
    const input = el.querySelector<HTMLInputElement>('[data-testid=karaoke-search-input]')!;
    input.value = 'so';
    input.dispatchEvent(new Event('input'));
    await vi.waitFor(() => expect(search).toHaveBeenCalled());
    await f.whenStable();
    expect(el.querySelector('[data-testid=karaoke-search-catalog-down]')).not.toBeNull();
    expect(el.querySelector('[data-testid=karaoke-search-empty]')).toBeNull();
  });

  it('sends the item for a library track and the hit with a library for a catalog one', async () => {
    const { f, el, request, search } = setup();
    await f.whenStable();
    const input = el.querySelector<HTMLInputElement>('[data-testid=karaoke-search-input]')!;
    input.value = 'so';
    input.dispatchEvent(new Event('input'));
    await vi.waitFor(() => expect(search).toHaveBeenCalled());
    await f.whenStable();
    const rows = el.querySelectorAll<HTMLButtonElement>('[data-testid=karaoke-search-row]');
    expect(rows[0].textContent).toContain('karaoke.request.prepared');
    rows[0].click();
    await vi.waitFor(() => expect(request).toHaveBeenCalledWith({ itemId: 4 }));
    rows[1].click();
    await vi.waitFor(() => expect(request).toHaveBeenLastCalledWith({ provider: 'deezer', externalId: 'r1', albumExternalId: 'a1', releaseId: undefined, title: 'Catalog', artist: 'Bo' }));
  });
});
