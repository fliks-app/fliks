import { RouterLink } from '@angular/router';
import { Component, computed, inject, signal, OnInit } from '@angular/core';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe, translatePlural } from '../../../core/pipes/translate-plural.pipe';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { StreamsApiService } from '../../../core/services/api/streams-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { ToastService } from '../../../core/services/toast.service';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';
import { formatBytes } from '../../../core/utils/format-bytes';

@Component({
  selector: 'app-streaming-settings',
  imports: [LoadFailedComponent, TvSelectDirective, FormsModule, RouterLink, TranslatePipe, TranslatePluralPipe, ToggleFieldComponent],
  templateUrl: './streaming.html',
})
export class StreamingSettingsComponent implements OnInit {
  private readonly api = inject(SettingsApiService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly streamsApi = inject(StreamsApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly versions = inject(ServerVersionService);
  protected readonly optimize = computed(() => this.versions.supports(SERVER_SINCE.optimize));

  readonly loading = signal(true);
  readonly loadFailed = signal(false);
  readonly saving = signal(false);

  readonly cacheBytes = signal(0);
  readonly cacheEntries = signal(0);
  /** The footprint is a recursive walk of every cached segment, so it lands
   *  well after the page. Until it does, 0 entries is unknown, not empty. */
  readonly cacheStatsLoaded = signal(false);
  readonly purging = signal(false);

  readonly segmentDuration = signal('3');
  readonly qsvPreset = signal('faster');
  readonly tonemapAlgo = signal('auto');
  /** HDR to SDR curve. Only the OpenCL and CPU paths apply it; the vpp_qsv and
   *  tonemap_vaapi fixed-function LUTs ignore it. */
  readonly tonemapCurve = signal('mobius');
  /** Transcode-cache budget and retention. Blank = keep the server default
   *  (the env var, or 20 GB / 4 h). */
  readonly cacheMaxGb = signal('');
  readonly cacheTtlHours = signal('');
  /** Concurrent background ffmpeg jobs (scans, thumbnails, marker detection).
   *  Blank = the cgroup/CPU-derived budget shown in {@link ffmpegSlotsAuto}. */
  readonly ffmpegSlots = signal('');
  readonly ffmpegSlotsAuto = signal(0);
  /** When off, detected black bars are kept instead of cropped — avoids a
   *  forced re-encode on low-power servers. Default on. */
  readonly autoCropEnabled = signal(true);
  /** When off, a session that could copy the video is transcoded instead -
   *  no DirectStream (remux) offered at all. Default on. */
  /** Pauses a streaming run once it gets too far ahead of the viewer, and
   *  resumes it as the viewer catches up. Default on. */
  readonly throttleEnabled = signal(true);
  /** Seconds a run may get ahead of the viewer before it pauses. */
  readonly throttleThresholdSeconds = signal('90');
  /** False when this host's ffmpeg build can't pause a run mid-stream (no
   *  stdin key, no POSIX fallback: a Windows build without the key). */
  readonly throttleAvailable = signal(true);
  /** 'directplay' tries Direct Play first, 'abr' always uses the HLS ladder; explicit quality picks are unaffected. */
  readonly autoQualityMode = signal<'directplay' | 'abr'>('directplay');
  readonly autoQualityModes = ['directplay', 'abr'] as const;
  /** A single entry (`['auto']`, e.g. macOS or no OpenCL/iGPU) hides the template row: nothing to choose. */
  readonly tonemapAlgosAvailable = signal<string[]>(['auto']);
  /** Selected GPU render node, or 'auto' to let the backend pick. */
  readonly gpuRenderNode = signal('auto');
  /** The device-picker row shows only with more than one GPU. */
  readonly gpus = signal<{ renderNode: string; label: string; kind: string; accel: string }[]>([]);
  /** Blank = engine default for the three advanced fields and 10 for the session cap. */
  readonly openclDevice = signal('');
  readonly ortThreads = signal('');
  readonly optimizePauseRestart = signal(false);
  readonly maxSessionsPerUser = signal('');
  readonly downloadsTotalRateKbps = signal('');

  ngOnInit(): void {
    void this.load();
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.loadFailed.set(false);
    try {
      const [all, algos, gpusResp, effective] = await Promise.all([
        this.api.getAll(true),
        this.streamingApi.getTonemapAlgos().catch(() => ({ available: ['auto'] })),
        this.streamingApi.getGpus().catch(() => ({ gpus: [], defaultNode: '' })),
        this.streamingApi.getEffectiveSettings().catch(() => null),
      ]);
      this.refreshCacheStats();
      this.segmentDuration.set(all['streaming_segment_duration'] ?? '3');
      this.qsvPreset.set(all['streaming_qsv_preset'] ?? 'faster');
      this.autoCropEnabled.set(all['streaming_auto_crop_enabled'] !== 'false');
      this.throttleEnabled.set(all['streaming_throttle_enabled'] !== 'false');
      this.throttleThresholdSeconds.set(all['streaming_throttle_threshold_seconds'] ?? '90');
      this.autoQualityMode.set(
        all['streaming_auto_quality_mode'] === 'abr' ? 'abr' : 'directplay',
      );
      this.openclDevice.set(all['streaming_opencl_device'] ?? '');
      this.ortThreads.set(all['streaming_ort_threads'] ?? '');
      this.optimizePauseRestart.set(all['streaming_optimize_pause_restart'] === 'true');
      this.maxSessionsPerUser.set(all['streaming_max_sessions_per_user'] ?? '');
      this.downloadsTotalRateKbps.set(all['downloads_total_rate_kbps'] ?? '');
      this.tonemapAlgosAvailable.set(algos.available ?? ['auto']);
      this.gpus.set(gpusResp.gpus ?? []);
      // Pre-fill from resolved values: raw keys would show "auto" while an env var drives the session, and saving would overwrite it.
      const algo = effective?.tonemapAlgo ?? all['streaming_tonemap_algo'] ?? 'auto';
      // A value this host can't run (e.g. opencl after a driver change) collapses to 'auto' so the select shows an option it has.
      this.tonemapAlgo.set(
        this.tonemapAlgosAvailable().includes(algo) ? algo : 'auto',
      );
      this.gpuRenderNode.set(
        effective?.gpuRenderNode ?? all['streaming_gpu_render_node'] ?? 'auto',
      );
      if (effective) {
        this.tonemapCurve.set(effective.tonemapCurve);
        this.cacheMaxGb.set(String(effective.cacheMaxGb));
        this.cacheTtlHours.set(String(effective.cacheTtlHours));
        this.ffmpegSlots.set(effective.ffmpegSlots ? String(effective.ffmpegSlots) : '');
        this.ffmpegSlotsAuto.set(effective.ffmpegSlotsAuto);
        this.throttleAvailable.set(effective.pauseCapability !== 'none');
      }
    } catch {
      this.loadFailed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  async save() {
    this.saving.set(true);
    try {
      await this.api.setBulk({
        streaming_segment_duration: this.segmentDuration(),
        streaming_qsv_preset: this.qsvPreset(),
        streaming_tonemap_algo: this.tonemapAlgo(),
        streaming_tonemap_curve: this.tonemapCurve(),
        streaming_cache_max_gb: this.cacheMaxGb(),
        streaming_cache_ttl_hours: this.cacheTtlHours(),
        streaming_ffmpeg_slots: this.ffmpegSlots(),
        streaming_gpu_render_node: this.gpuRenderNode(),
        streaming_auto_quality_mode: this.autoQualityMode(),
        streaming_auto_crop_enabled: String(this.autoCropEnabled()),
        streaming_throttle_enabled: String(this.throttleEnabled()),
        streaming_throttle_threshold_seconds: this.throttleThresholdSeconds(),
        streaming_opencl_device: this.openclDevice(),
        streaming_ort_threads: this.ortThreads(),
        streaming_optimize_pause_restart: String(this.optimizePauseRestart()),
        streaming_max_sessions_per_user: this.maxSessionsPerUser(),
        downloads_total_rate_kbps: this.downloadsTotalRateKbps(),
      });
      this.toast.success(this.translate.instant('settings.streaming.saved'));
    } catch { /* interceptor */ }
    this.saving.set(false);
  }

  private async refreshCacheStats() {
    this.cacheStatsLoaded.set(false);
    try {
      const stats = await this.streamsApi.transcodeCacheStats();
      this.cacheEntries.set(stats.entries);
      this.cacheBytes.set(stats.bytes);
    } catch {
      /* interceptor toasts it; the spinner still has to stop */
    } finally {
      this.cacheStatsLoaded.set(true);
    }
  }

  async purgeCache() {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('settings.streaming.cache_purge_title'),
      message: this.translate.instant('settings.streaming.cache_purge_confirm'),
      confirmLabel: this.translate.instant('settings.streaming.cache_purge_action'),
      variant: 'danger',
    });
    if (!confirmed) return;
    this.purging.set(true);
    try {
      const freed = await this.streamsApi.purgeTranscodeCache();
      this.toast.success(
        translatePlural(this.translate, 'settings.streaming.cache_purged', freed.entries, {
          size: this.formatBytes(freed.bytes),
        }),
      );
      await this.refreshCacheStats();
    } catch { /* interceptor */ }
    this.purging.set(false);
  }

  protected readonly formatBytes = formatBytes;
}
