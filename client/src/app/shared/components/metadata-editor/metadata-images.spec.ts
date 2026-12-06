import { TestBed } from '@angular/core/testing';
import { HttpTestingController } from '@angular/common/http/testing';
import { describe, expect, it, vi } from 'vitest';
import { bookSpecProviders } from '../../../features/media-detail/book/book-test-setup';
import type { ImageCandidate, ImageCandidates } from '../../../core/services/api/metadata-edit.models';
import { ToastService } from '../../../core/services/toast.service';
import type { SlotSpec } from './metadata-editor-model';
import { MAX_IMAGE_BYTES, MetadataImagesComponent, visibleCandidates } from './metadata-images';
import { clock } from './metadata-capture';

const cand = (id: string, language: string | null, origin: ImageCandidate['origin'] = 'provider'): ImageCandidate => ({
  id,
  previewUrl: `/api/images/preview/${id}`,
  source: 'tmdb',
  language,
  width: 1000,
  height: 1500,
  score: 5,
  origin,
});

const poster: SlotSpec = { slot: 'poster', level: 'media', id: 7, shape: 'poster', lockField: 'posterUrl', captureFileId: null };
const fanart: SlotSpec = { slot: 'fanart', level: 'media', id: 7, shape: 'wide', lockField: 'fanartUrl', captureFileId: 12 };

const answer = (candidates: ImageCandidate[], locked = false): ImageCandidates => ({
  current: { url: '/api/images/media/7/poster?v=abc', source: null, locked },
  candidates,
});

async function setup(slots: SlotSpec[], first: ImageCandidates) {
  TestBed.configureTestingModule({ providers: bookSpecProviders() });
  const fixture = TestBed.createComponent(MetadataImagesComponent);
  fixture.componentRef.setInput('slots', slots);
  fixture.detectChanges();
  const http = TestBed.inject(HttpTestingController);
  http.expectOne('/api/media/7/images/poster/candidates').flush(first);
  await fixture.whenStable();
  fixture.detectChanges();
  const el = fixture.nativeElement as HTMLElement;
  return { fixture, http, el };
}

describe('visibleCandidates', () => {
  const list = [cand('a', 'fr'), cand('b', 'en'), cand('c', null)];
  it('keeps everything on all, and the textless ones on a language', () => {
    expect(visibleCandidates(list, 'all')).toHaveLength(3);
    expect(visibleCandidates(list, 'fr').map((c) => c.id)).toEqual(['a', 'c']);
    expect(visibleCandidates(list, 'none').map((c) => c.id)).toEqual(['c']);
  });
});

describe('clock', () => {
  it('formats seconds as h:mm:ss', () => {
    expect(clock(2530)).toBe('0:42:10');
    expect(clock(-3)).toBe('0:00:00');
  });
});

