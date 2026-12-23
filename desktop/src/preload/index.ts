import { contextBridge, ipcRenderer } from 'electron';
import {
  IPC,
  UPDATE_IPC,
  DOWNLOAD_IPC,
  CAST_IPC,
  NOTIFY_IPC,
  MENU_IPC,
  type DesktopNotificationClick,
  type DesktopDownloadRequest,
  type DesktopDownloadStatus,
  type DesktopEvent,
  type DesktopLoadOptions,
  type DesktopMediaMetadata,
  type DesktopMuteRange,
  type DesktopSubtitleStyle,
  type DesktopUpdateStatus,
  type FliksDesktopApi,
  type FliksDownloaderApi,
  type DesktopCastEvent,
  type DesktopCastTextTrackStyle,
  type DesktopCastLoadOptions,
  type FliksCastApi,
  type FliksUpdaterApi,
} from '../shared/contract';

// Exposes the native player surface on `window.fliksDesktop`. The Angular-side
// DesktopEngine consumes this exactly as NativeEngine consumes the Capacitor
// NativePlayer plugin.
const api: FliksDesktopApi = {
  runtime: 'electron',
  load: (opts: DesktopLoadOptions) => ipcRenderer.invoke(IPC.load, opts),
  play: () => ipcRenderer.invoke(IPC.play),
  pause: () => ipcRenderer.invoke(IPC.pause),
  seek: (position: number) => ipcRenderer.invoke(IPC.seek, position),
  stop: () => ipcRenderer.invoke(IPC.stop),
  setPlaybackRate: (rate: number) => ipcRenderer.invoke(IPC.setPlaybackRate, rate),
  setVolume: (volume: number) => ipcRenderer.invoke(IPC.setVolume, volume),
  setMuted: (muted: boolean) => ipcRenderer.invoke(IPC.setMuted, muted),
  setMuteRanges: (ranges: DesktopMuteRange[]) => ipcRenderer.invoke(IPC.setMuteRanges, ranges),
  setFullscreen: (enabled: boolean) => ipcRenderer.invoke(IPC.setFullscreen, enabled),
  isFullscreen: () => ipcRenderer.invoke(IPC.isFullscreen),
  setMediaSession: (meta: DesktopMediaMetadata | null) => ipcRenderer.invoke(IPC.setMediaSession, meta),
  getPosition: () => ipcRenderer.invoke(IPC.getPosition),
  getQoe: () => ipcRenderer.invoke(IPC.getQoe),
  getAudioTracks: () => ipcRenderer.invoke(IPC.getAudioTracks),
  selectAudioTrack: (id: string) => ipcRenderer.invoke(IPC.selectAudioTrack, id),
  getSubtitleTracks: () => ipcRenderer.invoke(IPC.getSubtitleTracks),
  selectSubtitleTrack: (id: string | null, keepAssStyle?: boolean) =>
    ipcRenderer.invoke(IPC.selectSubtitleTrack, id, keepAssStyle),
  subAdd: (url: string, label: string, language: string) =>
    ipcRenderer.invoke(IPC.subAdd, url, label, language),
  setSubtitleStyle: (style: DesktopSubtitleStyle) =>
    ipcRenderer.invoke(IPC.setSubtitleStyle, style),
  setFillScreen: (fill: boolean) => ipcRenderer.invoke(IPC.setFillScreen, fill),
  setCursorVisible: (visible: boolean) => ipcRenderer.invoke(IPC.setCursorVisible, visible),
  getSystemInfo: () => ipcRenderer.invoke(IPC.getSystemInfo),
  openCalendarEvent: (ics: string, fileName: string) => ipcRenderer.invoke(IPC.openCalendarEvent, ics, fileName),
  getPlayerCapabilities: () => ipcRenderer.invoke(IPC.getPlayerCapabilities),
  setServerUrl: (url: string) => ipcRenderer.invoke(IPC.setServerUrl, url),
  oidcListen: (pages) => ipcRenderer.invoke(IPC.oidcListen, pages),
  oidcWait: (id, state) => ipcRenderer.invoke(IPC.oidcWait, id, state),
  oidcCancel: (id) => ipcRenderer.invoke(IPC.oidcCancel, id),
  on: (handler: (event: DesktopEvent) => void) => {
    const listener = (_e: unknown, event: DesktopEvent) => handler(event);
    ipcRenderer.on(IPC.event, listener);
    return () => ipcRenderer.removeListener(IPC.event, listener);
  },
  notify: (n) => ipcRenderer.invoke(NOTIFY_IPC.show, n),
  onNotificationClick: (handler) => {
    const listener = (_e: unknown, click: DesktopNotificationClick) => handler(click);
    ipcRenderer.on(NOTIFY_IPC.click, listener);
    return () => ipcRenderer.removeListener(NOTIFY_IPC.click, listener);
  },
  setBadge: (count) => ipcRenderer.invoke(NOTIFY_IPC.setBadge, count),
  getNotifyPrefs: () => ipcRenderer.invoke(NOTIFY_IPC.getPrefs),
  setNotifyPrefs: (patch) => ipcRenderer.invoke(NOTIFY_IPC.setPrefs, patch),
  setNotifyLabels: (labels) => ipcRenderer.invoke(NOTIFY_IPC.setLabels, labels),
  setDownloads: (downloads) => ipcRenderer.invoke(NOTIFY_IPC.setDownloads, downloads),
  onDownloadsToggle: (handler) => {
    const listener = (_e: unknown, action: 'pause' | 'resume') => handler(action);
    ipcRenderer.on(NOTIFY_IPC.downloadsToggle, listener);
    return () => ipcRenderer.removeListener(NOTIFY_IPC.downloadsToggle, listener);
  },
  setMenuLabels: (labels) => ipcRenderer.invoke(MENU_IPC.setLabels, labels),
  getNotifyStatus: () => ipcRenderer.invoke(NOTIFY_IPC.getStatus),
  openNotifySettings: () => ipcRenderer.invoke(NOTIFY_IPC.openSettings),
  windowActive: () => ipcRenderer.invoke(NOTIFY_IPC.windowActive),
  onWindowActive: (handler) => {
    const listener = (_e: unknown, active: boolean) => handler(active);
    ipcRenderer.on(NOTIFY_IPC.active, listener);
    return () => ipcRenderer.removeListener(NOTIFY_IPC.active, listener);
  },
};

