import { app, BrowserWindow, shell } from 'electron';
import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import electronUpdater from 'electron-updater';
import {
  UPDATE_IPC,
  type DesktopUpdateCapability,
  type DesktopUpdateInfo,
  type DesktopUpdateStatus,
} from '../shared/contract';
import { handle, none } from './ipc-handle';
import { appendLog, redactUrls } from './log-file';

const { autoUpdater } = electronUpdater;

// Public repo (no token); an unpackaged run can point at a fork or test repo.
const GITHUB_REPO = (!app.isPackaged && process.env.FLIKS_GITHUB_REPO) || 'fliks-app/fliks';
const RELEASES_URL = `https://github.com/${GITHUB_REPO}/releases`;

const INITIAL_CHECK_DELAY_MS = 10_000;
const PERIODIC_CHECK_MS = 6 * 60 * 60 * 1000;

/** Opt out of the update check entirely (no outbound api.github.com request),
 *  matching the backend's FLIKS_DISABLE_UPDATE_CHECK. */
function updateCheckDisabled(): boolean {
  const v = (process.env.FLIKS_DISABLE_UPDATE_CHECK ?? '').trim().toLowerCase();
  return v === '1' || v === 'true' || v === 'yes';
}

/** File logger for electron-updater. A packaged GUI app has no console, so the
 *  updater's own diagnostics (feed URL, resolved version, failure cause) would
 *  otherwise vanish — and a failed check is silent in the UI. Writes to the
 *  app's logs dir (e.g. %APPDATA%/Fliks/logs/updater.log on Windows). */
function fileUpdaterLogger(): {
  info: (m?: unknown) => void;
  warn: (m?: unknown) => void;
  error: (m?: unknown) => void;
  debug: (m?: unknown) => void;
} {
  const write = (level: string, m?: unknown): void => {
    try {
      const dir = app.getPath('logs');
      mkdirSync(dir, { recursive: true });
      appendFileSync(
        join(dir, 'updater.log'),
        `${new Date().toISOString()} [${level}] ${typeof m === 'string' ? m : JSON.stringify(m)}\n`,
      );
    } catch {
      // Logging must never break the updater.
    }
  };
  return {
    info: (m) => write('info', m),
    warn: (m) => write('warn', m),
    error: (m) => write('error', m),
    debug: (m) => write('debug', m),
  };
}

/** electron-builder's marker, absent outside a distro package. */
function packageType(): string {
  try {
    return readFileSync(join(process.resourcesPath, 'package-type'), 'utf8').trim();
  } catch {
    return '';
  }
}

type Updater = { check: () => Promise<unknown>; install: () => Promise<unknown> };

/** Windows installs come from Velopack; null when this build wasn't installed by it
 *  (win-unpacked run), which the UpdateManager constructor reports by throwing. */
function velopackUpdater(broadcast: (s: DesktopUpdateStatus) => void): Updater | null {
  if (process.platform !== 'win32' || !app.isPackaged) return null;
  const velopack = require('velopack') as typeof import('velopack');
  let manager: InstanceType<typeof velopack.UpdateManager>;
  try {
    manager = new velopack.UpdateManager(new velopack.GithubSource(`https://github.com/${GITHUB_REPO}`));
  } catch {
    return null;
  }

  let available: import('velopack').UpdateInfo | null = null;
  const fail = (e: unknown): void =>
    broadcast({ state: 'error', message: (e as Error)?.message ?? String(e) });
  const toInfo = (u: import('velopack').UpdateInfo): DesktopUpdateInfo => ({
    version: u.TargetFullRelease.Version,
    releaseName: null,
    releaseNotes: u.TargetFullRelease.NotesMarkdown || null,
    releaseDate: null,
    releaseUrl: `${RELEASES_URL}/tag/v${u.TargetFullRelease.Version}`,
  });

  const check = async (): Promise<void> => {
    broadcast({ state: 'checking' });
    try {
      available = await manager.checkForUpdatesAsync();
      broadcast(available ? { state: 'available', info: toInfo(available) } : { state: 'not-available' });
    } catch (e) {
      fail(e);
    }
  };
  const install = async (): Promise<void> => {
    try {
      if (!available) await check();
      if (!available) return;
      // Velopack reports a delta update as a fixed 70% while Update.exe rebuilds the full package.
      const measured = available.DeltasToTarget.length === 0;
      broadcast({ state: 'downloading', percent: measured ? 0 : null });
      await manager.downloadUpdateAsync(
        available,
        measured ? (percent) => broadcast({ state: 'downloading', percent: Math.round(percent) }) : undefined,
      );
      broadcast({ state: 'downloaded', info: toInfo(available) });
      // Velopack swaps the files once this process has exited, then relaunches.
      manager.waitExitThenApplyUpdate(available, false, true);
      app.quit();
    } catch (e) {
      fail(e);
    }
  };
  return { check, install };
}