describe('MetadataImagesComponent', () => {
  it('shows the stored image as its own first tile, never matched to a candidate', async () => {
    const { el } = await setup([poster], answer([cand('a', null)], true));
    expect(el.querySelector('[data-testid="current-image"]')).toBeTruthy();
    expect(el.querySelectorAll('[data-testid="candidate"]')).toHaveLength(1);
    expect(el.querySelector('[data-testid="candidate"][aria-pressed="true"]')).toBeNull();
  });

  it('shows the language filter only when candidates carry languages', async () => {
    const withLang = await setup([poster], answer([cand('a', 'fr'), cand('b', null)]));
    expect(withLang.el.querySelectorAll('[data-testid="candidate"]')).toHaveLength(2);
    expect(withLang.el.querySelector('[data-testid="image-language"]')).not.toBeNull();
    TestBed.resetTestingModule();
    const without = await setup([poster], answer([cand('a', null)]));
    expect(without.el.querySelector('[data-testid="image-language"]')).toBeNull();
  });

  it('filters on the media metadata language by default, when a candidate has it', async () => {
    const { el } = await setup([poster], { ...answer([cand('a', 'fr'), cand('b', 'en'), cand('c', null)]), language: 'fr' });
    expect((el.querySelector('[data-testid="image-language"]') as HTMLSelectElement).value).toBe('fr');
    expect(el.querySelectorAll('[data-testid="candidate"]')).toHaveLength(2);
    TestBed.resetTestingModule();
    const other = await setup([poster], { ...answer([cand('a', 'en')]), language: 'fr' });
    expect((other.el.querySelector('[data-testid="image-language"]') as HTMLSelectElement).value).toBe('all');
  });

  it('stages a picked candidate without saving it, and drops it on a second click', async () => {
    const { fixture, http, el } = await setup([poster], answer([cand('a', null), cand('b', null)]));
    const b = () => el.querySelectorAll('[data-testid="candidate"]')[1] as HTMLButtonElement;
    b().click();
    fixture.detectChanges();
    expect([...fixture.componentInstance.picks().values()].map((p) => p.candidate.id)).toEqual(['b']);
    expect(b().getAttribute('aria-pressed')).toBe('true');
    http.expectNone((r) => r.method === 'PUT');
    b().click();
    fixture.detectChanges();
    expect(fixture.componentInstance.picks().size).toBe(0);
  });

  it('unlocks the image by its metadata name', async () => {
    const { fixture, http, el } = await setup([poster], answer([cand('a', null)], true));
    (el.querySelector('[data-testid="image-unlock"]') as HTMLButtonElement).click();
    const req = http.expectOne((r) => r.method === 'PATCH' && r.url === '/api/media/7/metadata');
    expect(req.request.body).toEqual({ unlock: ['posterUrl'] });
    req.flush({ fieldSources: {} });
    await fixture.whenStable();
    http.expectOne('/api/media/7/images/poster/candidates').flush(answer([cand('a', null)]));
    await fixture.whenStable();
    fixture.detectChanges();
  });

  it('refuses a file over 5 MB before sending it', async () => {
    const { fixture, http, el } = await setup([poster], answer([cand('a', null)]));
    const toast = TestBed.inject(ToastService);
    const error = vi.spyOn(toast, 'error');
    const input = el.querySelector('[data-testid="image-file"]') as HTMLInputElement;
    const big = new File([new Uint8Array(MAX_IMAGE_BYTES + 1)], 'big.png', { type: 'image/png' });
    Object.defineProperty(input, 'files', { value: [big], configurable: true });
    input.dispatchEvent(new Event('change'));
    await fixture.whenStable();
    expect(error).toHaveBeenCalled();
    http.expectNone((r) => r.method === 'POST');
  });

  it('offers the capture panel only on a slot with a video file', async () => {
    const { fixture, http, el } = await setup([poster, fanart], answer([cand('a', null)]));
    expect(el.querySelector('[data-testid="image-capture"]')).toBeNull();
    (el.querySelector('[data-testid="slot-fanart"]') as HTMLButtonElement).click();
    fixture.detectChanges();
    http.expectOne('/api/media/7/images/fanart/candidates').flush(answer([cand('f', null)]));
    await fixture.whenStable();
    fixture.detectChanges();
    expect(el.querySelector('[data-testid="image-capture"]')).not.toBeNull();
  });

  it('says so when no provider has an image', async () => {
    const { el } = await setup([poster], answer([cand('a', null, 'embedded')]));
    expect(el.querySelector('[data-testid="no-provider"]')).not.toBeNull();
  });

  it('shows the note of a target without image slots', () => {
    TestBed.configureTestingModule({ providers: bookSpecProviders() });
    const fixture = TestBed.createComponent(MetadataImagesComponent);
    fixture.componentRef.setInput('slots', []);
    fixture.componentRef.setInput('noImages', 'metadata_editor.no_images_track');
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('[data-testid="no-images"]')).not.toBeNull();
  });
});
