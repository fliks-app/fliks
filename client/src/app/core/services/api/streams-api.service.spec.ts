import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { StreamsApiService } from './streams-api.service';

function setHidden(hidden: boolean) {
  Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
  document.dispatchEvent(new Event('visibilitychange'));
}

describe('StreamsApiService.live$', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection(), provideHttpClient(), provideHttpClientTesting()] });
  });
  afterEach(() => {
    setHidden(false);
    vi.useRealTimers();
  });

  it('sends one request per tick for two subscribers and stops with the last one', async () => {
    const http = TestBed.inject(HttpTestingController);
    const api = TestBed.inject(StreamsApiService);
    const a: unknown[] = [];
    const b: unknown[] = [];
    const s1 = api.live$.subscribe((v) => a.push(v));
    const s2 = api.live$.subscribe((v) => b.push(v));
    await vi.advanceTimersByTimeAsync(0);
    http.expectOne('/api/system/streams').flush([]);
    await vi.advanceTimersByTimeAsync(0);
    expect(a).toHaveLength(1);
    expect(b).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(5_000);
    http.expectOne('/api/system/streams').flush([]);
    s1.unsubscribe();
    s2.unsubscribe();
    await vi.advanceTimersByTimeAsync(10_000);
    http.expectNone('/api/system/streams');
  });

  it('does not poll while the tab is hidden', async () => {
    const http = TestBed.inject(HttpTestingController);
    const sub = TestBed.inject(StreamsApiService).live$.subscribe();
    await vi.advanceTimersByTimeAsync(0);
    http.expectOne('/api/system/streams').flush([]);
    setHidden(true);
    await vi.advanceTimersByTimeAsync(15_000);
    http.expectNone('/api/system/streams');
    sub.unsubscribe();
  });
});
