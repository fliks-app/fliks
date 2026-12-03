import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { KaraokeApiService } from '../../../core/services/api/karaoke-api.service';
import type { KaraokeModel, KaraokeModels, KaraokeStatus } from '../../../core/services/api/karaoke.models';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { SseService } from '../../../core/services/sse.service';
import { ToastService } from '../../../core/services/toast.service';
import { InputFieldComponent } from '../../../shared/components/forms/input-field/input-field';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { KaraokeModelsComponent, parseAligners } from './karaoke-models';

/** The engine's provider names: each is ticked once `provider-check` showed it matches the CPU. */
export const VERIFIABLE_PROVIDERS = [
  'cuda',
  'nvtensorrtrtx',
  'amdgpu',
  'migraphx',
  'coreml',
  'openvino',
  'qnn',
  'vitisai',
  'webgpu',
  'directml',
] as const;
/** The verifiable providers the engine reports, in display order; the rest stay stored untouched. */
export function reportedProviders(reported: readonly string[]): string[] {
  return VERIFIABLE_PROVIDERS.filter((p) => reported.includes(p));
}
const MIN_BUDGET_MB = 256;
/** The server's default for `karaoke.verified_providers`. */
const DEFAULT_PROVIDERS = ['coreml', 'cuda', 'migraphx', 'directml'];
/** The engine's opt-in alignment model that the `quality` aligner names. */
export const QUALITY_MODEL_ID = 'w2v-bert-music-ctc';
/** Microsoft's page of the Windows App SDK runtime installers, which hold the Windows ML runtime. */
export const WINDOWS_ML_INSTALL_URL = 'https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads';

