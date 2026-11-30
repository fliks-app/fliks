import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { OptimizeService } from '../../../core/services/api/optimize.service';
import { ToastService } from '../../../core/services/toast.service';
import {
  minutesToTime,
  timeToMinutes,
  type OptimizeSettings,
  type OptimizeWorker,
  type OriginalPolicy,
  type WorkerToken,
} from '../../../core/models/optimize';
import { InputFieldComponent } from '../../../shared/components/forms/input-field/input-field';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';

const POLICIES: OriginalPolicy[] = ['trash', 'keep', 'delete'];

@Component({
  selector: 'app-optimize-settings',
  imports: [
    RouterLink,
    TranslatePipe,
    InputFieldComponent,
    SelectFieldComponent,
    ToggleFieldComponent,
  ],
  templateUrl: './optimize-settings.html',
})
export class OptimizeSettingsComponent implements OnInit {
  private readonly api = inject(OptimizeService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  readonly policies = POLICIES;
  readonly loading = signal(true);
  readonly saving = signal(false);
  private current: OptimizeSettings | null = null;

  readonly windowOn = signal(false);
  readonly start = signal('22:00');
  readonly end = signal('06:00');
  readonly original = signal<OriginalPolicy>('trash');
  readonly retention = signal('7');
  readonly minFree = signal('20');
  readonly gpuReserve = signal('1');
  readonly cpuWeight = signal('2');
  readonly verifyDays = signal('30');
  readonly verifyBatch = signal('50');
  /** Per `<scope>/<device>` (or a bare device id for every worker): the job cap, blank = the device's own value. */
  readonly caps = signal<Record<string, string>>({});
  /** Per device id: the playback reserve, blank = the global one. */
  readonly reserves = signal<Record<string, string>>({});
  readonly workers = signal<OptimizeWorker[]>([]);
  private readonly tokens = signal<WorkerToken[]>([]);

  /** One cap per device of each worker, plus the saved caps of workers now offline. */
  readonly capKeys = computed(() => {
    const keys = new Set([
      ...this.workers().flatMap((w) => w.devices.map((d) => `${w.scope}/${d.id}`)),
      ...Object.keys(this.caps()),
    ]);
    return [...keys].sort();
  });

  readonly reserveIds = computed(() => {
    const ids = new Set([
      ...this.workers().flatMap((w) => w.devices.map((d) => d.id)),
      ...Object.keys(this.reserves()),
    ]);
    return [...ids].filter((id) => id !== 'cpu').sort();
  });

  /** `Server · cpu`, `<token name> · gpu0`; a bare key applies to every worker. */
  capLabel(key: string) {
    const slash = key.indexOf('/');
    if (slash < 0) {
      return `${this.translate.instant('settings.optimize.global.all_workers')} · ${key}`;
    }
    const scope = key.slice(0, slash);
    const token = this.tokens().find((t) => `t${t.id}` === scope);
    const who =
      scope === 'local'
        ? this.translate.instant('settings.optimize.global.server')
        : (token?.name ?? scope);
    return `${who} · ${key.slice(slash + 1)}`;
  }

  async ngOnInit() {
    try {
      const [s, workers, tokens] = await Promise.all([
        this.api.settings(),
        this.api.workers(),
        this.api.workerTokens(),
      ]);
      this.current = s;
      this.workers.set(workers);
      this.tokens.set(tokens);
      this.windowOn.set(s.window != null);
      if (s.window) {
        this.start.set(minutesToTime(s.window.startMin));
        this.end.set(minutesToTime(s.window.endMin));
      }
      this.original.set(s.optimizeOriginal);
      this.retention.set(String(s.trashRetentionDays));
      this.minFree.set(String(s.trashMinFreeGb));
      this.gpuReserve.set(String(s.gpuPlaybackBeforePause));
      this.cpuWeight.set(String(s.cpuWeight));
      this.verifyDays.set(String(s.verifyIntervalDays));
      this.verifyBatch.set(String(s.verifyBatch));
      this.reserves.set(
        Object.fromEntries(
          Object.entries(s.deviceGpuPlaybackBeforePause ?? {}).map(([k, v]) => [k, String(v)]),
        ),
      );
      this.caps.set(
        Object.fromEntries(Object.entries(s.deviceMaxJobs).map(([k, v]) => [k, String(v)])),
      );
    } catch {
      // The global interceptor toasts the reason; the form stays hidden.
    } finally {
      this.loading.set(false);
    }
  }

  setCap(id: string, v: string) {
    this.caps.update((m) => ({ ...m, [id]: v }));
  }

  setReserve(id: string, v: string) {
    this.reserves.update((m) => ({ ...m, [id]: v }));
  }

  /** Blank fields are left out: the device keeps its declared value. */
  private numbers(m: Record<string, string>) {
    return Object.fromEntries(
      Object.entries(m).flatMap(([k, v]) =>
        v.trim() === '' ? [] : [[k, Math.round(Number(v))] as const],
      ),
    );
  }

  async save() {
    if (!this.current) return;
    const startMin = timeToMinutes(this.start());
    const endMin = timeToMinutes(this.end());
    if (this.windowOn() && (startMin == null || endMin == null || startMin === endMin)) {
      this.toast.error(this.translate.instant('settings.optimize.global.window_invalid'));
      return;
    }
    const body: OptimizeSettings = {
      ...this.current,
      window: this.windowOn() ? { startMin: startMin!, endMin: endMin! } : null,
      optimizeOriginal: this.original(),
      trashRetentionDays: Math.max(0, Math.round(Number(this.retention()) || 0)),
      trashMinFreeGb: Math.max(0, Math.round(Number(this.minFree()) || 0)),
      gpuPlaybackBeforePause: Math.max(0, Math.round(Number(this.gpuReserve()) || 0)),
      cpuWeight: Math.max(1, Math.round(Number(this.cpuWeight()) || 1)),
      verifyIntervalDays: Math.max(0, Math.round(Number(this.verifyDays()) || 0)),
      verifyBatch: Math.max(1, Math.round(Number(this.verifyBatch()) || 1)),
      deviceMaxJobs: this.numbers(this.caps()),
      deviceGpuPlaybackBeforePause: this.numbers(this.reserves()),
    };
    delete body.paused;
    this.saving.set(true);
    try {
      this.current = await this.api.saveSettings(body);
      this.toast.success(this.translate.instant('settings.optimize.global.saved'));
    } catch {
      // The global interceptor toasts the reason.
    } finally {
      this.saving.set(false);
    }
  }
}
