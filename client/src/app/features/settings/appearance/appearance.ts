import { Component, LOCALE_ID, OnInit, computed, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { ACCENT_PRESETS, BrandingService } from '../../../core/services/branding.service';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { ToastService } from '../../../core/services/toast.service';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';
import { ColorSwatchesComponent } from '../../../shared/components/color-swatches';
import { SEASON_IDS, nextDates } from '../../../shared/seasonal/seasons';

const NAME_KEY = 'branding.server_name';
const ACCENT_KEY = 'branding.accent';
const SEASONAL_KEY = 'branding.seasonal';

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
  protected readonly seasons = SEASON_IDS;
  private readonly dayMonth = new Intl.DateTimeFormat(inject(LOCALE_ID), { day: 'numeric', month: 'short' });
  /** In calendar order, each with its running or next dates. */
  protected readonly seasonRows = SEASON_IDS.map((id) => {
    const d = nextDates(id);
    return { id, start: d?.start.getTime() ?? Infinity, dates: d ? this.dayMonth.formatRange(d.start, d.end) : '' };
  }).sort((a, b) => a.start - b.start);

  readonly loading = signal(true);
  readonly loadFailed = signal(false);
  readonly saving = signal(false);
  readonly name = signal('');
  readonly accent = signal<string | null>(null);
  readonly seasonal = signal<readonly string[]>([]);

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
      this.seasonal.set((map[SEASONAL_KEY] ?? '').split(',').filter(Boolean));
    } catch {
      this.loadFailed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  async save(): Promise<void> {
    this.saving.set(true);
    try {
      await this.api.setBulk({
        [NAME_KEY]: this.name().trim(),
        [ACCENT_KEY]: this.accent() ?? '',
        [SEASONAL_KEY]: this.seasonal().join(','),
      });
      await this.brand.load();
      this.toast.success(this.translate.instant('settings.appearance.saved'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.saving.set(false);
    }
  }

  protected toggleSeason(id: string, on: boolean): void {
    this.seasonal.update((ids) => (on ? [...ids, id] : ids.filter((s) => s !== id)));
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