@Component({
  selector: 'app-karaoke-settings',
  imports: [FormsModule, TranslatePipe, InputFieldComponent, SelectFieldComponent, ToggleFieldComponent, KaraokeModelsComponent],
  templateUrl: './karaoke-settings.html',
})
export class KaraokeSettingsComponent implements OnInit {
  private readonly api = inject(KaraokeApiService);
  private readonly settingsApi = inject(SettingsApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  readonly gpuHelpUrl = 'https://docs.fliks.media/install/hardware-acceleration#karaoke';

  protected readonly minBudget = MIN_BUDGET_MB;
  protected readonly windowsMlUrl = WINDOWS_ML_INSTALL_URL;
  protected readonly checking = signal(false);
  protected readonly loading = signal(true);
  protected readonly saving = signal(false);
  protected readonly enabled = signal(false);
  protected readonly background = signal(true);
  protected readonly backgroundCpu = signal(false);
  protected readonly status = signal<KaraokeStatus | null>(null);
  protected readonly backgroundStatus = computed(() => backgroundState(this.status()));
  protected readonly autoDownload = signal(false);
  protected readonly aligner = signal<'standard' | 'quality'>('standard');
  protected readonly budget = signal('4096');
  protected readonly queueCap = signal('2');
  protected readonly verified = signal<string[]>(DEFAULT_PROVIDERS);
  protected readonly aligners = signal<Record<string, string>>({});

  protected readonly catalogue = signal<KaraokeModels | null>(null);
  /** The engine is absent or lacks the model routes. */
  protected readonly unavailable = signal(false);
  protected readonly providers = computed(() => reportedProviders(this.catalogue()?.runtime.providers ?? []));
  protected readonly qualityModel = computed(() => this.catalogue()?.models.find((m) => m.id === QUALITY_MODEL_ID));
  protected readonly qualityReady = computed(() => qualityModelReady(this.qualityModel()));
  protected readonly budgetValid = computed(() => Number(this.budget()) >= MIN_BUDGET_MB);

  constructor() {
    inject(SseService)
      .karaokeEvents.pipe(takeUntilDestroyed())
      .subscribe((e) => {
        if (e.type === 'sse.connected') void this.loadModels();
        else if (e.type === 'karaoke.model_changed') this.replace(e['model'] as KaraokeModel);
      });
  }

  async ngOnInit(): Promise<void> {
    try {
      const all = await this.settingsApi.getAll();
      this.enabled.set(all['karaoke.enabled'] === 'true');
      this.background.set(all['karaoke.background'] !== 'false');
      this.backgroundCpu.set(all['karaoke.background_cpu'] === 'true');
      this.autoDownload.set(all['karaoke.auto_download'] === 'true');
      this.aligner.set(all['karaoke.aligner'] === 'quality' ? 'quality' : 'standard');
      this.budget.set(all['karaoke.disk_budget_mb'] ?? '4096');
      this.queueCap.set(all['karaoke.queue_cap'] ?? '2');
      this.verified.set(parseProviders(all['karaoke.verified_providers']));
      this.aligners.set(parseAligners(all['karaoke.aligners']));
    } catch {
      // The interceptor toasts the reason; the defaults stay.
    }
    await Promise.all([this.loadModels(), this.loadStatus()]);
    this.loading.set(false);
  }

  protected async loadModels(): Promise<void> {
    try {
      this.catalogue.set(await this.api.models());
      this.unavailable.set(false);
    } catch (e) {
      if (!(e instanceof HttpErrorResponse) || e.status !== 503) this.toast.error(this.translate.instant('karaoke.admin.models_failed'));
      this.catalogue.set(null);
      this.unavailable.set(true);
    }
  }

  private async loadStatus(): Promise<void> {
    try {
      this.status.set(await this.api.status());
    } catch {
      this.status.set(null);
    }
  }

  protected async recheck(): Promise<void> {
    this.checking.set(true);
    await this.loadModels();
    this.checking.set(false);
  }

  /** Progress updates swap the model in place; a new state also moves the disk figures, so the catalogue loads again. */
  private replace(model: KaraokeModel): void {
    if (this.catalogue()?.models.find((m) => m.id === model.id)?.state !== model.state) void this.loadModels();
    else this.catalogue.update((c) => c && { ...c, models: c.models.map((m) => (m.id === model.id ? model : m)) });
  }

  protected toggleProvider(p: string, on: boolean): void {
    this.verified.update((v) => (on ? [...new Set([...v, p])] : v.filter((x) => x !== p)));
  }

  protected async save(): Promise<void> {
    if (!this.budgetValid()) return;
    this.saving.set(true);
    try {
      await this.settingsApi.setBulk({
        'karaoke.enabled': String(this.enabled()),
        'karaoke.background': String(this.background()),
        'karaoke.background_cpu': String(this.backgroundCpu()),
        'karaoke.auto_download': String(this.autoDownload()),
        'karaoke.aligner': this.aligner(),
        'karaoke.disk_budget_mb': String(Math.round(Number(this.budget()))),
        'karaoke.queue_cap': String(Math.min(20, Math.max(1, Math.round(Number(this.queueCap()))))),
        'karaoke.verified_providers': JSON.stringify(VERIFIABLE_PROVIDERS.filter((p) => this.verified().includes(p))),
      });
      this.toast.success(this.translate.instant('karaoke.admin.saved'));
      await this.loadStatus();
    } catch {
      // The interceptor toasts the reason.
    } finally {
      this.saving.set(false);
    }
  }
}

function parseProviders(raw: string | null | undefined): string[] {
  if (raw == null) return DEFAULT_PROVIDERS;
  try {
    const v: unknown = JSON.parse(raw);
    return Array.isArray(v) ? v.filter((p): p is string => typeof p === 'string') : [];
  } catch {
    return [];
  }
}

/** What the quality aligner needs: its model installed on the engine. */
export function qualityModelReady(model: KaraokeModel | undefined): boolean {
  return model?.state === 'installed';
}

export type BackgroundState = 'active' | 'active_worker' | 'active_cpu' | 'no_model' | 'no_gpu' | 'stopped';

/** Why the saved background pass runs or not; `null` while karaoke is off or the status is unknown. */
export function backgroundState(s: KaraokeStatus | null): BackgroundState | null {
  if (!s?.enabled) return null;
  if (s.background && s.workers > 0) return 'active_worker';
  if (s.background) return s.gpu ? 'active' : 'active_cpu';
  if (!s.separate) return 'no_model';
  return s.gpu ? 'stopped' : 'no_gpu';
}
