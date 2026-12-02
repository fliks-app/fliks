import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { Subject, of } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { CountsApiService } from '../../core/services/api/counts-api.service';
import { LibrariesApiService } from '../../core/services/api/libraries-api.service';
import { MediaService } from '../../core/services/api/media.service';
import { OptimizeService } from '../../core/services/api/optimize.service';
import { QoeApiService, type QoeHistory } from '../../core/services/api/qoe-api.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { StreamsApiService, type ActiveStream } from '../../core/services/api/streams-api.service';
import { SubtitlesApiService } from '../../core/services/api/subtitles-api.service';
import { SystemApiService, type EgressReport, type EngineReport } from '../../core/services/api/system-api.service';
import { SystemChecksApiService } from '../../core/services/api/system-checks-api.service';
import { TasksApiService } from '../../core/services/api/tasks-api.service';
import { SERVER_SINCE, ServerVersionService } from '../../core/services/server-version.service';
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
  positionSeconds: 900, durationSeconds: 2900, videoReasons: ['SubtitleBurnIn'], audioReasons: [], containerReasons: [], reasonGroups: ['subtitles'], remote: true,
  device: null, systemName: null, posterUrl: null, download: false, qoe: { verdict: 'network' },
} as unknown as ActiveStream;

const ENGINE: EngineReport = { state: 'up', version: '0.9.1', ffmpegVersion: '8.1.3', load: { playbackRuns: 2, ffmpegSlots: 4, saturated: false }, nodes: { up: 1, total: 2 } };
const MBPS = 125_000;
const egressAt = (end: number): EgressReport => ({
  intervalSeconds: 60,
  since: end - 120_000,
  uploadMbps: 50,
  points: [
    { t: end - 60_000, totalBytes: 60 * 20 * MBPS, wanBytes: 60 * 2 * MBPS },
    { t: end, totalBytes: 60 * 40 * MBPS, wanBytes: 60 * 10 * MBPS },
  ],
});

interface Opts {
  dash: boolean;
  /** Server supports `SERVER_SINCE.dashboardLoad`. */
  load?: boolean;
  engine?: EngineReport;
  egress?: EgressReport;
  egressFn?: () => Promise<EgressReport>;
  history?: QoeHistory;
  historyFn?: (range: string) => Promise<QoeHistory>;
  health?: Record<string, unknown>;
  stats?: () => Promise<unknown>;
  tasksList?: () => Promise<unknown>;
  byDevice?: unknown[];
}

const HEALTH = { version: '7.5.0', uptimeSeconds: 200_000, database: { ok: true, latencyMs: 2 }, logs: { errors24h: 500, errorsCapped: true, warnings24h: 4, since: '2026-11-30T00:00:00Z' } };

