import { isQuitting } from '../quitting.ts';
import { app, Menu, nativeImage, net, Notification, Tray } from 'electron';
import { fliksClientHeader } from '../client-header.ts';
import { handle, none } from '../ipc-handle.ts';
import { appendLog } from '../log-file.ts';
import { winAddon } from '../smtc-win.ts';
import { NOTIFY_IPC } from '../../shared/contract.ts';
import type { DesktopDownloads, DesktopNotification, DesktopNotificationAction, DesktopNotifyLabels, DesktopNotifyPrefs } from '../../shared/contract.ts';
import { setStartAtLogin, startedAtLogin } from './autostart.ts';
import { saneSize, readCapped } from './image.ts';
import { hasStatusNotifierHost } from './status-notifier.ts';
import { loadLabels, loadPrefs, saveLabels, savePrefs } from './prefs.ts';
import { macNotificationsAllowed, notifyStatus, openNotifySettings } from './status.ts';
import { parseBadge, parseDownloads, parseLabels, parseNotification, parsePrefsPatch } from './validate.ts';

/** What the notifier needs from the platform's window code; handed over once the window exists. */
export interface NotifyHost {
  show(): void;
  hide(): void;
  /** Windows: the taskbar overlay; null clears it. */
  setOverlay?(icon: Electron.NativeImage | null, description: string): void;
  /** The taskbar or dock bar; a negative value removes it. */
  setProgress?(value: number, mode: 'normal' | 'paused'): void;
  sendToPage(channel: string, payload: unknown): void;
}

const IMAGE_TIMEOUT_MS = 4000;
const MAX_LIVE = 50;

/** A public route: no cookies, no redirect. A failure to fetch is a notification without a picture. */
async function fetchImage(path: string, serverUrl: string): Promise<Electron.NativeImage | undefined> {
  try {
    const res = await net.fetch(new URL(path, serverUrl).href, {
      credentials: 'omit',
      redirect: 'error',
      headers: fliksClientHeader(),
      signal: AbortSignal.timeout(IMAGE_TIMEOUT_MS),
    });
    const buf = await readCapped(res);
    const img = buf && nativeImage.createFromBuffer(buf);
    return img && !img.isEmpty() && saneSize(img.getSize()) ? img : undefined;
  } catch {
    return undefined;
  }
}

/** A red dot for the Windows taskbar overlay (BGRA). */
function dotIcon(): Electron.NativeImage {
  const size = 16;
  const buf = Buffer.alloc(size * size * 4);
  const c = (size - 1) / 2;
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++)
      if ((x - c) ** 2 + (y - c) ** 2 <= (size / 2 - 1) ** 2) buf.set([60, 60, 224, 255], (y * size + x) * 4);
  return nativeImage.createFromBitmap(buf, { width: size, height: size });
}

/** Shown until the page has sent its translated labels. */
const FALLBACK_LABELS: DesktopNotifyLabels = { open: 'Fliks', quit: 'Quit', notifications: 'Notifications' };

export class Notifier {
  private host: NotifyHost | null = null;
  private prefs = loadPrefs();
  private labels = loadLabels() ?? FALLBACK_LABELS;
  private tray: Tray | null = null;
  private menuOpen = false;
  private active = true;
  private downloads: DesktopDownloads = { progress: null, paused: false, tooltip: '' };
  private readonly live = new Map<string, Electron.Notification>();
  private readonly shown = new Set<Electron.Notification>();

  private readonly trayIcon: string | undefined;
  private readonly hasTrayHost: () => Promise<boolean>;

  constructor(trayIcon: string | undefined, hasTrayHost: () => Promise<boolean> = hasStatusNotifierHost) {
    this.trayIcon = trayIcon;
    this.hasTrayHost = hasTrayHost;
    app.on('activate', () => this.show());
    app.on('second-instance', () => this.show());
    handle(NOTIFY_IPC.show, (a): [DesktopNotification] => [parseNotification(a[0])], (n) => this.notify(n));
    handle(NOTIFY_IPC.setBadge, (a): [number] => [parseBadge(a[0])], (count) => this.setBadge(count));
    handle(NOTIFY_IPC.getPrefs, none, () => this.prefs);
    handle(NOTIFY_IPC.setPrefs, (a): [Partial<DesktopNotifyPrefs>] => [parsePrefsPatch(a[0])], (patch) => this.setPrefs(patch));
    handle(NOTIFY_IPC.setLabels, (a): [DesktopNotifyLabels] => [parseLabels(a[0])], (l) => this.setLabels(l));
    handle(NOTIFY_IPC.windowActive, none, () => this.active);
    handle(NOTIFY_IPC.getStatus, none, () => notifyStatus());
    handle(NOTIFY_IPC.openSettings, none, () => openNotifySettings());
    handle(NOTIFY_IPC.setDownloads, (a): [DesktopDownloads] => [parseDownloads(a[0])], (d) => this.setDownloads(d));
  }

  /** Closing the window hides it instead of quitting, but only with a tray to come back from. */
  hideOnClose(): boolean {
    return this.prefs.background && this.tray !== null && !isQuitting();
  }

  quitOnClose(): boolean {
    return this.prefs.quitOnClose === true;
  }

  /** The close button of a platform whose window the shell cannot veto itself. */
  requestClose(): void {
    if (this.hideOnClose()) this.host?.hide();
    else app.quit();
  }

  show(): void {
    this.host?.show();
  }

