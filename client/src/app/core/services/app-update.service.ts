import { Injectable, computed, effect, inject, signal } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { Capacitor } from '@capacitor/core';
import { firstValueFrom } from 'rxjs';
import { DeviceService } from './device.service';
import { AuthService } from './auth.service';
import { ServerVersionService } from './server-version.service';
import { compareVersions } from '../utils/semver';
import { whenIdle } from '../utils/when-idle';
import { environment } from '../../../environments/environment';
import { appUpdaterOrNull } from '../plugins/app-updater.plugin';
import { pickApkRelease, type ApkRelease, type GithubRelease } from '../utils/apk-release';
import {
  desktopUpdaterOrNull,
  type DesktopUpdateStatus,
} from '../plugins/desktop-updater.bridge';

/** `desktop` = the Electron app updates itself; `android` = the sideload APK
 *  updates itself from the GitHub release; `server` = the connected server is
 *  behind the latest release (admin-only, informational); `none`. */
export type UpdateMode = 'desktop' | 'android' | 'server' | 'none';

const RELEASES_REPO = 'fliks-app/fliks';

export type UpdateState =
  | 'idle'
  | 'checking'
  | 'available'
  | 'not-available'
  | 'downloading'
  | 'downloaded'
  | 'error';

export interface UpdateInfoView {
  version: string;
  releaseNotes: string | null;
  releaseUrl: string | null;
  releaseDate: string | null;
}

const HIDE_UNTIL_KEY = 'fliks.updateHiddenForServer';
const NEVER_AHEAD_KEY = 'fliks.updateNeverAheadOfServer';

function readPref(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writePref(key: string, value: string | null): void {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* storage unavailable: the preference lasts for this session only */
  }
}

interface ServerUpdateStatus {
  currentVersion: string;
  latestVersion: string | null;
  updateAvailable: boolean;
  releaseUrl: string | null;
  releaseNotes: string | null;
  publishedAt: string | null;
}

/** Drives the topbar update button + changelog modal: wraps the Electron
 *  updater on desktop, or the admin-only server-version check on web/mobile. */
@Injectable({ providedIn: 'root' })
export class AppUpdateService {
  private readonly device = inject(DeviceService);
  private readonly auth = inject(AuthService);
  private readonly http = inject(HttpClient);
  private readonly serverVersionService = inject(ServerVersionService);

  private readonly desktop = desktopUpdaterOrNull();
  private readonly android = appUpdaterOrNull();
  private readonly androidSelfUpdate = signal(false);
  private apk: ApkRelease | null = null;

  readonly mode = computed<UpdateMode>(() => {
    if (this.device.isDesktopNative() && this.desktop) return this.storeManaged() ? 'none' : 'desktop';
    if (this.androidSelfUpdate()) return 'android';
    // Native apps (iOS/Android/TV) update through their store — no in-app
    // update path, so the topbar update check doesn't apply there.
    if (Capacitor.isNativePlatform()) return 'none';
    if (this.auth.canAccessSettings()) return 'server';
    return 'none';
  });

  readonly state = signal<UpdateState>('idle');
  readonly info = signal<UpdateInfoView | null>(null);
  /** Download percent, null while the desktop app can't measure the update. */
  readonly progress = signal<number | null>(0);
  /** False for .deb / dev (→ download link) and always false in server mode. */
  readonly canInstall = signal(false);
  /** The Mac App Store updates the app: no in-app update flow, no release link. */
  private readonly storeManaged = signal(false);
  readonly currentVersion = signal<string | null>(null);
  readonly releasesUrl = signal<string | null>(null);
  readonly errorMessage = signal<string | null>(null);

  /** Version of the connected server. */
  readonly serverVersion = this.serverVersionService.version;
  /** The update installs from inside the app; otherwise it opens the release page. */
  readonly installsInApp = computed(
    () => this.mode() === 'android' || (this.mode() === 'desktop' && this.canInstall()),
  );
  /** The desktop update would run a client newer than its server. */
  readonly aheadOfServer = computed(() => {
    const next = this.info()?.version;
    const server = this.serverVersion();
    return this.mode() === 'desktop' && !!next && !!server && compareVersions(next, server) > 0;
  });
  /** Server version the user hid the topbar button for. */
  readonly hiddenForServer = signal(readPref(HIDE_UNTIL_KEY));
  readonly neverAheadOfServer = signal(readPref(NEVER_AHEAD_KEY) === 'true');

  private readonly hiddenAhead = computed(
    () =>
      this.aheadOfServer() &&
      (this.neverAheadOfServer() || this.hiddenForServer() === this.serverVersion()),
  );

  /** Gate for showing the topbar update button. */
  readonly available = computed(
    () =>
      (this.state() === 'available' || this.state() === 'downloaded') && !this.hiddenAhead(),
  );

  private serverChecked = false;

  constructor() {
    if (this.desktop) this.wireDesktop();
    void this.android
      ?.getCapability()
      .then((cap) => this.androidSelfUpdate.set(cap.selfUpdate))
      .catch(() => undefined);

    // Server-mode check fires once the user is known to be an admin.
    effect(() => {
      if (this.mode() === 'android' && !this.serverChecked) {
        this.serverChecked = true;
        whenIdle(() => void this.checkAndroid());
      }
      if (this.mode() === 'server' && !this.serverChecked) {
        this.serverChecked = true;
        whenIdle(() => void this.checkServer());
      }
    });
  }

