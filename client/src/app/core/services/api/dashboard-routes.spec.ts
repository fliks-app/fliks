import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { describe, expect, it } from 'vitest';
import { ServerVersionService } from '../server-version.service';
import { QoeApiService } from './qoe-api.service';
import { SystemApiService } from './system-api.service';

function setup(supports: boolean) {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideHttpClient(),
      provideHttpClientTesting(),
      { provide: ServerVersionService, useValue: { supportsWhenKnown: async () => supports } },
    ],
  });
  return { qoe: TestBed.inject(QoeApiService), system: TestBed.inject(SystemApiService), http: TestBed.inject(HttpTestingController) };
}

describe('the dashboard routes', () => {
  it('are read from a server that serves them', async () => {
    const { qoe, system, http } = setup(true);
    const history = qoe.history('7d');
    const engine = system.engine();
    const egress = system.egress(6);
    await Promise.resolve();
    http.expectOne((r) => r.url === '/api/system/qoe/history' && r.params.get('range') === '7d').flush({ collecting: true });
    http.expectOne('/api/system/engine').flush({ state: 'up' });
    http.expectOne((r) => r.url === '/api/system/egress' && r.params.get('hours') === '6').flush({ points: [] });
    expect(await history).toEqual({ collecting: true });
    expect(await engine).toEqual({ state: 'up' });
    expect(await egress).toEqual({ points: [] });
  });

  it('answer null on an older server, without a request', async () => {
    const { qoe, system, http } = setup(false);
    expect(await qoe.history('7d')).toBeNull();
    expect(await system.engine()).toBeNull();
    expect(await system.egress()).toBeNull();
    http.verify();
  });
});
