import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { BrandingService } from '../../core/services/branding.service';
import { DeviceService } from '../../core/services/device.service';
import { DisplaySettingsService } from '../../core/services/display-settings.service';
import { SearchStateService } from '../../core/services/search-state.service';
import { SeasonalService } from './seasonal.service';

describe('SeasonalService popcorn', () => {
  const query = signal('');
  const reducedEffects = signal(false);

  it('rains only for the exact word, where the device can afford it', () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: BrandingService, useValue: { seasonal: signal([]) } },
        { provide: DeviceService, useValue: { reducedEffects } },
        { provide: DisplaySettingsService, useValue: { settings: signal({ seasonalThemes: true }) } },
        { provide: SearchStateService, useValue: { query } },
      ],
    });
    const service = TestBed.inject(SeasonalService);
    const rains = (q: string) => (query.set(q), service.popcorn());

    expect(rains('')).toBe(false);
    expect(rains('popcorn time')).toBe(false);
    expect(rains(' Popcorn ')).toBe(true);
    expect(rains('pop-corn')).toBe(true);
    expect(service.particles()).toBeNull();

    reducedEffects.set(true);
    expect(service.popcorn()).toBe(false);
  });
});