  async attach(host: NotifyHost): Promise<void> {
    this.host = host;
    await this.syncTray();
    if (this.prefs.background && !this.tray) await this.save({ background: false });
    if (this.prefs.startAtLogin) this.persistLogin(true);
    if (this.hideOnClose() && startedAtLogin()) host.hide();
  }

  setActive(active: boolean): void {
    if (active === this.active) return;
    this.active = active;
    this.host?.sendToPage(NOTIFY_IPC.active, active);
  }

  private save(patch: Partial<DesktopNotifyPrefs>): void {
    this.prefs = { ...this.prefs, ...patch };
    savePrefs(this.prefs);
  }

  private persistLogin(on: boolean): void {
    const actual = setStartAtLogin(on);
    if (actual !== on) {
      console.error('[notify] start at login did not stick');
      appendLog('[notify] start at login did not stick');
    }
    if (actual !== this.prefs.startAtLogin) this.save({ startAtLogin: actual });
  }

  private async setPrefs(patch: Partial<DesktopNotifyPrefs>): Promise<DesktopNotifyPrefs> {
    const { background, startAtLogin, quitOnClose, ...rest } = patch;
    this.save(rest);
    if (quitOnClose !== undefined && process.platform === 'darwin') this.save({ quitOnClose });
    if (background !== undefined) {
      this.save({ background });
      await this.syncTray();
      if (background && !this.tray) this.save({ background: false });
      if (!this.prefs.background) this.show();
    }
    if (startAtLogin !== undefined) this.persistLogin(startAtLogin);
    return this.prefs;
  }

  private setLabels(labels: DesktopNotifyLabels): void {
    this.labels = labels;
    saveLabels(labels);
    this.refreshMenu();
  }

  private setDownloads(downloads: DesktopDownloads): void {
    const before = this.downloads.toggle;
    this.downloads = downloads;
    const { progress, paused } = downloads;
    const hidden = progress === null || (paused && process.platform !== 'win32');
    this.host?.setProgress?.(hidden ? -1 : progress, paused ? 'paused' : 'normal');
    this.tray?.setToolTip(downloads.tooltip || app.getName());
    // Rebuilding closes an open menu on some desktops: only when its entry changes.
    if (before?.label !== downloads.toggle?.label) this.refreshMenu();
  }

  /** Windows builds its menu when it opens. */
  private refreshMenu(): void {
    if (process.platform !== 'win32') this.tray?.setContextMenu(Menu.buildFromTemplate(this.items()));
  }

  private items(): { label: string; click: () => void }[] {
    const { toggle } = this.downloads;
    return [
      { label: this.labels.open, click: () => this.show() },
      ...(toggle ? [{ label: toggle.label, click: () => this.host?.sendToPage(NOTIFY_IPC.downloadsToggle, toggle.action) }] : []),
      { label: this.labels.quit, click: () => app.quit() },
    ];
  }

  private async syncTray(): Promise<void> {
    if (!this.prefs.background) {
      this.tray?.destroy();
      this.tray = null;
      return;
    }
    if (this.tray || !this.trayIcon || !(await this.hasTrayHost())) return;
    const size = process.platform === 'darwin' ? 18 : 32;
    this.tray = new Tray(nativeImage.createFromPath(this.trayIcon).resize({ width: size, height: size }));
    this.tray.setToolTip(this.downloads.tooltip || app.getName());
    // Windows draws this menu in its own style, like the taskbar's; Electron's is drawn by Chromium.
    if (process.platform === 'win32') this.tray.on('right-click', () => void this.popupWinMenu());
    else this.tray.setContextMenu(Menu.buildFromTemplate(this.items()));
    this.tray.on('click', () => this.show());
  }

  private async popupWinMenu(): Promise<void> {
    if (this.menuOpen) return;
    this.menuOpen = true;
    try {
      const items = this.items();
      items[await winAddon().popupMenu(items.map((i) => i.label))]?.click();
    } finally {
      this.menuOpen = false;
    }
  }

  private async setBadge(count: number): Promise<void> {
    if (process.platform === 'win32') this.host?.setOverlay?.(count > 0 ? dotIcon() : null, this.labels.notifications);
    // On macOS a badge asks for the notification permission: only the user's own opt-in may prompt.
    else if (process.platform !== 'darwin' || (await macNotificationsAllowed())) app.setBadgeCount(count);
  }

  private async notify(n: DesktopNotification): Promise<void> {
    if (!Notification.isSupported()) return;
    const icon = n.image ? await fetchImage(n.image, n.serverUrl) : undefined;
    const notification = new Notification({
      title: n.title,
      body: n.body,
      ...(icon ? { icon } : {}),
      actions: n.actions.map((a) => ({ type: 'button' as const, text: a.title })),
    });
    const click = (action?: DesktopNotificationAction) => {
      this.show();
      this.host?.sendToPage(NOTIFY_IPC.click, { url: n.url, serverUrl: n.serverUrl, user: n.user, ...(action ? { action } : {}) });
    };
    notification.on('click', () => click());
    notification.on('action', (_e, index) => click(n.actions[index]));
    const done = () => {
      this.shown.delete(notification);
      if (n.tag && this.live.get(n.tag) === notification) this.live.delete(n.tag);
    };
    notification.on('close', done);
    notification.on('failed', done);
    if (n.tag) this.live.get(n.tag)?.close();
    if (n.tag) this.live.set(n.tag, notification);
    // A platform that never reports the close would grow this set: the oldest are let go.
    if (this.shown.size >= MAX_LIVE) this.shown.delete(this.shown.values().next().value!);
    this.shown.add(notification);
    notification.show();
  }
}
