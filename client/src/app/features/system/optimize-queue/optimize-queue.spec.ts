import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { SseService } from '../../../core/services/sse.service';
import type { OptimizeJob, OptimizeWorker, QueueStatus, WorkerToken } from '../../../core/models/optimize';
import { sseStub } from '../../../testing/sse.stub';
import { OptimizeQueueComponent } from './optimize-queue';

describe('OptimizeQueueComponent: errorDetails', () => {
  function fixture() {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        provideTranslateService({
          lang: 'en',
          loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({ optimize: { queue: { error_class: { access: 'Access denied' } } } }) } },
        }),
        { provide: ConfirmationService, useValue: {} },
        { provide: SseService, useValue: sseStub({ connectionId: signal('c'), optimizeEvents: of() }) },
      ],
    });
    return TestBed.createComponent(OptimizeQueueComponent);
  }
  const component = () => fixture().componentInstance;
  const job = (error: OptimizeJob['error']) => ({ error }) as OptimizeJob;

  it('joins the class label, message and stderr, one per line', () => {
    expect(component().errorDetails(job({ class: 'access', message: 'denied', stderr: 'tail' }))).toBe('Access denied\ndenied\ntail');
  });

  it('keeps an unknown class as is and skips empty parts', () => {
    expect(component().errorDetails(job({ class: 'odd', message: '', stderr: '' }))).toBe('odd');
  });

  it('is null without an error', () => {
    expect(component().errorDetails(job(null))).toBeNull();
  });

  const status = (over: Partial<QueueStatus>): QueueStatus => ({
    paused: false,
    open: true,
    counts: {},
    estimate: { perLevel: {}, etaSeconds: null, endsAt: null },
    ...over,
  });

  it('reads the device counts from the server load', () => {
    const c = component();
    c.workers.set([
      {
        instance: 'abc',
        name: 'box',
        online: true,
        lastSeenAt: new Date().toISOString(),
        devices: [{ id: 'gpu0', name: 'Arc A380', encoders: [], decoders: [], maxJobs: 2 }],
        maxJobs: { gpu0: 2 },
        blocked: false,
        scope: 't1',
        load: { gpu0: { leased: 3, running: 2, paused: 0 } },
      } as unknown as OptimizeWorker,
    ]);
    expect(c.devices()).toMatchObject([
      { title: 'Arc A380', worker: 'box', instance: 'abc', maxJobs: 2, running: 2, waiting: 1, status: 'busy' },
    ]);
  });

  it('lists an enabled job token without a worker as an offline card', () => {
    const c = component();
    c.workers.set([{ instance: 'x', tokenId: 1, online: true, lastSeenAt: new Date().toISOString(), devices: [], maxJobs: {}, blocked: false, scope: 't1' } as unknown as OptimizeWorker]);
    c.tokens.set([
      { id: 1, name: 'seen', enabled: true, role: 'jobs', lastSeenAt: null },
      { id: 2, name: 'nas', enabled: true, role: 'both', lastSeenAt: null },
      { id: 3, name: 'off', enabled: false, role: 'jobs', lastSeenAt: null },
      { id: 4, name: 'play', enabled: true, role: 'playback', lastSeenAt: null },
    ] as WorkerToken[]);
    expect(c.devices().filter((d) => d.token)).toMatchObject([{ title: 'nas', offline: true, status: 'offline', seen: '' }]);
  });

  it('shows no_worker and its banner, the global pause first', () => {
    const f = fixture();
    const c = f.componentInstance;
    c.status.set(status({ noWorker: true }));
    expect(c.state()).toBe('no_worker');
    f.detectChanges();
    expect(f.nativeElement.textContent).toContain('optimize.queue.no_worker_banner');
    c.status.set(status({ noWorker: true, globalPause: true }));
    expect(c.state()).toBe('suspended_global');
  });
});
