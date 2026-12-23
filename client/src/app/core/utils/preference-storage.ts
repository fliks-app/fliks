import { Capacitor } from '@capacitor/core';
import { Preferences } from '@capacitor/preferences';
import { SessionVault } from '../plugins/session-vault.plugin';
import { IS_STANDALONE_BUNDLE } from './standalone-bundle';

const SESSIONS_KEY = 'fliks_sessions';
let vaultMigrated = false;

/** iOS keeps the sessions blob in the Keychain, with no localStorage fallback: a write fallback would put refresh tokens in
 *  backed-up WebKit storage, a read fallback would resurrect a stale copy after logout. */
const inVault = (key: string) => key === SESSIONS_KEY && Capacitor.getPlatform() === 'ios';

/** Moves a leftover localStorage copy into an empty vault, once. A vault failure rejects: it is never read as empty. */
async function readVault(): Promise<string | null> {
  const { value } = await SessionVault.get({ key: SESSIONS_KEY });
  if (vaultMigrated) return value ?? null;
  let legacy: string | null = null;
  try {
    legacy = localStorage.getItem(SESSIONS_KEY);
  } catch {
    /* no localStorage */
  }
  let result = value ?? null;
  if (legacy !== null) {
    if (result === null) {
      await SessionVault.set({ key: SESSIONS_KEY, value: legacy });
      result = legacy;
    }
    try {
      localStorage.removeItem(SESSIONS_KEY);
    } catch {
      /* ignore */
    }
  }
  vaultMigrated = true;
  return result;
}

/** Key/value persistence for state that must survive a restart (server URL, sessions): Capacitor `Preferences` on standalone bundles,
 *  plain localStorage elsewhere and as the fallback. */
export async function readPreference(key: string): Promise<string | null> {
  if (inVault(key)) return readVault();
  if (IS_STANDALONE_BUNDLE) {
    try {
      const { value } = await Preferences.get({ key });
      if (value !== null) return value;
    } catch {
      /* fall through to localStorage */
    }
  }
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** Resolves `false` when the value could not be stored — a caller holding the
 *  only other copy of a credential needs to know before dropping it. */
export async function writePreference(key: string, value: string): Promise<boolean> {
  if (inVault(key)) {
    try {
      await SessionVault.set({ key, value });
      return true;
    } catch {
      return false;
    }
  }
  if (IS_STANDALONE_BUNDLE) {
    try {
      await Preferences.set({ key, value });
      return true;
    } catch {
      // A stale Preferences value would shadow the localStorage fallback on read.
      try {
        await Preferences.remove({ key });
      } catch {
        return false;
      }
    }
  }
  try {
    localStorage.setItem(key, value);
    return true;
  } catch {
    return false;
  }
}

export async function removePreference(key: string): Promise<void> {
  if (inVault(key)) {
    await SessionVault.remove({ key });
    return;
  }
  if (IS_STANDALONE_BUNDLE) {
    try {
      await Preferences.remove({ key });
    } catch {
      /* fall through to localStorage */
    }
  }
  try {
    localStorage.removeItem(key);
  } catch {
    /* ignore */
  }
}

/** The download list, offline positions and automatic-download rules: a full disk can wipe the WebView's
 *  localStorage, so native apps keep them in `Preferences`, loaded once and then read from memory.
 *  Unlike `writePreference`, a rejected write keeps the stored value: a stale list beats a lost one. */
const DURABLE_PREFIXES = ['fliks.downloads.cache.', 'fliks.offline.', 'fliks.series.autoDownload.', 'fliks.playlists.autoDownload'];
/** How long the start waits for `Preferences`. */
const LOAD_LIMIT_MS = 3000;
const durable = new Map<string, string>();
/** 'local' until a native app has loaded `Preferences`; 'unreadable' writes nothing and lists nothing. */
let store: 'local' | 'native' | 'unreadable' = 'local';

const isDurable = (key: string) => DURABLE_PREFIXES.some((p) => key.startsWith(p));

function localKeys(): string[] {
  return Array.from({ length: localStorage.length }, (_, i) => localStorage.key(i)!).filter(isDurable);
}

function parses(value: string): boolean {
  try {
    JSON.parse(value);
    return true;
  } catch {
    return false;
  }
}

async function readNative(): Promise<[string, string][]> {
  const keys = (await Preferences.keys()).keys.filter(isDurable);
  const values = await Promise.all(keys.map((key) => Preferences.get({ key })));
  return keys.flatMap((key, i): [string, string][] => (values[i].value === null ? [] : [[key, values[i].value]]));
}

/** Runs before the app boots, and never holds or fails the start. */
export async function loadDurable(): Promise<void> {
  durable.clear();
  store = 'local';
  if (!Capacitor.isNativePlatform()) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    // Nothing is touched until every key has answered, so an answer past the limit changes nothing.
    const found = await Promise.race([
      readNative(),
      new Promise<never>((_, reject) => (timer = setTimeout(() => reject(new Error('timeout')), LOAD_LIMIT_MS))),
    ]);
    for (const [key, value] of found) durable.set(key, value);
    // A localStorage copy wins until a start finds both equal: a native write reports success before the disk has it.
    for (const key of localKeys()) {
      const old = localStorage.getItem(key)!;
      // An unreadable copy with no native value stays: a list that cannot be read removes nothing.
      if (old === durable.get(key) || (!parses(old) && durable.has(key))) localStorage.removeItem(key);
      else if (parses(old)) {
        durable.set(key, old);
        void Preferences.set({ key, value: old }).catch(() => {});
      } else durable.set(key, old);
    }
    store = 'native';
  } catch (e) {
    console.warn('[storage] not read', e);
    store = 'unreadable';
  } finally {
    clearTimeout(timer);
  }
}

export function readDurable(key: string): string | null {
  try {
    return store === 'native' ? (durable.get(key) ?? null) : localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** A failed write (full disk) leaves the stored value; the next change writes again. */
export function writeDurable(key: string, value: string): void {
  if (store === 'unreadable') return;
  try {
    if (store === 'native') {
      durable.set(key, value);
      void Preferences.set({ key, value }).catch(() => {});
      // A copy not yet dropped stays current, in case the native write never reached the disk.
      if (localStorage.getItem(key) === null) return;
    }
    localStorage.setItem(key, value);
  } catch {
    /* full or unavailable */
  }
}

/** Every stored key under `prefix`; `null` when the store could not be read. */
export function durableKeys(prefix: string): string[] | null {
  if (store === 'unreadable') return null;
  try {
    return (store === 'native' ? [...durable.keys()] : localKeys()).filter((k) => k.startsWith(prefix));
  } catch {
    return null;
  }
}
