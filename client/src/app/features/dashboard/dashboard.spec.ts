import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { Subject, of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { CountsApiService } from '../../core/services/api/counts-api.service';
import { LibrariesApiService } from '../../core/services/api/libraries-api.service';
import { MediaService } from '../../core/services/api/media.service';
import { OptimizeService } from '../../core/services/api/optimize.service';
import { QoeApiService, type QoeHistory } from '../../core/services/api/qoe-api.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { StreamsApiService, type ActiveStream } from '../../core/services/api/streams-api.service';
import { SubtitlesApiService } from '../../core/services/api/subtitles-api.service';
import { SystemApiService } from '../../core/services/api/system-api.service';
import { SystemChecksApiService } from '../../core/services/api/system-checks-api.service';
import { TasksApiService } from '../../core/services/api/tasks-api.service';
import { ServerVersionService } from '../../core/services/server-version.service';
import { SseService } from '../../core/services/sse.service';
import { sseStub } from '../../testing/sse.stub';
import { DashboardComponent } from './dashboard';

const HISTORY: QoeHistory = {
  collecting: true,
  buckets: [
    { start: '2026-11-29T00:00:00Z', directPlay: 6, remux: 2, transcode: 2, watchedMs: 7_200_000 },
    { start: '2026-11-30T00:00:00Z', directPlay: 4, remux: 0, transcode: 6, watchedMs: 3_600_000 },
  ],
  reasons: [{ group: 'subtitles', count: 6 }, { group: 'audio', count: 2 }, { group: 'future_group', count: 0 }],
  optimizable: { files: 23, sharePct: 60 },
  users: [{ userId: 1, name: 'Camille', watchedMs: 10_800_000, lastTitle: 'Dune' }],
};

const STREAM = {
  sessionId: 's1', mediaTitle: 'Severance', episodeLabel: 'S02E05', username: 'Leo', mode: 'transcode', hwAccel: 'qsv',
  positionSeconds: 900, durationSeconds: 2900, videoReasons: ['SubtitleBurnIn'], audioReasons: [], containerReasons: [],
  device: null, systemName: null, posterUrl: null, download: false, qoe: { verdict: 'network' },
} as unknown as ActiveStream;

function setup(opts: { dash: boolean; history?: QoeHistory }) {
  const live = new Subject<ActiveStream[]>();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: ServerVersionService, useValue: { supports: (v: string) => opts.dash || v !== '7.5.0' } },
      { provide: SseService, useValue: sseStub({ optimizeEvents: new Subject() }) },
      { provide: StreamsApiService, useValue: { live$: live } },
      {
        provide: SystemApiService,
        useValue: {
          stats: async () => ({
            pendingRequests: 3,
            diskSpace: [{ path: '/mnt/a', label: null, freeSpace: 200, totalSpace: 1000 }],
            filesystems: [{ fs: 'a', label: 'Series', freeSpace: 200, totalSpace: 1000, addedBytes30d: 100 }],
          }),
          health: async () => ({ version: '7.5.0', uptimeSeconds: 200_000, database: { ok: true, latencyMs: 2 }, logs: { errors24h: 500, errorsCapped: true, warnings24h: 4, since: '2026-11-30T00:00:00Z' } }),
        },
      },
      {
        provide: QoeApiService,
        useValue: {
          summary: async () => ({ byVerdict: { ok: 9, network: 1, device: 0, server: 0, error: 0 }, byDevice: [] }),
          history: async () => opts.history ?? HISTORY,
        },
      },
      { provide: CountsApiService, useValue: { get: async () => ({ mediaByLibrary: { 1: 12 }, pendingRequests: 3, openProblems: 1 }) } },
      { provide: LibrariesApiService, useValue: { listMine: async () => [{ id: 1, name: 'Films & Co' }] } },
      { provide: SubtitlesApiService, useValue: { getStats: async () => ({ total: 5, byStatus: { failed: 2 }, byProvider: {}, recent: [] }) } },
      { provide: MediaService, useValue: { getLeavingSoon: async () => [{}, {}] } },
      { provide: StreamingApiService, useValue: { getHwAccelInfo: async () => ({ hwAccel: 'qsv' }) } },
      { provide: TasksApiService, useValue: { list: async () => ({ data: [] }), summary: async () => ({ playbacks: 0, downloadsAwaitingImport: 0, failuresSince: 0, paused: { active: false } }) } },
      { provide: OptimizeService, useValue: { queueStatus: async () => ({ paused: false, open: true, counts: { queued: 2 }, estimate: {} }) } },
      { provide: SystemChecksApiService, useValue: { report: signal({ checkedAt: null, checks: [] }), get: async () => ({ checkedAt: null, checks: [] }), run: async () => ({}) } },
    ],
  });
  const fixture = TestBed.createComponent(DashboardComponent);
  fixture.detectChanges();
  return { fixture, live, el: fixture.nativeElement as HTMLElement };
}

async function settle(fixture: ReturnType<typeof setup>['fixture']) {
  await new Promise((r) => setTimeout(r));
  await fixture.whenStable();
  fixture.detectChanges();
}

describe('DashboardComponent', () => {
  it('renders every block from its data', async () => {
    const { fixture, live, el } = setup({ dash: true });
    live.next([STREAM]);
    await settle(fixture);
    const text = el.textContent ?? '';
    expect(el.querySelector('article')?.textContent).toContain('Severance');
    expect(el.querySelector('article')?.textContent).toContain('dashboard.reason.subtitles');
    expect(text).toContain('90 %');
    expect(text).toContain('dashboard.kpi_storage_full');
    expect(el.querySelectorAll('a[href="/libraries/Films%20&%20Co"]')).toHaveLength(1);
    expect(text).toContain('dashboard.content_requests');
    expect(text).toContain('dashboard.content_leaving');
    expect(el.querySelector('#why-title')!.closest('section')!.querySelectorAll('ul li')).toHaveLength(3);
    expect(text).toContain('dashboard.optimizable');
    expect(text).toContain('Camille');
    expect(text).toContain('500+');
    expect(el.querySelector('a[href="/admin/optimize"]')).toBeTruthy();
  });

  it('shows the QoE empty state with a link to the setting when collection is off', async () => {
    const { fixture, el } = setup({ dash: true, history: { ...HISTORY, collecting: false, buckets: [], reasons: [] } });
    await settle(fixture);
    expect(el.textContent).toContain('dashboard.qoe_off');
    expect(el.querySelector('#plays-title')?.closest('section')?.querySelector('a[href="/admin/playback-quality"]')).toBeTruthy();
  });

  it('hides the blocks of a server older than SERVER_SINCE.dashboard', async () => {
    const { fixture, el } = setup({ dash: false });
    await settle(fixture);
    expect(el.querySelector('#plays-title')).toBeNull();
    expect(el.querySelector('#why-title')).toBeNull();
    expect(el.querySelector('#prof-title')).toBeNull();
    expect(el.textContent).not.toContain('dashboard.disk_forecast');
    expect(el.querySelector('#srv-title')).toBeTruthy();
    expect(el.textContent).not.toContain('dashboard.srv_logs');
  });
});
