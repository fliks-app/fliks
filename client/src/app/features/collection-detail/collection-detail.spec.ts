import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ActivatedRoute, provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { CollectionDetailComponent } from './collection-detail';
import { ClockService } from '../../core/services/party/clock.service';
import { SseService } from '../../core/services/sse.service';
import { sseStub } from '../../testing/sse.stub';
import { collectionDetailFixture } from '../../testing/books.fixtures';

describe('CollectionDetailComponent', () => {
  async function setup() {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ClockService, useValue: { serverNow: () => Date.now(), sync: () => undefined } },
        provideRouter([]),
        provideTranslateService({ loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
        { provide: SseService, useValue: sseStub() },
        { provide: ActivatedRoute, useValue: { snapshot: { paramMap: new Map([['id', '10']]) } } },
      ],
    });
    const http = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(CollectionDetailComponent);
    http.expectOne('/api/collections/10').flush(collectionDetailFixture);
    await fixture.whenStable();
    fixture.detectChanges();
    return { fixture, http };
  }

  it('interleaves entries and missing positions in order, with the next-up link', async () => {
    const { fixture, http } = await setup();
    const tiles = fixture.componentInstance.tiles();
    expect(tiles.map((t) => t.position)).toEqual([1, 2, 3]);
    expect(tiles[1].kind).toBe('missing');
    expect(fixture.nativeElement.querySelectorAll('[data-missing]').length).toBe(1);
    expect(fixture.componentInstance.nextUp()).toEqual(['/books', '3']);
    http.verify();
  });

  it('reloads when any book is refreshed', async () => {
    const { fixture, http } = await setup();
    (TestBed.inject(SseService) as unknown as ReturnType<typeof sseStub>).deliver({ type: 'metadata.refreshed', mediaId: 99, manual: false });
    await new Promise((r) => setTimeout(r, 400));
    http.expectOne('/api/collections/10').flush(collectionDetailFixture);
    await fixture.whenStable();
    http.verify();
  });
});