  /** Hide the topbar button until the server moves off its current version. */
  hideUntilServerUpdates(): void {
    const v = this.serverVersion();
    this.hiddenForServer.set(v);
    writePref(HIDE_UNTIL_KEY, v);
  }

  setNeverAheadOfServer(on: boolean): void {
    this.neverAheadOfServer.set(on);
    writePref(NEVER_AHEAD_KEY, on ? 'true' : null);
  }

  /** Trigger a fresh check (used by a manual "check for updates" action). */
  async check(): Promise<void> {
    if (this.mode() === 'desktop') {
      if (this.auth.user()) void this.serverVersionService.refresh();
      await this.desktop?.check();
    } else if (this.mode() === 'android') {
      this.serverChecked = true;
      await this.checkAndroid();
    } else if (this.mode() === 'server') {
      this.serverChecked = true;
      await this.checkServer();
    }
  }

  /** Desktop+installable → download & relaunch; Android → download & hand to the installer; otherwise open the release. */
  async install(): Promise<void> {
    if (this.mode() === 'android') {
      await this.installAndroid();
      return;
    }
    if (this.mode() === 'desktop' && this.desktop) {
      if (this.canInstall()) {
        await this.desktop.install();
      } else {
        await this.desktop.openReleases();
      }
      return;
    }
    const url = this.info()?.releaseUrl ?? this.releasesUrl();
    if (url) window.open(url, '_blank', 'noopener');
  }

  private wireDesktop(): void {
    const updater = this.desktop!;
    void updater
      .getCapability()
      .then((cap) => {
        this.storeManaged.set(cap.storeManaged);
        this.canInstall.set(cap.canInstall);
        this.currentVersion.set(cap.currentVersion);
        this.releasesUrl.set(cap.releasesUrl);
      })
      .catch(() => undefined);

    updater.onStatus((status) => this.applyDesktopStatus(status));
    void updater.check().catch(() => undefined);
  }

  private applyDesktopStatus(status: DesktopUpdateStatus): void {
    this.state.set(status.state);
    switch (status.state) {
      case 'available':
      case 'downloaded':
        this.info.set({
          version: status.info.version,
          releaseNotes: status.info.releaseNotes,
          releaseUrl: status.info.releaseUrl,
          releaseDate: status.info.releaseDate,
        });
        this.errorMessage.set(null);
        break;
      case 'downloading':
        this.progress.set(status.percent);
        break;
      case 'error':
        this.errorMessage.set(status.message);
        break;
    }
  }

  private async checkServer(): Promise<void> {
    this.state.set('checking');
    try {
      const status = await firstValueFrom(
        this.http.get<ServerUpdateStatus>('/api/system/update'),
      );
      this.currentVersion.set(status.currentVersion);
      this.releasesUrl.set(status.releaseUrl);
      if (status.updateAvailable && status.latestVersion) {
        this.info.set({
          version: status.latestVersion.replace(/^v/i, ''),
          releaseNotes: status.releaseNotes,
          releaseUrl: status.releaseUrl,
          releaseDate: status.publishedAt,
        });
        this.state.set('available');
      } else {
        this.state.set('not-available');
      }
    } catch {
      // A failed check is silent — no button, no toast.
      this.state.set('error');
    }
  }

  private async checkAndroid(): Promise<void> {
    if (this.androidBusy()) return;
    this.state.set('checking');
    this.currentVersion.set(environment.version);
    this.releasesUrl.set(`https://github.com/${RELEASES_REPO}/releases`);
    try {
      const res = await fetch(`https://api.github.com/repos/${RELEASES_REPO}/releases?per_page=10`, {
        headers: { Accept: 'application/vnd.github+json' },
      });
      if (!res.ok) throw new Error(`GitHub answered ${res.status}`);
      this.apk = pickApkRelease((await res.json()) as GithubRelease[], environment.version);
      if (!this.apk) {
        this.state.set('not-available');
        return;
      }
      const notesUrl = this.apk.notesUrl;
      const notes = notesUrl ? await this.android?.fetchText({ url: notesUrl }).then((r) => r.text).catch(() => null) : null;
      this.info.set({
        version: this.apk.version,
        releaseNotes: notes ?? this.apk.notes,
        releaseUrl: this.apk.url,
        releaseDate: this.apk.date,
      });
      this.errorMessage.set(null);
      this.state.set('available');
    } catch (e) {
      this.errorMessage.set(e instanceof Error ? e.message : String(e));
      this.state.set('error');
    }
  }

  /** A download is under way: a re-check or a second install would race its file. */
  private androidBusy(): boolean {
    return this.state() === 'downloading' || this.state() === 'downloaded';
  }

  private async installAndroid(): Promise<void> {
    const apk = this.apk;
    if (!apk || !this.android || this.androidBusy()) return;
    this.errorMessage.set(null);
    this.progress.set(0);
    this.state.set('downloading');
    const listener = await this.android.addListener('progress', ({ bytes, total }) =>
      this.progress.set(total > 0 ? Math.round((100 * bytes) / total) : null),
    );
    try {
      await this.android.download({ url: apk.apkUrl });
      this.state.set('downloaded');
      await this.android.install();
      this.state.set('available');
    } catch (e) {
      // Back to `available`, not `error`: the update stays offered and can be retried.
      this.errorMessage.set(e instanceof Error ? e.message : String(e));
      this.state.set('available');
    } finally {
      await listener.remove();
    }
  }
}
