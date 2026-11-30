import { TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { describe, expect, it } from 'vitest';
import { ServerVersionService } from '../server-version.service';
import { MediaService } from './media.service';

describe('MediaService.getCollections', () => {
  function setup(supported: boolean) {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ServerVersionService, useValue: { supportsWhenKnown: async () => supported } },
      ],
    });
    return { api: TestBed.inject(MediaService), http: TestBed.inject(HttpTestingController) };
  }

  it('reads every video kind in one request and keeps the collections of two titles or more', async () => {
    const { api, http } = setup(true);
    const p = api.getCollections(3, {}, ['movie', 'series']);
    await Promise.resolve();
    const req = http.expectOne((r) => r.url === '/api/collections');
    expect(req.request.params.get('kind')).toBe('movie,series');
    expect(req.request.params.get('libraryId')).toBe('3');
    req.flush([
      { id: 2, name: 'B', count: 2, posters: [] },
      { id: 1, name: 'A', count: 1, posters: [] },
      { id: 3, name: 'A', count: 3, posters: [] },
    ]);
    expect((await p).map((c) => c.id)).toEqual([3, 2]);
  });

  it('falls back on the TMDB list before collections', async () => {
    const { api, http } = setup(false);
    const p = api.getCollections(3, {}, ['movie']);
    await Promise.resolve();
    http.expectOne((r) => r.url === '/api/media/collections').flush([]);
    expect(await p).toEqual([]);
  });
});
