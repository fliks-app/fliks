import { provideZonelessChangeDetection, signal } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { AuthService } from '../auth.service';
import { ServerVersionService } from '../server-version.service';
import { StorageScopeService } from '../storage-scope.service';
import { RequestsService, type CreateSeriesRequestBody } from './requests.service';

describe('RequestsService series requests', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('splits more than 200 volumes into successive requests, the first answering', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ServerVersionService, useValue: { requestAdds: () => true, supports: () => false, supportsWhenKnown: async () => false } },
        { provide: AuthService, useValue: { hasPermission: () => true } },
        { provide: StorageScopeService, useValue: { scope: signal('a') } },
      ],
    });
    const http = TestBed.inject(HttpTestingController);
    const body: CreateSeriesRequestBody = {
      mediaType: 'book', provider: 'p', externalId: 's', title: 'S', wants: [], monitorNewSeasons: true,
      volumes: Array.from({ length: 450 }, (_, i) => `w${i}`),
    };
    const first = TestBed.inject(RequestsService).createSeries(body);
    const one = http.expectOne('/api/requests');
    expect(one.request.body.volumes).toHaveLength(200);
    one.flush({ id: 1 });
    await expect(first).resolves.toMatchObject({ id: 1 });
    await new Promise((r) => setTimeout(r));
    const two = http.expectOne('/api/requests');
    expect(two.request.body.volumes).toEqual(body.volumes.slice(200, 400));
    two.flush({ id: 1 });
    await new Promise((r) => setTimeout(r));
    expect(http.expectOne('/api/requests').request.body.volumes).toHaveLength(50);
  });

  async function grow(chunks: { status: number; body: object }[]) {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ServerVersionService, useValue: { requestAdds: () => true, supports: () => false, supportsWhenKnown: async () => false } },
        { provide: AuthService, useValue: { hasPermission: () => true } },
        { provide: StorageScopeService, useValue: { scope: signal('a') } },
      ],
    });
    const http = TestBed.inject(HttpTestingController);
    const body: CreateSeriesRequestBody = {
      mediaType: 'book', provider: 'p', externalId: 's', title: 'S', wants: [], monitorNewSeasons: true,
      volumes: Array.from({ length: 650 }, (_, i) => `w${i}`),
    };
    const first = TestBed.inject(RequestsService).createSeries(body);
    http.expectOne('/api/requests').flush({ id: 1 });
    await first;
    for (const c of chunks) {
      await new Promise((r) => setTimeout(r));
      http.expectOne('/api/requests').flush(c.body, { status: c.status, statusText: 'x' });
    }
    await new Promise((r) => setTimeout(r));
    return http;
  }

  it('keeps growing past a chunk whose volumes were all skipped', async () => {
    const http = await grow([
      { status: 409, body: { message: 'errors.series_volumes_all_skipped' } },
      { status: 200, body: { id: 1 } },
      { status: 200, body: { id: 1 } },
    ]);
    http.expectNone('/api/requests');
  });

  it('stops growing on any other error', async () => {
    const http = await grow([{ status: 500, body: { message: 'boom' } }]);
    http.expectNone('/api/requests');
  });

  it.each([
    [['requests.create'], true, true, true],
    [['media.create'], true, true, true],
    [['media.create'], false, true, false],
    [['requests.create'], true, false, false],
  ])('knows series requests for %s (request adds %s, series since %s): %s', (perms, requestAdds, since, expected) => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ServerVersionService, useValue: { requestAdds: () => requestAdds, supports: () => since, supportsWhenKnown: async () => false } },
        { provide: AuthService, useValue: { hasPermission: (p: string) => perms.includes(p) } },
        { provide: StorageScopeService, useValue: { scope: signal('a') } },
      ],
    });
    expect(TestBed.inject(RequestsService).seriesRequests()).toBe(expected);
  });
});
