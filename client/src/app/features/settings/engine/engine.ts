import { Component, computed, inject, signal, OnInit } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import {
  EngineRemoteApiService,
  type EnginePathMapping,
  type EngineRemoteConfig,
  type EngineRemoteStatus,
} from '../../../core/services/api/engine-remote-api.service';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { SECRET_MASK } from '../../../shared/components/schema-form/schema-form';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { ToastService } from '../../../core/services/toast.service';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';

@Component({
  selector: 'app-engine-settings',
  imports: [FormsModule, TranslatePipe, TvSelectDirective, ToggleFieldComponent, LucideDynamicIcon],
  templateUrl: './engine.html',
})
export class EngineSettingsComponent implements OnInit {
  private readonly api = inject(EngineRemoteApiService);
  private readonly settingsApi = inject(SettingsApiService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly toast = inject(ToastService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly translate = inject(TranslateService);

  protected readonly icons = icons;
  readonly tab = signal<'resources' | 'connection'>('resources');
  /** Off: the built-in engine, saved as no URL, no token and no mapping. */
  readonly external = signal(false);
  /** The stored URL: the status describes the engine there, never the built-in one. */
  readonly savedUrl = signal('');
  readonly statusBadge = computed(
    () => ({ up: 'badge-success', down: 'badge-error', off: 'badge-ghost' })[this.status()],
  );
  readonly loading = signal(true);
  readonly saving = signal(false);
  readonly testing = signal(false);

  readonly url = signal('');
  readonly token = signal('');
  readonly tokenStored = signal(false);
  readonly tokenCleared = signal(false);
  readonly secretMask = SECRET_MASK;
  readonly probePath = signal('');
  readonly pathMappings = signal<EnginePathMapping[]>([]);
  readonly status = signal<EngineRemoteStatus>('off');
  readonly processUrl = signal('');
  readonly mismatch = signal(false);
  readonly testResult = signal<string | null>(null);
  /** The engine's one ffmpeg budget (playback, background jobs, optimizations); blank = `ffmpegSlotsAuto`. */
  readonly ffmpegSlots = signal('');
  readonly ffmpegSlotsAuto = signal<number | null>(null);
  /** The box's upload, drawn on the dashboard's egress chart; blank = unknown. */
  readonly wanUploadMbps = signal('');
  readonly wanUploadOn = computed(() => this.serverVersion.supports(SERVER_SINCE.dashboard));
  /** Selected GPU render node, or 'auto' to let the backend pick. */
  readonly gpuRenderNode = signal('auto');
  /** The device-picker row shows only with more than one GPU. */
  readonly gpus = signal<{ renderNode: string; label: string; kind: string; accel: string }[]>([]);
  /** Blank = the engine default. */
  readonly openclDevice = signal('');
  readonly ortThreads = signal('');
  readonly optimizePauseRestart = signal(false);

  async ngOnInit() {
    try {
      await this.refresh();
    } catch {
      /* interceptor */
    }
    this.loading.set(false);
  }

  private async refresh() {
    const [cfg, effective, all, gpusResp] = await Promise.all([
      this.api.get(),
      this.streamingApi.getEffectiveSettings().catch(() => null),
      this.settingsApi.getAll(true),
      this.streamingApi.getGpus().catch(() => ({ gpus: [], defaultNode: '' })),
    ]);
    this.gpus.set(gpusResp.gpus ?? []);
    this.wanUploadMbps.set(all['wan_upload_mbps'] ?? '');
    this.openclDevice.set(all['streaming_opencl_device'] ?? '');
    this.ortThreads.set(all['streaming_ort_threads'] ?? '');
    this.optimizePauseRestart.set(all['streaming_optimize_pause_restart'] === 'true');
    // Resolved value: a raw "auto" would hide an env var driving the engine, and saving would overwrite it.
    this.gpuRenderNode.set(effective?.gpuRenderNode ?? all['streaming_gpu_render_node'] ?? 'auto');
    if (effective) {
      this.ffmpegSlots.set(effective.ffmpegSlots ? String(effective.ffmpegSlots) : '');
      this.ffmpegSlotsAuto.set(effective.ffmpegSlotsAuto);
    }
    this.url.set(cfg.url);
    this.savedUrl.set(cfg.url);
    this.applyToken(cfg);
    this.pathMappings.set([...cfg.pathMappings]);
    this.external.set(!!cfg.url || cfg.pathMappings.length > 0);
    this.status.set(cfg.status);
    this.processUrl.set(cfg.processUrl);
    this.mismatch.set(!!cfg.mismatch);
  }

  private applyToken(cfg: EngineRemoteConfig) {
    this.token.set(cfg.token ?? '');
    this.tokenStored.set(
      !!cfg.token || !!cfg.secretsSet?.some((k) => k === 'token' || k === 'engine_token'),
    );
    this.tokenCleared.set(false);
  }

  onTokenInput(value: string) {
    this.token.set(value);
    if (value.trim()) this.tokenCleared.set(false);
  }

  /** Blank leaves the stored token alone, `null` erases it, as the API defines. */
  private tokenValue(): string | null | undefined {
    if (this.tokenCleared()) return null;
    const typed = this.token().trim();
    if (typed) return typed;
    return this.tokenStored() ? undefined : '';
  }

  setExternal(on: boolean) {
    this.external.set(on);
    this.testResult.set(null);
    if (on && this.pathMappings().length === 0) this.addMapping();
  }

  addMapping() {
    this.pathMappings.update((rows) => [...rows, { from: '', to: '' }]);
  }

  removeMapping(index: number) {
    this.pathMappings.update((rows) => rows.filter((_, i) => i !== index));
  }

  updateMapping(index: number, field: 'from' | 'to', value: string) {
    this.pathMappings.update((rows) =>
      rows.map((row, i) => (i === index ? { ...row, [field]: value } : row)),
    );
  }

  async save() {
    this.saving.set(true);
    this.testResult.set(null);
    try {
      const external = this.external();
      const cfg = await this.api.save({
        url: external ? this.url() : '',
        token: external ? this.tokenValue() : this.tokenStored() ? null : '',
        pathMappings: external ? this.pathMappings() : [],
      });
      this.url.set(cfg.url);
      this.savedUrl.set(cfg.url);
      this.pathMappings.set([...cfg.pathMappings]);
      await this.settingsApi.setBulk({
        streaming_ffmpeg_slots: this.ffmpegSlots(),
        ...(this.wanUploadOn() && { wan_upload_mbps: `${this.wanUploadMbps() ?? ''}` }),
        streaming_gpu_render_node: this.gpuRenderNode(),
        streaming_opencl_device: this.openclDevice(),
        streaming_ort_threads: this.ortThreads(),
        streaming_optimize_pause_restart: String(this.optimizePauseRestart()),
      });
      this.status.set(cfg.status);
      this.processUrl.set(cfg.processUrl);
      this.mismatch.set(!!cfg.mismatch);
      this.applyToken(cfg);
      this.toast.success(this.translate.instant('settings.engine.saved'));
    } catch {
      /* interceptor */
    }
    this.saving.set(false);
  }

  async testConnection() {
    this.testing.set(true);
    this.testResult.set(null);
    try {
      const probe = this.probePath().trim();
      const result = await this.api.test({
        url: this.url(),
        ...(this.token().trim() && { token: this.token().trim() }),
        ...(probe && { probePath: probe }),
      });
      if (!result.ok) {
        this.testResult.set(result.error);
        return;
      }
      const lines = [
        this.translate.instant('settings.engine.test_hello', {
          engine: result.engineVersion,
          protocol: result.protocolVersion,
        }),
      ];
      if (result.probeOk === true) {
        lines.push(this.translate.instant('settings.engine.test_probe_ok'));
      } else if (result.probeOk === false && result.probeError) {
        lines.push(
          this.translate.instant('settings.engine.test_probe_failed', {
            error: result.probeError,
          }),
        );
      }
      this.testResult.set(lines.join('\n'));
    } catch {
      /* interceptor */
    } finally {
      this.testing.set(false);
    }
  }
}
