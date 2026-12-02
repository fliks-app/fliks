import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { BehaviorSubject, Subject, of } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SseService } from '../../../core/services/sse.service';
import { TasksApiService } from '../../../core/services/api/tasks-api.service';
import type { TaskRow } from '../../../core/models/task';
import { ActivityPageComponent } from './activity-page';

const row = (id: number, rootId: number, state: TaskRow['state']) => ({ id, rootId, state }) as TaskRow;

function setup(query: Record<string, string> = {}, tasks: Record<number, TaskRow> = {}) {
  const changed = new Subject<unknown>();
  const params = new BehaviorSubject(convertToParamMap(query));
  const api = {
    list: vi.fn().mockResolvedValue({ data: [], total: 0, counts: {}, paused: { active: false, since: null, until: null, exempt: [], finishing: [] } }),
    summary: vi.fn().mockResolvedValue({ playbacks: 0, downloadsAwaitingImport: 0, failuresSince: 0, paused: { active: false, since: null, until: null } }),
    schedules: vi.fn().mockResolvedValue([]),
    onDemand: vi.fn().mockResolvedValue([]),
    get: vi.fn((id: number) => Promise.resolve(tasks[id])),
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: TasksApiService, useValue: api },
      { provide: SseService, useValue: { on: () => changed, connectionId: signal<string | null>(null) } },
      { provide: ActivatedRoute, useValue: { queryParamMap: params } },
    ],
  });
  const fixture = TestBed.createComponent(ActivityPageComponent);
  return { fixture, api, changed, page: fixture.componentInstance as unknown as { highlightId(): number | null; tab(): string } };
}

describe('ActivityPageComponent', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('fetches the list at once, without waiting for the SSE stream', async () => {
    const { api } = setup();
    await vi.advanceTimersByTimeAsync(0);
    expect(api.list).toHaveBeenCalledTimes(1);
  });

  it('collapses a burst of task.changed pings into a single refetch', async () => {
    const { api, changed } = setup();
    await vi.advanceTimersByTimeAsync(0);
    for (let i = 0; i < 20; i++) changed.next({});
    await vi.advanceTimersByTimeAsync(0);
    expect(api.list).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1000);
    expect(api.list).toHaveBeenCalledTimes(3);
    await vi.advanceTimersByTimeAsync(5000);
    expect(api.list).toHaveBeenCalledTimes(3);
  });

  it('arms no timer once destroyed', async () => {
    const { fixture, api, changed } = setup();
    await vi.advanceTimersByTimeAsync(0);
    changed.next({});
    changed.next({});
    fixture.destroy();
    await vi.advanceTimersByTimeAsync(5000);
    expect(api.list).toHaveBeenCalledTimes(2);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('follows a deep link to the live tab while the root is active', async () => {
    const { page } = setup({ task: '7' }, { 7: row(7, 5, 'running'), 5: row(5, 5, 'running') });
    await vi.advanceTimersByTimeAsync(0);
    expect(page.highlightId()).toBe(5);
    expect(page.tab()).toBe('live');
  });

  it('follows a deep link to the history tab once the root ended', async () => {
    const { page } = setup({ task: '5' }, { 5: row(5, 5, 'done') });
    await vi.advanceTimersByTimeAsync(0);
    expect(page.highlightId()).toBe(5);
    expect(page.tab()).toBe('history');
  });
});