function setup(opts: Opts) {
  const gate = (v: string) => (v === SERVER_SINCE.dashboardLoad ? !!opts.load : v === SERVER_SINCE.dashboard ? opts.dash : true);
  const live = new Subject<ActiveStream[] | null>();
  const sse = sseStub({ optimizeEvents: new Subject() });
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      { provide: ServerVersionService, useValue: { supports: gate, supportsWhenKnown: async (v: string) => gate(v) } },
      { provide: SseService, useValue: sse },
      { provide: StreamsApiService, useValue: { live$: live } },
      {
        provide: SystemApiService,
        useValue: {
          stats: opts.stats ?? (async () => ({
            pendingRequests: 3,
            diskSpace: [{ path: '/mnt/a', label: null, freeSpace: 200, totalSpace: 1000 }],
            filesystems: [{ fs: 'a', label: 'Series', freeSpace: 200, totalSpace: 1000, addedBytes30d: 100 }],
          })),
          health: async () => opts.health ?? HEALTH,
          engine: async () => opts.engine ?? ENGINE,
          egress: opts.egressFn ?? (async () => opts.egress ?? egressAt(Date.now())),
        },
      },
      {
        provide: QoeApiService,
        useValue: {
          summary: async () => ({ byVerdict: { ok: 9, network: 1, device: 0, server: 0, error: 0 }, byDevice: opts.byDevice ?? [] }),
          history: opts.historyFn ?? (async () => opts.history ?? HISTORY),
        },
      },
      { provide: CountsApiService, useValue: { get: async () => ({ mediaByLibrary: { 1: 12 }, pendingRequests: 3, openProblems: 1 }) } },
      { provide: LibrariesApiService, useValue: { listMine: async () => [{ id: 1, name: 'Films & Co' }] } },
      { provide: SubtitlesApiService, useValue: { getStats: async () => ({ total: 5, byStatus: { failed: 2 }, byProvider: {}, recent: [] }) } },
      { provide: MediaService, useValue: { getLeavingSoon: async () => [{}, {}] } },
      { provide: StreamingApiService, useValue: { getHwAccelInfo: async () => ({ hwAccel: 'qsv' }) } },
      { provide: TasksApiService, useValue: { list: opts.tasksList ?? (async () => ({ data: [] })), summary: async () => ({ playbacks: 0, downloadsAwaitingImport: 0, failuresSince: 0, paused: { active: false } }) } },
      { provide: OptimizeService, useValue: { queueStatus: async () => ({ paused: false, open: true, counts: { queued: 2 }, estimate: {} }) } },
      { provide: SystemChecksApiService, useValue: { report: signal({ checkedAt: null, checks: [] }), get: async () => ({ checkedAt: null, checks: [] }), run: async () => ({}) } },
    ],
  });
  const fixture = TestBed.createComponent(DashboardComponent);
  fixture.detectChanges();
  return { fixture, live, sse, el: fixture.nativeElement as HTMLElement, cmp: fixture.componentInstance };
}

async function settle(fixture: ReturnType<typeof setup>['fixture']) {
  await new Promise((r) => setTimeout(r));
  await fixture.whenStable();
  fixture.detectChanges();
}