contextBridge.exposeInMainWorld('fliksDesktop', api);

// Exposes the in-app updater on `window.fliksUpdater`, consumed by the Angular
// AppUpdateService to drive the update button + changelog modal.
const updater: FliksUpdaterApi = {
  getCapability: () => ipcRenderer.invoke(UPDATE_IPC.getCapability),
  check: () => ipcRenderer.invoke(UPDATE_IPC.check),
  install: () => ipcRenderer.invoke(UPDATE_IPC.install),
  openReleases: () => ipcRenderer.invoke(UPDATE_IPC.openReleases),
  onStatus: (handler: (status: DesktopUpdateStatus) => void) => {
    const listener = (_e: unknown, status: DesktopUpdateStatus) => handler(status);
    ipcRenderer.on(UPDATE_IPC.status, listener);
    return () => ipcRenderer.removeListener(UPDATE_IPC.status, listener);
  },
};

contextBridge.exposeInMainWorld('fliksUpdater', updater);

// Exposes offline downloads on `window.fliksDownloader`, consumed by the Angular
// DownloadManager/OfflineStorage services on the desktop path.
const downloader: FliksDownloaderApi = {
  start: (req: DesktopDownloadRequest) => ipcRenderer.invoke(DOWNLOAD_IPC.start, req),
  pause: (id: string) => ipcRenderer.invoke(DOWNLOAD_IPC.pause, id),
  cancel: (id: string) => ipcRenderer.invoke(DOWNLOAD_IPC.cancel, id),
  remove: (id: string) => ipcRenderer.invoke(DOWNLOAD_IPC.remove, id),
  list: () => ipcRenderer.invoke(DOWNLOAD_IPC.list),
  getLocalUrl: (id: string) => ipcRenderer.invoke(DOWNLOAD_IPC.getLocalUrl, id),
  getPartialCopy: (id: string) => ipcRenderer.invoke(DOWNLOAD_IPC.getPartialCopy, id),
  saveFile: (key: string, url: string) => ipcRenderer.invoke(DOWNLOAD_IPC.saveFile, key, url),
  fileUrl: (key: string) => ipcRenderer.invoke(DOWNLOAD_IPC.fileUrl, key),
  filePlayerUrl: (key: string) => ipcRenderer.invoke(DOWNLOAD_IPC.filePlayerUrl, key),
  deleteFile: (key: string) => ipcRenderer.invoke(DOWNLOAD_IPC.deleteFile, key),
  freeSpace: () => ipcRenderer.invoke(DOWNLOAD_IPC.freeSpace),
  onStatus: (handler: (status: DesktopDownloadStatus) => void) => {
    const listener = (_e: unknown, status: DesktopDownloadStatus) => handler(status);
    ipcRenderer.on(DOWNLOAD_IPC.status, listener);
    return () => ipcRenderer.removeListener(DOWNLOAD_IPC.status, listener);
  },
};

