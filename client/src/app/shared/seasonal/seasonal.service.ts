import { Injectable, computed, inject } from '@angular/core';
import { BrandingService } from '../../core/services/branding.service';
import { DeviceService } from '../../core/services/device.service';
import { DisplaySettingsService } from '../../core/services/display-settings.service';
import { SEASON_IDS, SeasonId, activeSeason } from './seasons';

/** The holiday theme shown today: enabled by the server, kept by the user, its particles drawn where the device can afford them. */
@Injectable({ providedIn: 'root' })
export class SeasonalService {
  private readonly brand = inject(BrandingService);
  private readonly display = inject(DisplaySettingsService);
  private readonly device = inject(DeviceService);
  private readonly saveData = !!(navigator as Navigator & { connection?: { saveData?: boolean } })
    .connection?.saveData;

  /** Something to turn off: the server enabled holidays and this device draws them. */
  readonly available = computed(
    () => this.brand.seasonal().length > 0 && !this.device.reducedEffects() && !this.saveData,
  );
  /** QA: `?season=<id>` shows that holiday whatever the date. */
  private readonly forced = SEASON_IDS.find(
    (id) => new URLSearchParams(location.search).get('season') === id,
  );

  readonly season = computed<SeasonId | null>(() =>
    this.display.settings().seasonalThemes
      ? (this.forced ?? activeSeason(this.brand.seasonal()))
      : null,
  );
  readonly particles = computed(() => (this.available() ? this.season() : null));
}
