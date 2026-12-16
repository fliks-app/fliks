import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { ACCENT_PRESETS, BrandingService } from '../../../core/services/branding.service';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { ToastService } from '../../../core/services/toast.service';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';
import { ColorSwatchesComponent } from '../../../shared/components/color-swatches';

const NAME_KEY = 'branding.server_name';
const ACCENT_KEY = 'branding.accent';

@Component({
  selector: 'app-appearance-settings',
  imports: [FormsModule, TranslatePipe, LoadFailedComponent, LucideDynamicIcon, ColorSwatchesComponent],
  templateUrl: './appearance.html',
})
export class AppearanceSettingsComponent implements OnInit {
  private readonly api = inject(SettingsApiService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);
  protected readonly brand = inject(BrandingService);
  protected readonly icons = icons;
  protected readonly presets = ACCENT_PRESETS;

  readonly loading = signal(true);
  readonly loadFailed = signal(false);
  readonly saving = signal(false);
  readonly name = signal('');
  readonly accent = signal<string | null>(null);

  /** The draft accent, as the preview paints it. */
  protected readonly preview = computed(() => ACCENT_PRESETS.find((p) => p.id === this.accent()) ?? null);

  ngOnInit(): void {
    void this.load();
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.loadFailed.set(false);
    try {
      const map = await this.api.getAll(true);
      this.name.set(map[NAME_KEY] ?? '');
      this.accent.set(map[ACCENT_KEY] || null);
    } catch {
      this.loadFailed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  async save(): Promise<void> {
    this.saving.set(true);
    try {
      await this.api.setBulk({ [NAME_KEY]: this.name().trim(), [ACCENT_KEY]: this.accent() ?? '' });
      await this.brand.load();
      this.toast.success(this.translate.instant('settings.appearance.saved'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.saving.set(false);
    }
  }

  async pickLogo(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    await this.changeLogo(() => this.api.uploadBrandingLogo(file));
  }

  async removeLogo(): Promise<void> {
    await this.changeLogo(() => this.api.deleteBrandingLogo());
  }

  private async changeLogo(change: () => Promise<unknown>): Promise<void> {
    this.saving.set(true);
    try {
      await change();
      await this.brand.load();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.saving.set(false);
    }
  }
}
