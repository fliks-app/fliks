import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DeviceService } from './device.service';
import { SoftKeyboardService } from './soft-keyboard.service';

describe('DeviceService.reducedEffects', () => {
  function create(override: string | null, deviceMemory: number | undefined): DeviceService {
    if (override) localStorage.setItem('fliks.deviceOverride', override);
    else localStorage.removeItem('fliks.deviceOverride');
    Object.defineProperty(navigator, 'deviceMemory', { value: deviceMemory, configurable: true });
    TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
    return TestBed.inject(DeviceService);
  }

  afterEach(() => {
    localStorage.removeItem('fliks.deviceOverride');
    delete (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
    document.body.classList.remove('reduced-effects');
    TestBed.resetTestingModule();
  });

  it('is on for a TV whatever its memory', () => {
    const device = create('tv', undefined);
    expect(device.reducedEffects()).toBe(true);
    expect(document.body.classList.contains('reduced-effects')).toBe(true);
  });

  it('is on for a device reporting 4 GB or less', () => {
    expect(create('phone', 4).reducedEffects()).toBe(true);
  });

  it('stays off for a larger or unreported memory', () => {
    expect(create('desktop', 8).reducedEffects()).toBe(false);
    TestBed.resetTestingModule();
    expect(create('desktop', undefined).reducedEffects()).toBe(false);
    expect(document.body.classList.contains('reduced-effects')).toBe(false);
  });
});

describe('DeviceService form factor on resize', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    TestBed.resetTestingModule();
  });

  it('ignores the height the soft keyboard takes, not a smaller window', () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q === '(pointer: coarse)' }));
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(1280);
    const height = vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(800);
    TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection()] });
    const device = TestBed.inject(DeviceService);
    const keyboard = TestBed.inject(SoftKeyboardService);
    expect(device.formFactor()).toBe('tablet');

    keyboard.open.set(true);
    height.mockReturnValue(400);
    window.dispatchEvent(new Event('resize'));
    expect(device.formFactor()).toBe('tablet');

    keyboard.open.set(false);
    window.dispatchEvent(new Event('resize'));
    expect(device.formFactor()).toBe('phone');
  });
});