/** An AppImage self-replaces; an rpm or pacman package is reinstalled through the package manager
 *  under pkexec. A .deb is updated by apt, whose signed source the package installs. */
function canSelfInstall(): boolean {
  if (!app.isPackaged) return false;
  if (process.platform === 'win32') return velopack !== null;
  if (process.platform !== 'linux') return true;
  return !!process.env.APPIMAGE || ['rpm', 'pacman'].includes(packageType());
}

function capability(): DesktopUpdateCapability {
  return {
    canInstall: canSelfInstall(),
    storeManaged: !!process.mas,
    currentVersion: app.getVersion(),
    releasesUrl: RELEASES_URL,
  };
}

/** Release notes can be a string or an array of {version, note} blocks. */
function normalizeNotes(notes: unknown): string | null {
  if (!notes) return null;
  if (typeof notes === 'string') return notes;
  if (Array.isArray(notes)) {
    return notes
      .map((n) => (n && typeof n === 'object' && 'note' in n ? String((n as { note: unknown }).note ?? '') : ''))
      .filter(Boolean)
      .join('\n\n');
  }
  return null;
}

let velopack: Updater | null = null;

/** Wires the in-app updater: renderer-invokable channels + status broadcasts.
 *  Windows installs use Velopack, other installable builds electron-updater
 *  (autoDownload off); dev runs do a GitHub release lookup to surface
 *  availability + a download link. */
export function setupUpdater(): void {
  const broadcast = (status: DesktopUpdateStatus): void => {
    for (const win of BrowserWindow.getAllWindows()) {
      if (!win.isDestroyed()) win.webContents.send(UPDATE_IPC.status, status);
    }
  };
  velopack = velopackUpdater(broadcast);
  const installable = canSelfInstall();

  handle(UPDATE_IPC.getCapability, none, () => capability());
  handle(UPDATE_IPC.openReleases, none, () => shell.openExternal(RELEASES_URL));

  // Opted out, a snap (snapd refreshes it) or a Mac App Store build: register no-op channels (so renderer calls
  // resolve) and never contact GitHub. The check reports "up to date", so no update button shows.
  if (updateCheckDisabled() || process.env.SNAP || process.mas) {
    handle(UPDATE_IPC.check, none, () => broadcast({ state: 'not-available' }));
    handle(UPDATE_IPC.install, none, () => shell.openExternal(RELEASES_URL));
    return;
  }

  if (velopack) {
    handle(UPDATE_IPC.check, none, velopack.check);
    handle(UPDATE_IPC.install, none, velopack.install);
  } else if (installable) {
    autoUpdater.logger = fileUpdaterLogger();
    autoUpdater.autoDownload = false;
    autoUpdater.autoInstallOnAppQuit = true;
    // Avoid lzma-native (not bundled); full-file downloads are fine here.
    autoUpdater.disableDifferentialDownload = true;

    const toInfo = (u: electronUpdater.UpdateInfo): DesktopUpdateInfo => ({
      version: u.version,
      releaseName: u.releaseName ?? null,
      releaseNotes: normalizeNotes(u.releaseNotes),
      releaseDate: u.releaseDate ?? null,
      releaseUrl: `${RELEASES_URL}/tag/v${u.version}`,
    });

    autoUpdater.on('checking-for-update', () => broadcast({ state: 'checking' }));
    autoUpdater.on('update-available', (u) => broadcast({ state: 'available', info: toInfo(u) }));
    autoUpdater.on('update-not-available', () => broadcast({ state: 'not-available' }));
    autoUpdater.on('download-progress', (p) =>
      broadcast({ state: 'downloading', percent: Math.round(p.percent) }),
    );
    autoUpdater.on('update-downloaded', (u) => {
      broadcast({ state: 'downloaded', info: toInfo(u) });
      // Quit and apply the update. autoInstallOnAppQuit also covers a normal quit.
      autoUpdater.quitAndInstall();
    });
    autoUpdater.on('error', (e) =>
      broadcast({ state: 'error', message: e?.message ?? String(e) }),
    );

    handle(UPDATE_IPC.check, none, () =>
      autoUpdater.checkForUpdates().catch((e) => {
        broadcast({ state: 'error', message: (e as Error)?.message ?? String(e) });
      }),
    );
    handle(UPDATE_IPC.install, none, () =>
      autoUpdater.downloadUpdate().catch((e) => {
        broadcast({ state: 'error', message: (e as Error)?.message ?? String(e) });
      }),
    );
  } else {
    // Dev runs: detect-only via the public GitHub release, install = open page.
    handle(UPDATE_IPC.check, none, () => githubFallbackCheck(broadcast));
    handle(UPDATE_IPC.install, none, () => shell.openExternal(RELEASES_URL));
  }

  // Kick an initial check shortly after launch, then on a long interval.
  const check = (): void => {
    const fn = velopack
      ? velopack.check
      : installable
        ? () => autoUpdater.checkForUpdates()
        : () => githubFallbackCheck(broadcast);
    Promise.resolve(fn()).catch((e) => {
      console.warn('[updater] check failed', (e as Error)?.message ?? e);
      appendLog(redactUrls(`[updater] check failed: ${(e as Error)?.message ?? e}`));
    });
  };
  setTimeout(check, INITIAL_CHECK_DELAY_MS);
  setInterval(check, PERIODIC_CHECK_MS);
}

