import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DeviceService, detectDevice } from './device.service';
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

describe('detectDevice', () => {
  const withUa = (ua: string) => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(ua);
    return detectDevice();
  };
  const tail = 'AppleWebKit/537.36 (KHTML, like Gecko)';

  afterEach(() => vi.restoreAllMocks());

  it('reads a Vega Fire TV as a TV served by its server', () => {
    const d = withUa(`Mozilla/5.0 (Linux; Kepler 2.0; AFTCR001 user/90; wv) ${tail} Mobile Chrome/144.0.7559.246 Safari/537.36`);
    expect(d).toMatchObject({ input: 'dpad', formFactor: 'tv', tvPlatform: 'vega', standalone: false });
  });

  it('keeps the browser of an Android TV out of the installed app', () => {
    for (const model of ['AFTMM', 'BRAVIA 4K VH2', 'SHIELD Android TV']) {
      expect(withUa(`Mozilla/5.0 (Linux; Android 9; ${model}) ${tail} Chrome/120.0.0.0 Safari/537.36`).standalone).toBe(false);
    }
  });

  it('keeps the installed TV apps standalone', () => {
    expect(withUa(`Mozilla/5.0 (Linux; Android 9; AFTMM; wv) ${tail} Chrome/120.0.0.0 AndroidTV/1`)).toMatchObject({ tvPlatform: 'androidtv', standalone: true });
    expect(withUa(`Mozilla/5.0 (Web0S; Linux/SmartTV) ${tail} Chrome/94.0.0.0`)).toMatchObject({ tvPlatform: 'webos', standalone: true });
    expect(withUa(`Mozilla/5.0 (SMART-TV; LINUX; Tizen 6.5) ${tail} Chrome/85.0.0.0`)).toMatchObject({ tvPlatform: 'tizen', standalone: true });
  });
});
