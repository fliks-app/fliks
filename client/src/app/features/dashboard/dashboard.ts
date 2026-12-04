import { Component, DestroyRef, OnInit, computed, inject, signal, viewChild } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { NgClass } from '@angular/common';
import { RouterLink } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { debounceTime, filter, fromEvent, merge, timer } from 'rxjs';
import { CountsApiService, type SidebarCounts } from '../../core/services/api/counts-api.service';
import { LibrariesApiService } from '../../core/services/api/libraries-api.service';
import { MediaService } from '../../core/services/api/media.service';
import { OptimizeService } from '../../core/services/api/optimize.service';
import {
  QoeApiService, type QoeHistory, type QoeHistoryRange, type QoeSummary, type QoeVerdict,
} from '../../core/services/api/qoe-api.service';
import { StreamingApiService } from '../../core/services/api/streaming-api.service';
import { StreamsApiService, type ActiveStream } from '../../core/services/api/streams-api.service';
import { SubtitlesApiService, type SubtitleStats } from '../../core/services/api/subtitles-api.service';
import { SystemApiService, type EgressReport, type EngineReport, type HealthReport, type StatsReport } from '../../core/services/api/system-api.service';
import { SystemChecksApiService } from '../../core/services/api/system-checks-api.service';
import { TasksApiService } from '../../core/services/api/tasks-api.service';
import type { QueueStatus } from '../../core/models/optimize';
import type { TaskRow, TaskSummary } from '../../core/models/task';
import { LocaleDatePipe } from '../../core/pipes/locale-date.pipe';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { formatBytes } from '../../core/utils/format-bytes';
import { parseDeviceLabel } from '../../core/utils/format-device-label';
import { SERVER_SINCE, ServerVersionService } from '../../core/services/server-version.service';
import { SseService } from '../../core/services/sse.service';
import { NeedsAttentionComponent } from '../../shared/components/needs-attention/needs-attention';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { ServerBootService } from '../../core/services/server-boot.service';
import { icons } from '../../shared/icons';
import { QOE_VERDICT_BAR_CLASS } from '../system/qoe-health';
import { daysToFull, egressBars, mbps, pointSeconds, reasonKey, usedPercent } from './dashboard-math';

const DAY_MS = 86_400_000;
const LOAD_REFRESH_MS = 30_000;

interface ContentItem {
  key: string;
  count: number;
  link: string;
  query?: Record<string, string>;
}

interface StorageRow {
  id: string;
  label: string;
  free: number;
  total: number;
  pct: number;
  days: number | null;
  forecast: boolean;
}