function parseVersion(raw: string | null | undefined): number[] | null {
  if (!raw) return null;
  const core = raw.trim().replace(/^v/i, '').split(/[-+]/)[0];
  const parts = core.split('.').map((p) => Number.parseInt(p, 10));
  if (parts.length === 0 || parts.some((n) => Number.isNaN(n))) return null;
  return parts;
}

function isNewer(latest: string | null, current: string): boolean {
  const a = parseVersion(latest);
  const b = parseVersion(current);
  if (!a || !b) return false;
  const len = Math.max(a.length, b.length);
  for (let i = 0; i < len; i++) {
    const l = a[i] ?? 0;
    const c = b[i] ?? 0;
    if (l > c) return true;
    if (l < c) return false;
  }
  return !isPreRelease(latest) && isPreRelease(current);
}

function isPreRelease(v: string | null): boolean {
  return (v ?? '').split('+')[0].includes('-');
}

/** Detect-only update check for builds electron-updater can't self-install. */
async function githubFallbackCheck(
  broadcast: (s: DesktopUpdateStatus) => void,
): Promise<void> {
  broadcast({ state: 'checking' });
  const controller = new AbortController();
  // Generous ceiling for a cold TLS handshake to api.github.com (the check is
  // async + retried on the periodic timer, so a long timeout is harmless).
  const timer = setTimeout(() => controller.abort(), 15000);
  try {
    const res = await fetch(
      `https://api.github.com/repos/${GITHUB_REPO}/releases/latest`,
      {
        headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'fliks-desktop' },
        signal: controller.signal,
      },
    );
    if (!res.ok) {
      broadcast({ state: 'not-available' });
      return;
    }
    const release = (await res.json()) as {
      tag_name?: string;
      name?: string;
      html_url?: string;
      body?: string;
      published_at?: string;
      assets?: { name: string; browser_download_url: string }[];
    };
    const latest = release.tag_name ?? release.name ?? null;
    if (isNewer(latest, app.getVersion())) {
      const notesUrl = release.assets?.find((a) => a.name === 'desktop-release-notes.md')?.browser_download_url;
      const notes = notesUrl
        ? await fetch(notesUrl, { signal: controller.signal }).then((r) => (r.ok ? r.text() : null)).catch(() => null)
        : null;
      broadcast({
        state: 'available',
        info: {
          version: (latest ?? '').replace(/^v/i, ''),
          releaseName: release.name ?? null,
          releaseNotes: notes ?? release.body ?? null,
          releaseDate: release.published_at ?? null,
          releaseUrl: release.html_url ?? RELEASES_URL,
        },
      });
    } else {
      broadcast({ state: 'not-available' });
    }
  } catch (e) {
    broadcast({ state: 'error', message: (e as Error)?.message ?? String(e) });
  } finally {
    clearTimeout(timer);
  }
}
