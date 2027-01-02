import { Injectable, computed, inject, signal } from '@angular/core';
import { mergeOrdered } from '../plugin-ui/merge-ordered';
import { UsersApiService } from './api/users-api.service';
import { AuthService } from './auth.service';
import { SERVER_SINCE, ServerVersionService } from './server-version.service';
import { TvService } from './tv.service';

/** Stable identity of a home zone. Built-ins are fixed; per-library
 *  "recently added" zones are keyed by their library id. */
export type HomeSectionKey =
  | 'hero-carousel'
  | 'watch-parties'
  | 'received-recommendations'
  | 'libraries'
  | 'continue-watching'
  | 'queue'
  | 'recently-played'
  | 'recommendations'
  | 'likes'
  | 'recently-added'
  | 'playlists'
  | 'coming-soon'
  | 'requests-recent'
  | `library-recent:${number}`;

export type HomeSectionType =
  | 'hero-carousel'
  | 'watch-parties'
  | 'received-recommendations'
  | 'libraries'
  | 'continue-watching'
  | 'queue'
  | 'recently-played'
  | 'recommendations'
  | 'likes'
  | 'recently-added'
  | 'playlists'
  | 'coming-soon'
  | 'requests-recent'
  | 'library-recent';

/** What the "Recently added" zones rank by — must match the backend
 *  `RecentlyAddedMode`. */
export type RecentlyAddedMode = 'media' | 'file' | 'both';

export interface HomeSectionPref {
  key: HomeSectionKey;
  visible: boolean;
}

export interface ResolvedHomeSection {
  key: HomeSectionKey;
  type: HomeSectionType;
  visible: boolean;
  libraryId?: number;
  libraryName?: string;
}

export interface HomeSettings {
  order: HomeSectionPref[];
  recentlyAddedMode: RecentlyAddedMode;
}

const STORAGE_KEY = 'home.settings';
const LIBRARY_RECENT_PREFIX = 'library-recent:';

const BUILTIN_ORDER: HomeSectionKey[] = [
  'hero-carousel',
  'watch-parties',
  'received-recommendations',
  'libraries',
  'continue-watching',
  'queue',
  'recently-played',
  'recommendations',
  'likes',
  'recently-added',
  'playlists',
  'coming-soon',
];

/** Shown only once a layout asks for them: the rail carries the libraries, the top bar the queue. */
const HIDDEN_BY_DEFAULT: ReadonlySet<HomeSectionKey> = new Set<HomeSectionKey>(['libraries', 'queue']);

const DEFAULTS: HomeSettings = {
  order: BUILTIN_ORDER.map((key) => ({ key, visible: !HIDDEN_BY_DEFAULT.has(key) })),
  recentlyAddedMode: 'file',
};

/** Zones the 10-foot UI does not show. Recent requests is an admin surface
 *  (approve, decline, profile names) the TV layout was never designed for. */
const HIDDEN_ON_TV: ReadonlySet<HomeSectionKey> = new Set<HomeSectionKey>([
  'requests-recent',
  'received-recommendations',
]);

/** Home personalization: the zones come from the account once synced, else from this device; the "recently added" mode stays on the device. */
@Injectable({ providedIn: 'root' })
export class HomeSettingsService {
  private readonly tv = inject(TvService);
  private readonly auth = inject(AuthService);
  private readonly usersApi = inject(UsersApiService);
  private readonly serverVersion = inject(ServerVersionService);

  private readonly local = signal<HomeSettings>(this.load());
  private readonly account = computed(() => this.auth.user()?.homeLayout ?? null);
  /** One layout for every device of the account. */
  readonly synced = computed(() => this.account() !== null);
  readonly settings = computed<HomeSettings>(() => {
    const local = this.local();
    return { ...local, order: (this.account() as HomeSectionPref[] | null) ?? local.order };
  });
  /** The options dialog, at the app's root. */
  readonly optionsOpen = signal(false);
  /** One save at a time, so the last one sent is the one kept. */
  private saving: Promise<void> = Promise.resolve();
  /** The layout of the last save: an older answer is not shown over it. */
  private latest: HomeSectionPref[] | null = null;