@Component({
  selector: 'app-dashboard',
  imports: [NgClass, RouterLink, LucideDynamicIcon, TranslatePipe, LocaleDatePipe, ResolveUrlPipe, NeedsAttentionComponent],
  templateUrl: './dashboard.html',
})
export class DashboardComponent implements OnInit {
  private readonly destroyRef = inject(DestroyRef);
  private readonly translate = inject(TranslateService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly system = inject(SystemApiService);
  private readonly streamsApi = inject(StreamsApiService);
  private readonly qoeApi = inject(QoeApiService);
  private readonly tasksApi = inject(TasksApiService);
  private readonly optimizeApi = inject(OptimizeService);
  private readonly countsApi = inject(CountsApiService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly subtitlesApi = inject(SubtitlesApiService);
  private readonly mediaApi = inject(MediaService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly sse = inject(SseService);
  private readonly checksApi = inject(SystemChecksApiService);
  private readonly confirmation = inject(ConfirmationService);
  protected readonly serverBoot = inject(ServerBootService);

  private readonly attention = viewChild(NeedsAttentionComponent);

  protected readonly icons = icons;
  protected readonly formatBytes = formatBytes;
  protected readonly fmt = (n: number) => n.toLocaleString(undefined, { maximumFractionDigits: 1 });
  protected readonly verdictClass = QOE_VERDICT_BAR_CLASS;
  protected readonly ranges: QoeHistoryRange[] = ['24h', '7d', '30d'];

  /** The blocks fed by routes added with the dashboard stay hidden on an older server. */
  readonly dash = computed(() => this.serverVersion.supports(SERVER_SINCE.dashboard));
  readonly tasksOn = computed(() => this.serverVersion.supports(SERVER_SINCE.tasks));
  readonly optimizeOn = computed(() => this.serverVersion.supports(SERVER_SINCE.optimize));

  readonly loading = signal(true);
  readonly stats = signal<StatsReport | null>(null);
  readonly health = signal<HealthReport | null>(null);
  readonly counts = signal<SidebarCounts | null>(null);
  readonly libraries = signal<{ id: number; name: string; count: number }[]>([]);
  readonly subStats = signal<SubtitleStats | null>(null);
  readonly leavingSoon = signal(0);
  readonly streams = signal<ActiveStream[]>([]);
  readonly liveAt = signal<Date | null>(null);
  readonly smooth = signal<QoeSummary | null>(null);
  readonly week = signal<QoeSummary | null>(null);
  readonly history = signal<QoeHistory | null>(null);
  readonly historyFailed = signal(false);
  readonly range = signal<QoeHistoryRange>('7d');
  readonly tasks = signal<TaskRow[]>([]);
  readonly taskSummary = signal<TaskSummary | null>(null);
  readonly queue = signal<QueueStatus | null>(null);
  readonly hwAccel = signal<string | null>(null);
  readonly engine = signal<EngineReport | null>(null);
  readonly egress = signal<EgressReport | null>(null);
  readonly egressFailed = signal(false);
  private readonly now = signal(Date.now());

  readonly playing = computed(() => this.streams().filter((s) => !s.download));
  readonly modeCount = computed(() => {
    const c = { directplay: 0, remux: 0, transcode: 0 };
    for (const s of this.playing()) c[s.mode]++;
    return c;
  });

  readonly smoothPct = computed(() => {
    const s = this.smooth();
    if (!s) return null;
    const total = Object.values(s.byVerdict).reduce((a, n) => a + n, 0);
    return total ? { pct: Math.round((s.byVerdict.ok / total) * 100), total } : null;
  });

  readonly storage = computed<StorageRow[]>(() => {
    const st = this.stats();
    if (!st) return [];
    const forecast = this.dash() && !!st.filesystems;
    const rows = forecast
      ? st.filesystems!.map((f, i) => ({ id: `${f.fs}-${i}`, label: f.label ?? f.fs, free: f.freeSpace, total: f.totalSpace, days: daysToFull(f) }))
      : st.diskSpace.map((d) => ({ id: d.path, label: d.label || d.path, free: d.freeSpace, total: d.totalSpace, days: null }));
    return rows.map((r) => ({ ...r, pct: usedPercent(r.free, r.total), forecast }));
  });
  readonly fullest = computed(() => [...this.storage()].filter((r) => r.total > 0).sort((a, b) => b.pct - a.pct)[0] ?? null);

  readonly contentItems = computed<ContentItem[]>(() => {
    const c = this.counts();
    const failed = this.subStats()?.byStatus['failed'] ?? 0;
    return [
      { key: 'requests', count: c?.pendingRequests ?? 0, link: '/requests', query: { status: 'pending' } },
      { key: 'problems', count: c?.openProblems ?? 0, link: '/requests' },
      { key: 'leaving', count: this.leavingSoon(), link: '/admin/settings/cleanup' },
      { key: 'subtitles', count: failed, link: '/admin/settings/subtitles' },
    ].filter((i) => i.count > 0);
  });
  readonly attentionTotal = computed(() => (this.checksApi.report()?.checks.length ?? 0) + this.contentItems().length);

  readonly bars = computed(() => {
    const h = this.history();
    if (!h) return [];
    const max = Math.max(1, ...h.buckets.map((b) => b.directPlay + b.remux + b.transcode));
    return h.buckets.map((b) => {
      const total = b.directPlay + b.remux + b.transcode;
      return { start: b.start, total, dp: (b.directPlay / max) * 100, rx: (b.remux / max) * 100, tc: (b.transcode / max) * 100 };
    });
  });
  readonly playTotals = computed(() => {
    const h = this.history();
    const t = { directPlay: 0, remux: 0, transcode: 0, hours: 0 };
    for (const b of h?.buckets ?? []) {
      t.directPlay += b.directPlay;
      t.remux += b.remux;
      t.transcode += b.transcode;
      t.hours += b.watchedMs / 3_600_000;
    }
    const all = t.directPlay + t.remux + t.transcode;
    const pct = (n: number) => (all ? Math.round((n / all) * 100) : 0);
    return { ...t, all, hours: Math.round(t.hours), dpPct: pct(t.directPlay), rxPct: pct(t.remux), tcPct: pct(t.transcode) };
  });
  readonly reasons = computed(() => {
    const rs = [...(this.history()?.reasons ?? [])].sort((a, b) => b.count - a.count);
    const transcodes = this.playTotals().transcode;
    return rs.map((r) => ({
      key: reasonKey(r.group),
      count: r.count,
      pct: transcodes ? Math.round((r.count / transcodes) * 100) : 0,
    }));
  });
  readonly profiles = computed(() => {
    const us = [...(this.history()?.users ?? [])].sort((a, b) => b.watchedMs - a.watchedMs).slice(0, 5);
    const max = Math.max(1, ...us.map((u) => u.watchedMs));
    return us.map((u) => ({ ...u, hours: Math.round(u.watchedMs / 3_600_000), width: (u.watchedMs / max) * 100 }));
  });

  readonly devices = computed(() =>
    (this.week()?.byDevice ?? []).slice(0, 5).map((d) => ({ ...d, label: this.deviceLabel(d.device, d.systemName) })),
  );

  /** The last point's rate, hidden once it is older than two intervals; the meter fills against the box upload when set. */
  readonly outbound = computed(() => {
    const e = this.egress();
    const p = e?.points.at(-1);
    if (!e || !p || this.now() - p.t > 2 * e.intervalSeconds * 1000) return null;
    const seconds = pointSeconds(e).at(-1)!;
    const wan = mbps(p.wanBytes, seconds);
    return { wan, total: mbps(p.totalBytes, seconds), upload: e.uploadMbps ?? null, meter: e.uploadMbps ? Math.min(100, (wan / e.uploadMbps) * 100) : null };
  });
  readonly egressChart = computed(() => {
    const e = this.egress();
    return e && e.points.length > 0 ? egressBars(e) : null;
  });
  readonly transcoder = computed(() => {
    const l = this.engine()?.load;
    return l
      ? {
          ...l,
          meter: l.ffmpegSlots > 0 ? Math.min(100, (l.slotsUsed / l.ffmpegSlots) * 100) : 0,
          busyDevices: l.devices.filter((d) => d.playbackReads + d.optimizeRuns > 0),
        }
      : null;
  });

  readonly uptime = computed(() => {
    const s = this.health()?.uptimeSeconds;
    return s == null ? null : { days: Math.floor(s / 86_400), hours: Math.floor((s % 86_400) / 3_600) };
  });

  ngOnInit() {
    this.streamsApi.live$.pipe(takeUntilDestroyed(this.destroyRef)).subscribe((s) => {
      if (!s) return;
      this.streams.set(s);
      this.liveAt.set(new Date());
    });
    merge(timer(LOAD_REFRESH_MS, LOAD_REFRESH_MS), fromEvent(document, 'visibilitychange')).pipe(
      filter(() => !document.hidden),
      takeUntilDestroyed(this.destroyRef),
    ).subscribe(() => void Promise.all([this.loadEngine(), this.loadEgress()]));
    this.sse.on('task.changed').pipe(debounceTime(1_000), takeUntilDestroyed(this.destroyRef)).subscribe(() => void this.loadTasks());
    this.sse.optimizeEvents.pipe(debounceTime(1_000), takeUntilDestroyed(this.destroyRef)).subscribe(() => void this.loadQueue());
    void this.load();
  }

  async load() {
    this.loading.set(true);
    try {
      await Promise.all([
        this.safe(this.system.stats(), (v) => this.stats.set(v)),
        this.safe(this.system.health(), (v) => this.health.set(v)),
        this.loadLibraries(),
        this.safe(this.subtitlesApi.getStats(), (v) => this.subStats.set(v)),
        this.safe(this.mediaApi.getLeavingSoon(), (v) => this.leavingSoon.set(v.length)),
        this.safe(this.qoeApi.summary(1), (v) => this.smooth.set(v)),
        this.safe(this.qoeApi.summary(7), (v) => this.week.set(v)),
        this.safe(this.streamingApi.getHwAccelInfo(), (v) => this.hwAccel.set(v.hwAccel)),
        this.loadHistory(),
        this.loadEngine(),
        this.loadEgress(),
        this.loadTasks(),
        this.loadQueue(),
        this.attention()?.refresh(),
      ]);
    } finally {
      this.loading.set(false);
    }
  }

  async restart() {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('system.restart_server'),
      message: this.translate.instant('system.restart_confirm'),
      variant: 'danger',
    });
    if (!confirmed) return;
    try {
      await this.system.restart();
    } catch {
      return;
    }
    this.serverBoot.waitAndReload('restarting');
  }

  async setRange(range: QoeHistoryRange) {
    this.range.set(range);
    await this.loadHistory();
  }

  private async loadLibraries() {
    try {
      const [counts, libs] = await Promise.all([this.countsApi.get(), this.librariesApi.listMine()]);
      this.counts.set(counts);
      this.libraries.set(libs.map((l) => ({ id: l.id, name: l.name, count: counts.mediaByLibrary[l.id] ?? 0 })));
    } catch {
      // blocks stay hidden
    }
  }

  private async loadHistory() {
    this.historyFailed.set(false);
    try {
      this.history.set(await this.qoeApi.history(this.range()));
    } catch {
      this.historyFailed.set(true);
    }
  }

  private async loadEngine() {
    await this.safe(this.system.engine(), (v) => this.engine.set(v));
  }

  private async loadEgress() {
    this.now.set(Date.now());
    try {
      this.egress.set(await this.system.egress(24));
      this.egressFailed.set(false);
    } catch {
      this.egressFailed.set(true);
    }
  }

  private async loadTasks() {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.tasks))) return;
    await Promise.all([
      this.safe(this.tasksApi.list({ view: 'live', limit: 5 }), (v) => this.tasks.set(v.data)),
      this.safe(this.tasksApi.summary(new Date(Date.now() - DAY_MS).toISOString()), (v) => this.taskSummary.set(v)),
    ]);
  }

  private async loadQueue() {
    if (await this.serverVersion.supportsWhenKnown(SERVER_SINCE.optimize)) await this.safe(this.optimizeApi.queueStatus(), (v) => this.queue.set(v));
  }

  /** A block whose route refuses or fails simply stays empty; the global interceptor reports the error. */
  private async safe<T>(p: Promise<T>, apply: (v: T) => void) {
    try {
      apply(await p);
    } catch {
      // block stays hidden
    }
  }

  deviceLabel(raw: string | null, systemName: string | null): string {
    if (!raw) return '-';
    const label = parseDeviceLabel(raw, systemName);
    return label ? this.translate.instant(label.key, label.params) : raw;
  }

  streamDevice(s: ActiveStream): string {
    return this.deviceLabel(s.device, s.systemName);
  }

  streamReasons(s: ActiveStream): string {
    return this.dash() ? s.reasonGroups.map((g) => this.translate.instant(`dashboard.reason.${reasonKey(g)}`)).join(', ') : '';
  }

  progress(s: ActiveStream): number {
    return s.durationSeconds > 0 ? Math.min(100, (s.positionSeconds / s.durationSeconds) * 100) : 0;
  }

  verdictOf(s: ActiveStream): QoeVerdict | null {
    return s.qoe?.verdict ?? null;
  }

  clock(seconds: number): string {
    const s = Math.max(0, Math.floor(seconds));
    const h = Math.floor(s / 3600);
    const m = String(Math.floor((s % 3600) / 60)).padStart(h ? 2 : 1, '0');
    return `${h ? `${h}:` : ''}${m}:${String(s % 60).padStart(2, '0')}`;
  }

  initial(name: string): string {
    return name.trim().charAt(0).toUpperCase();
  }
}