contextBridge.exposeInMainWorld('fliksDownloader', downloader);

// Exposes the Chromecast sender on `window.fliksCast`. The Angular CastService
// consumes this exactly as it consumes the Capacitor NativeCast plugin: it
// re-dispatches each forwarded event as the window CustomEvent the plugin
// emits. contextIsolation keeps preload-world objects out of the page, so the
// events travel through contextBridge rather than a window dispatch here.
const cast: FliksCastApi = {
  initialize: (opts: { appId: string }) => ipcRenderer.invoke(CAST_IPC.initialize, opts.appId),
  isConnected: () => ipcRenderer.invoke(CAST_IPC.isConnected),
  setResumeState: (opts: { state: unknown }) => ipcRenderer.invoke(CAST_IPC.setResumeState, opts.state),
  requestSession: () => ipcRenderer.invoke(CAST_IPC.requestSession),
  getCastDevices: async () => ({ devices: await ipcRenderer.invoke(CAST_IPC.getDevices) }),
  selectCastDevice: (opts: { id: string }) => ipcRenderer.invoke(CAST_IPC.selectDevice, opts.id),
  loadMedia: (opts: DesktopCastLoadOptions) => ipcRenderer.invoke(CAST_IPC.load, opts),
  play: () => ipcRenderer.invoke(CAST_IPC.play),
  pause: () => ipcRenderer.invoke(CAST_IPC.pause),
  seek: (opts: { time: number }) => ipcRenderer.invoke(CAST_IPC.seek, opts.time),
  stop: () => ipcRenderer.invoke(CAST_IPC.stop),
  disconnect: () => ipcRenderer.invoke(CAST_IPC.disconnect),
  setVolume: (opts: { level: number }) => ipcRenderer.invoke(CAST_IPC.setVolume, opts.level),
  setMuted: (opts: { muted: boolean }) => ipcRenderer.invoke(CAST_IPC.setMuted, opts.muted),
  sendMessage: (opts: { namespace: string; message: string }) =>
    ipcRenderer.invoke(CAST_IPC.sendMessage, opts.namespace, opts.message),
  setActiveSubtitle: (opts: { trackId: number }) =>
    ipcRenderer.invoke(CAST_IPC.setActiveSubtitle, opts.trackId),
  setActiveAudioLanguage: (opts: { language: string; name: string }) =>
    ipcRenderer.invoke(CAST_IPC.setActiveAudioLanguage, opts.language, opts.name),
  setTextTrackStyle: (opts: { castTextTrackStyle: DesktopCastTextTrackStyle }) =>
    ipcRenderer.invoke(CAST_IPC.setTextTrackStyle, opts.castTextTrackStyle),
  on: (handler: (event: DesktopCastEvent) => void) => {
    const listener = (_e: unknown, event: DesktopCastEvent) => handler(event);
    ipcRenderer.on(CAST_IPC.event, listener);
    return () => ipcRenderer.removeListener(CAST_IPC.event, listener);
  },
};

contextBridge.exposeInMainWorld('fliksCast', cast);
