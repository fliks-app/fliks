import { Component, OnInit, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { OptimizeService } from '../../../core/services/api/optimize.service';
import { ToastService } from '../../../core/services/toast.service';
import {
  minutesToTime,
  timeToMinutes,
  type OptimizeSettings,
  type OriginalPolicy,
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
  async ngOnInit() {
    try {
      const s = await this.api.settings();
      this.current = s;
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
    } catch {
      // The global interceptor toasts the reason; the form stays hidden.
    } finally {
      this.loading.set(false);
    }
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
