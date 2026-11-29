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

  it.each([
    [['requests.create'], true, true],
    [['media.create'], true, true],
    [['requests.create'], false, false],
  ])('knows series requests for %s on a server with them: %s', (perms, since, expected) => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ServerVersionService, useValue: { requestAdds: () => true, supports: () => since, supportsWhenKnown: async () => false } },
        { provide: AuthService, useValue: { hasPermission: (p: string) => perms.includes(p) } },
        { provide: StorageScopeService, useValue: { scope: signal('a') } },
      ],
    });
    expect(TestBed.inject(RequestsService).seriesRequests()).toBe(expected);
  });
});