  private load(): HomeSettings {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<HomeSettings>;
        return {
          order: Array.isArray(parsed.order) ? parsed.order : DEFAULTS.order,
          recentlyAddedMode: parsed.recentlyAddedMode ?? DEFAULTS.recentlyAddedMode,
        };
      }
    } catch {
      /* private mode / corrupt value */
    }
    return { order: [...DEFAULTS.order], recentlyAddedMode: DEFAULTS.recentlyAddedMode };
  }

  private persist(next: HomeSettings): void {
    this.local.set(next);
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    } catch {
      /* private mode / SSR */
    }
  }

  /** Persist the full ordered list of prefs. */
  setOrder(order: HomeSectionPref[]): void {
    if (this.synced()) this.saveAccount(order);
    else this.persist({ ...this.local(), order });
  }

  /** On, this device's zones become those of every device; off, each device keeps its own. */
  setSynced(on: boolean): void {
    if (on === this.synced()) return;
    const { order } = this.settings();
    if (!on) this.persist({ ...this.local(), order });
    this.saveAccount(on ? order : null);
  }

  /** Reads what another device changed, the sync itself included. */
  refresh(): void {
    if (this.serverVersion.supports(SERVER_SINCE.homeLayout)) void this.saving.then(() => this.auth.refreshUser());
  }

  private saveAccount(homeLayout: HomeSectionPref[] | null): void {
    const user = this.auth.user();
    if (!user) return;
    const before = user.homeLayout;
    this.latest = homeLayout;
    this.auth.patchUser({ homeLayout });
    this.saving = this.saving.then(async () => {
      try {
        // The server adds the zones this device does not know.
        const saved = await this.usersApi.update(user.id, { homeLayout });
        if (this.latest === homeLayout && saved.homeLayout !== undefined) this.auth.patchUser({ homeLayout: saved.homeLayout });
      } catch {
        // The global interceptor shows the error; a newer change is not undone.
        if (this.latest === homeLayout) this.auth.patchUser({ homeLayout: before });
      }
    });
  }

  setMode(recentlyAddedMode: RecentlyAddedMode): void {
    this.persist({ ...this.local(), recentlyAddedMode });
  }

  /** Reset zone order + visibility to defaults; leaves the recently-added mode. The saved gated and per-library zones are
   *  sent too: the server keeps the ones a save leaves out. */
  resetLayout(): void {
    const saved = this.settings().order.map((p) => p.key);
    const order = DEFAULTS.order.map((p) => ({ ...p }));
    if (saved.includes('requests-recent')) {
      order.splice(order.findIndex((p) => p.key === 'recently-added'), 0, { key: 'requests-recent', visible: true });
    }
    const libraries = saved.filter((key) => key.startsWith(LIBRARY_RECENT_PREFIX));
    this.setOrder([...order, ...libraries.map((key) => ({ key, visible: false }))]);
  }

  /** Reconcile the saved order with what exists now: keep saved zones, append missing built-ins (visible) and one hidden zone per library, drop gone libraries. */
  resolve(
    libraries: { id: number; name: string }[],
    opts: { requests?: boolean } = {},
  ): ResolvedHomeSection[] {
    const libName = new Map(libraries.map((l) => [l.id, l.name]));
    const available = new Set<HomeSectionKey>(BUILTIN_ORDER);
    if (opts.requests) available.add('requests-recent');
    // The one answer to "which zones exist here", form factor included: home renders it and its editor lists it.
    if (this.tv.isTv()) for (const key of HIDDEN_ON_TV) available.delete(key);
    for (const lib of libraries) {
      available.add(`${LIBRARY_RECENT_PREFIX}${lib.id}` as HomeSectionKey);
    }

    // Saved layouts predating this zone get it on top (new users get it first via DEFAULTS), so it skips the generic append.
    const otherBuiltins = DEFAULTS.order.filter(
      (p) =>
        p.key !== 'received-recommendations' &&
        p.key !== 'watch-parties' &&
        p.key !== 'hero-carousel' &&
        p.key !== 'recently-played' &&
        p.key !== 'queue',
    );
    let merged = mergeOrdered(this.settings().order, otherBuiltins, available, (p) => p.key);
    if (available.has('received-recommendations') && !merged.some((p) => p.key === 'received-recommendations')) {
      merged = [{ key: 'received-recommendations', visible: true }, ...merged];
    }
    // Same for watch parties, which sit above everything.
    if (!merged.some((p) => p.key === 'watch-parties')) {
      merged = [{ key: 'watch-parties', visible: true }, ...merged];
    }
    // The carousel is pinned first, saved layout or not.
    if (!merged.some((p) => p.key === 'hero-carousel')) {
      merged = [{ key: 'hero-carousel', visible: true }, ...merged];
    }
    // Split out of "continue watching": a saved layout gets it where that zone drew it.
    if (!merged.some((p) => p.key === 'recently-played')) {
      const at = merged.findIndex((p) => p.key === 'continue-watching') + 1;
      merged = [...merged.slice(0, at), { key: 'recently-played', visible: true }, ...merged.slice(at)];
    }
    if (!merged.some((p) => p.key === 'queue')) {
      const at = merged.findIndex((p) => p.key === 'continue-watching') + 1;
      merged = [...merged.slice(0, at), { key: 'queue', visible: false }, ...merged.slice(at)];
    }
    // Permission-gated: defaults visible just above "recently-added" unless a saved order (handled above) wins.
    if (available.has('requests-recent') && !merged.some((p) => p.key === 'requests-recent')) {
      const pref: HomeSectionPref = { key: 'requests-recent', visible: true };
      const at = merged.findIndex((p) => p.key === 'recently-added');
      merged = at >= 0 ? [...merged.slice(0, at), pref, ...merged.slice(at)] : [...merged, pref];
    }
    for (const lib of libraries) {
      const key = `${LIBRARY_RECENT_PREFIX}${lib.id}` as HomeSectionKey;
      if (!merged.some((p) => p.key === key)) {
        merged = [...merged, { key, visible: false }];
      }
    }

    return merged.map((pref) => this.describe(pref, libName));
  }

  private describe(
    pref: HomeSectionPref,
    libName: Map<number, string>,
  ): ResolvedHomeSection {
    if (pref.key.startsWith(LIBRARY_RECENT_PREFIX)) {
      const libraryId = Number(pref.key.slice(LIBRARY_RECENT_PREFIX.length));
      return {
        key: pref.key,
        type: 'library-recent',
        visible: pref.visible,
        libraryId,
        libraryName: libName.get(libraryId),
      };
    }
    return {
      key: pref.key,
      type: pref.key as HomeSectionType,
      visible: pref.visible,
    };
  }
}
