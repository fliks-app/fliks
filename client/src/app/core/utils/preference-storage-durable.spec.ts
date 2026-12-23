import { Capacitor } from '@capacitor/core';
import { Preferences } from '@capacitor/preferences';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { durableKeys, loadDurable, readDurable, writeDurable } from './preference-storage';

const native = new Map<string, string>();
vi.mock('@capacitor/preferences', () => ({
  Preferences: { keys: vi.fn(), get: vi.fn(), set: vi.fn(), remove: vi.fn() },
}));

const KEY = 'fliks.downloads.cache.s::1';

describe('durable storage on a native app', () => {
  beforeEach(() => {
    localStorage.clear();
    native.clear();
    vi.spyOn(Capacitor, 'isNativePlatform').mockReturnValue(true);
    vi.mocked(Preferences.keys).mockImplementation(async () => ({ keys: [...native.keys()] }));
    vi.mocked(Preferences.get).mockImplementation(async ({ key }) => ({ value: native.get(key) ?? null }));
    vi.mocked(Preferences.set).mockImplementation(async ({ key, value }) => void native.set(key, value));
  });
  afterEach(async () => {
    vi.restoreAllMocks();
    await loadDurable();
  });

  it('moves the localStorage copy, dropped once a start finds both equal', async () => {
    localStorage.setItem(KEY, '[1]');
    await loadDurable();
    expect([native.get(KEY), readDurable(KEY), localStorage.getItem(KEY)]).toEqual(['[1]', '[1]', '[1]']);
    await loadDurable();
    expect(localStorage.getItem(KEY)).toBeNull();
    expect(readDurable(KEY)).toBe('[1]');
  });

  it('prefers the localStorage copy over an older native value, for one more start', async () => {
    native.set(KEY, '[1]');
    localStorage.setItem(KEY, '[1,2]');
    await loadDurable();
    expect([readDurable(KEY), native.get(KEY), localStorage.getItem(KEY)]).toEqual(['[1,2]', '[1,2]', '[1,2]']);
  });

  it('takes the native value when the localStorage copy is gone or unreadable', async () => {
    native.set(KEY, '[1]');
    await loadDurable();
    expect(readDurable(KEY)).toBe('[1]');
    localStorage.setItem(KEY, '[1');
    await loadDurable();
    expect([readDurable(KEY), native.get(KEY), localStorage.getItem(KEY)]).toEqual(['[1]', '[1]', null]);
  });

  it('keeps an unreadable copy that is the only one, so it still reads as unreadable', async () => {
    localStorage.setItem(KEY, '[1');
    await loadDurable();
    expect([readDurable(KEY), native.has(KEY), localStorage.getItem(KEY)]).toEqual(['[1', false, '[1']);
  });

  it('does not bring back a list emptied while both copies exist', async () => {
    localStorage.setItem(KEY, '[1]');
    await loadDurable();
    writeDurable(KEY, '[]');
    expect([native.get(KEY), localStorage.getItem(KEY)]).toEqual(['[]', '[]']);
    await loadDurable();
    expect([readDurable(KEY), localStorage.getItem(KEY)]).toEqual(['[]', null]);
  });

  it('keeps the stored value when a write fails, and writes again on the next change', async () => {
    native.set(KEY, '[1]');
    await loadDurable();
    vi.mocked(Preferences.set).mockRejectedValueOnce(new Error('full'));
    writeDurable(KEY, '[1,2]');
    expect(native.get(KEY)).toBe('[1]');
    writeDurable(KEY, '[1,2,3]');
    expect(native.get(KEY)).toBe('[1,2,3]');
  });

  it('writes nothing and lists nothing when the store could not be read', async () => {
    native.set(KEY, '[1]');
    vi.mocked(Preferences.keys).mockRejectedValue(new Error('bridge'));
    await loadDurable();
    writeDurable(KEY, '[]');
    expect(native.get(KEY)).toBe('[1]');
    expect(durableKeys('fliks.downloads.cache.')).toBeNull();
  });

  it('starts without the store past the limit, and ignores the late answer', async () => {
    vi.useFakeTimers();
    let answer!: (v: { keys: string[] }) => void;
    vi.mocked(Preferences.keys).mockReturnValue(new Promise((r) => (answer = r)));
    native.set(KEY, '[1]');
    localStorage.setItem(KEY, '[1,2]');
    const load = loadDurable();
    await vi.advanceTimersByTimeAsync(3000);
    await load;
    answer({ keys: [KEY] });
    await vi.advanceTimersByTimeAsync(0);
    writeDurable(KEY, '[]');
    expect([native.get(KEY), localStorage.getItem(KEY)]).toEqual(['[1]', '[1,2]']);
    expect(durableKeys('fliks.downloads.cache.')).toBeNull();
    vi.useRealTimers();
  });
});
