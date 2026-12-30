import { HttpClient } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { ClockService, bestSample, ntpSample } from './clock.service';

describe('clock math', () => {
  it('computes offset and delay from the four timestamps', () => {
    // Server runs 1000 ms ahead, 40 ms each way.
    const s = ntpSample(0, 1040, 1041, 81);
    expect(s.offset).toBe(1000);
    expect(s.delay).toBe(80);
  });

  it('keeps the minimum-delay sample', () => {
    const best = bestSample([
      { offset: 10, delay: 90 },
      { offset: 3, delay: 20 },
      { offset: 7, delay: 50 },
    ]);
    expect(best).toEqual({ offset: 3, delay: 20 });
  });
});

describe('ClockService', () => {
  it('keeps the last offset for a start without the server', async () => {
    localStorage.clear();
    const http = { get: vi.fn(() => of({ t1: Date.now() + 60_000, t2: Date.now() + 60_000 })) };
    const setup = () => {
      TestBed.resetTestingModule();
      TestBed.configureTestingModule({ providers: [{ provide: HttpClient, useValue: http }] });
      return TestBed.inject(ClockService);
    };
    await setup().sync();
    expect(setup().offsetMs()).toBeGreaterThan(59_000);
    localStorage.clear();
  });
});