describe('DashboardComponent', () => {
  afterEach(() => vi.useRealTimers());

  it('renders every block from its data', async () => {
    const { fixture, live, el } = setup({ dash: true, load: true });
    live.next([STREAM]);
    await settle(fixture);
    const text = el.textContent ?? '';
    expect(el.querySelector('article')?.textContent).toContain('Severance');
    expect(el.querySelector('article')?.textContent).toContain('dashboard.reason.subtitles');
    expect(text).toContain('90 %');
    expect(el.querySelector('#why-title')!.closest('section')!.textContent).toContain('75 %');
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

  it('forecasts the days to full and caps a distant horizon', async () => {
    const { fixture, cmp } = setup({ dash: true });
    await settle(fixture);
    expect(cmp.storage()[0]).toMatchObject({ pct: 80, days: 60, forecast: true });
    TestBed.resetTestingModule();
    const far = setup({ dash: true, stats: async () => ({ pendingRequests: 0, diskSpace: [], filesystems: [{ fs: 'a', label: 'A', freeSpace: 1e12, totalSpace: 2e12, addedBytes30d: 1000 }] }) });
    await settle(far.fixture);
    expect(far.cmp.storage()[0].days).toBeNull();
  });

  it('falls back to the disk list without a forecast on an older server', async () => {
    const { fixture, cmp } = setup({ dash: false });
    await settle(fixture);
    expect(cmp.storage()[0]).toMatchObject({ label: '/mnt/a', days: null, forecast: false });
  });

  it('shows an unavailable disk as unavailable, not as 0 %', async () => {
    const { fixture, el, cmp } = setup({ dash: true, stats: async () => ({ pendingRequests: 0, diskSpace: [], filesystems: [{ fs: 'a', label: 'A', freeSpace: 0, totalSpace: 0, addedBytes30d: 0 }] }) });
    await settle(fixture);
    expect(cmp.fullest()).toBeNull();
    expect(el.textContent).toContain('dashboard.disk_unavailable');
    expect(el.querySelector('#st-title')!.closest('section')!.textContent).not.toContain('%');
  });

  it('divides the reasons by the transcodes, not by the sum of the groups', async () => {
    const history = { ...HISTORY, reasons: [{ group: 'subtitles', count: 6 }, { group: 'audio', count: 6 }, { group: 'weird', count: 2 }] };
    const { fixture, cmp } = setup({ dash: true, history });
    await settle(fixture);
    expect(cmp.reasons().map((r) => [r.key, r.pct])).toEqual([['subtitles', 75], ['audio', 75], ['other', 25]]);
  });

  it('loads the history of the chosen range', async () => {
    const ranges: string[] = [];
    const { fixture, el } = setup({ dash: true, historyFn: async (r) => (ranges.push(r), HISTORY) });
    await settle(fixture);
    const buttons = [...el.querySelectorAll<HTMLButtonElement>('#plays-title ~ .join button')];
    buttons[2].click();
    await settle(fixture);
    expect(ranges).toEqual(['7d', '30d']);
    expect(el.querySelector('#plays-title ~ .join .btn-active')?.textContent).toContain('dashboard.range_30d');
  });

  it('flags the logs as since start only when no ring is capped', async () => {
    const capped = setup({ dash: true });
    await settle(capped.fixture);
    expect(capped.cmp.logsSinceStart()).toBe(false);
    TestBed.resetTestingModule();
    const open = setup({ dash: true, health: { ...HEALTH, logs: { ...HEALTH.logs, errorsCapped: false, warningsCapped: false } } });
    await settle(open.fixture);
    expect(open.cmp.logsSinceStart()).toBe(true);
  });

  it('reloads the tasks after a task event, debounced', async () => {
    vi.useFakeTimers();
    let calls = 0;
    const { fixture, sse } = setup({ dash: true, tasksList: async () => (calls++, { data: [] }) });
    await vi.advanceTimersByTimeAsync(10);
    await fixture.whenStable();
    expect(calls).toBe(1);
    sse.deliver({ type: 'task.changed' } as never);
    sse.deliver({ type: 'task.changed' } as never);
    await vi.advanceTimersByTimeAsync(1_100);
    expect(calls).toBe(2);
  });

  it('shows an error instead of the skeleton when the history fails, and keeps the rest', async () => {
    const { fixture, el, live } = setup({ dash: true, historyFn: async () => { throw new Error('x'); } });
    live.next([STREAM]);
    await settle(fixture);
    expect(el.textContent).toContain('dashboard.plays_error');
    expect(el.querySelector('.animate-pulse')).toBeNull();
    expect(el.querySelector('article')?.textContent).toContain('Severance');
  });

  it('keeps the last streams when a poll fails', async () => {
    const { fixture, live, cmp } = setup({ dash: true });
    live.next([STREAM]);
    live.next(null);
    await settle(fixture);
    expect(cmp.playing()).toHaveLength(1);
  });

  it('survives a failing stats route', async () => {
    const { fixture, el, cmp } = setup({ dash: true, stats: async () => { throw new Error('x'); } });
    await settle(fixture);
    expect(cmp.storage()).toEqual([]);
    expect(el.querySelector('#srv-title')).toBeTruthy();
    expect(cmp.loading()).toBe(false);
  });

  it('describes each bucket of the chart in text', async () => {
    const { fixture, el } = setup({ dash: true });
    await settle(fixture);
    expect(el.querySelectorAll('[role="img"][aria-label]').length).toBeGreaterThanOrEqual(2);
  });

  it('refreshes the checks through the attention list, not on first load', async () => {
    const { fixture, cmp } = setup({ dash: true });
    const att = (cmp as unknown as { attention: () => { refresh: () => Promise<void> } }).attention;
    await settle(fixture);
    const spy = vi.spyOn(att(), 'refresh');
    await cmp.load();
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it('shows the transcoder and outbound KPIs, the egress chart and the versions on a dashboardLoad server', async () => {
    const { fixture, el, cmp, live } = setup({ dash: true, load: true });
    live.next([STREAM]);
    await settle(fixture);
    expect(cmp.transcoder()).toMatchObject({ playbackRuns: 2, ffmpegSlots: 4, meter: 50 });
    expect(cmp.outbound()).toMatchObject({ wan: 10, total: 40, upload: 50, meter: 20 });
    const text = el.textContent ?? '';
    expect(text).toContain('dashboard.kpi_transcoder_nodes');
    expect(text).toContain('0.9.1');
    expect(text).toContain('dashboard.srv_ffmpeg');
    expect(el.querySelector('article')?.textContent).toContain('dashboard.outside_home');
    expect(el.querySelectorAll('#egress-title')[0].closest('section')!.querySelectorAll('[role="img"]')).toHaveLength(2);
  });

  it('flags a saturated transcoder and falls back to the engine state without load', async () => {
    const full = setup({ dash: true, load: true, engine: { ...ENGINE, load: { playbackRuns: 4, ffmpegSlots: 4, saturated: true } } });
    await settle(full.fixture);
    expect(full.el.textContent).toContain('dashboard.kpi_transcoder_full');
    TestBed.resetTestingModule();
    const down = setup({ dash: true, load: true, engine: { state: 'down' } });
    await settle(down.fixture);
    expect(down.el.textContent).toContain('dashboard.engine_down');
  });

  it('says it is collecting right after a restart', async () => {
    const { fixture, el } = setup({ dash: true, load: true, egress: { ...egressAt(Date.now()), points: [] } });
    await settle(fixture);
    expect(el.textContent).toContain('dashboard.egress_empty');
    expect(el.textContent).toContain('dashboard.kpi_outbound_none');
  });

  it('hides the load blocks on an older server', async () => {
    const { fixture, el, live } = setup({ dash: true, load: false });
    live.next([{ ...STREAM, remote: undefined } as ActiveStream]);
    await settle(fixture);
    expect(el.querySelector('#egress-title')).toBeNull();
    expect(el.textContent).not.toContain('dashboard.kpi_transcoder');
    expect(el.textContent).not.toContain('dashboard.outside_home');
  });

  it('lists the server device rows as they come, labelled from the newest raw label', async () => {
    const byDevice = [
      { device: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/121.0 Safari/537.36', raw: ['a', 'b'], systemName: null, engine: 'Blink', sessions: 7, stallSessions: 1, avgDroppedPct: null, hwDecoderPct: null, topVerdict: 'ok' },
    ];
    const { fixture, cmp, el } = setup({ dash: true, byDevice });
    await settle(fixture);
    expect(cmp.devices()).toHaveLength(1);
    expect(cmp.devices()[0].label).not.toContain('Mozilla');
    expect(el.querySelector('#qoe-title')!.closest('section')!.querySelectorAll('tbody tr')).toHaveLength(1);
  });

  it('hides the outbound rate once the last point is older than two intervals', async () => {
    const { fixture, el, cmp } = setup({ dash: true, load: true, egress: egressAt(Date.now() - 600_000) });
    await settle(fixture);
    expect(cmp.outbound()).toBeNull();
    expect(el.textContent).toContain('dashboard.kpi_outbound_stale');
  });

  it('shows an error, not a skeleton, when the egress route fails', async () => {
    const { fixture, el } = setup({ dash: true, load: true, egressFn: async () => { throw new Error('x'); } });
    await settle(fixture);
    expect(el.textContent).toContain('dashboard.egress_error');
    expect(el.querySelector('#egress-title')!.closest('section')!.querySelector('.animate-pulse')).toBeNull();
  });

  it('polls the engine and egress on a timer, not on each streams tick', async () => {
    vi.useFakeTimers();
    let engineCalls = 0;
    const { fixture, live } = setup({ dash: true, load: true });
    const sys = TestBed.inject(SystemApiService);
    const engine = sys.engine;
    sys.engine = async () => (engineCalls++, engine());
    await vi.advanceTimersByTimeAsync(10);
    const base = engineCalls;
    live.next([STREAM]);
    await vi.advanceTimersByTimeAsync(10);
    expect(engineCalls).toBe(base);
    await vi.advanceTimersByTimeAsync(31_000);
    await fixture.whenStable();
    expect(engineCalls).toBe(base + 1);
  });
});
