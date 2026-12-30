import { app, BrowserWindow, Menu, session, shell } from 'electron';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { registerAppSchemePrivileged, registerAppProtocol, fromAppPage, APP_URL, APP_SCHEME } from './protocol';
import { installCorsBypass } from './cors';
import { appendLog, echoRendererConsole, redactQuery, redactUrls } from './log-file';
import { setupUpdater } from './updater';
import { localFilePath, registerDownloadIpc } from './download';
import { registerCastIpc } from './cast';
import { oidcCancel, oidcListen, oidcWait, type OidcPage, type OidcPages } from './oidc-loopback';
import { IPC, MENU_IPC, type DesktopEvent, type DesktopMediaMetadata } from '../shared/contract';
import { LinuxCompositor, type CompositorAddon } from './mpv/linux-compositor';
import { LibmpvAddonPlayer } from './mpv/libmpv-addon-player';
import { PlayerHost } from './window/player-host';
import { linuxFullscreen } from './mpv/linux-fullscreen';
import { registerPlayerIpc } from './ipc';
import type { NowPlayingAddon } from './now-playing';
import { handle, handle1, none, one, str, num, nullable, obj } from './ipc-handle';
import { readCapped } from './notify/image';
import { toElectronKey } from './keymap';
import { watchRendererCrash } from './renderer-recovery';
import { Notifier } from './notify';
import { refreshMenu, setMenuLabels, setMenuFullscreen, setMenuPlayback } from './menu';
import { pressMediaKey, type MediaKey } from './menu-template';
import { acceptCertificate, isPinnedCertificate, loadTrust, trustServer } from './trusted-servers';
import { httpsUpgrade } from './server-redirect';
import { askTrust, pemChain } from './trust-prompt';

// Velopack's install/update/uninstall hooks run and exit here, before any Electron startup.
if (process.platform === 'win32') {
  (require('velopack') as typeof import('velopack')).VelopackApp.build().run();
  // Matches the --aumid the Velopack shortcuts carry (desktop-release.yml).
  app.setAppUserModelId('media.fliks.desktop');
}

// Name the app before `ready` so Linux derives the WM class (and thus the
// GNOME/Ubuntu top-bar + dock identity) from "Fliks" rather than "Electron".
app.setName('Fliks');

// Linux uses the software OSR compositor (Chromium's GPU process can't init in
// that path, and a GPU-composited OSR window never recovers from a GPU-process
// crash). macOS/Windows use a normal GPU window with mpv embedded natively, so
// they keep hardware acceleration.
if (process.platform === 'linux') {
  app.disableHardwareAcceleration();
  // RenderDocument gives every reload a new offscreen view, and Electron only makes the first one
  // of a process transparent: an opaque page would hide the video.
  app.commandLine.appendSwitch('disable-features', 'RenderDocument');
  // The offscreen page has no Wayland surface, so it never gets the focus a Wayland
  // clipboard read or write needs. XWayland keeps it working wherever there is one.
  if (process.env.DISPLAY) app.commandLine.appendSwitch('ozone-platform', 'x11');
}
// A second instance would boot on a locked profile. The MAS sandbox denies the lock's socket,
// and LaunchServices already keeps that build to one instance.
if (!process.mas && !app.requestSingleInstanceLock()) app.exit(0);

const openExternal = (url: string) => {
  if (url.startsWith('https://') || url.startsWith('http://')) void shell.openExternal(url);
};

// The UI only ever opens outside links (a trailer, a release page). A child
// BrowserWindow would inherit the parent's offscreen prefs and never be seen.
app.on('web-contents-created', (_e, contents) => {
  contents.setWindowOpenHandler(({ url }) => {
    openExternal(url);
    return { action: 'deny' };
  });
  // The page stays on the app's own origin: a link elsewhere opens in the browser instead.
  contents.on('will-navigate', (e, url) => {
    if (new URL(url).protocol === `${APP_SCHEME}:`) return;
    e.preventDefault();
    openExternal(url);
  });
});
registerAppSchemePrivileged();

// A packaged build has no console: these failures are only visible in the log file.
const logFailure = (what: string, e: unknown): void => {
  const line = redactUrls(`[main] ${what}: ${e instanceof Error ? (e.stack ?? e.message) : String(e)}`);
  console.error(line);
  appendLog(line);
};
process.on('uncaughtException', (e) => logFailure('uncaughtException', e));
process.on('unhandledRejection', (e) => logFailure('unhandledRejection', e));

// Packaged builds log failures only: mpv's default level writes every segment URL.
if (app.isPackaged) process.env.FLIKS_MPV_LOGLEVEL = 'warn';

// A self-hosted Fliks server commonly has a self-signed or private-CA certificate the OS doesn't
// trust: the server the page reports is pinned on first use, after the user agrees.
app.on('certificate-error', (event, _wc, url, error, cert, callback) => {
  event.preventDefault();
  const pem = { fingerprint: cert.fingerprint, chain: pemChain(cert) };
  acceptCertificate(url, error, pem, askTrust)
    .catch((e) => {
      console.error('[tls] trust prompt failed:', e);
      return false;
    })
    .then((ok) => {
      appendLog(`[tls] ${redactQuery(url)} ${error} ${ok ? 'accepted' : 'refused'}`);
      callback(ok);
    });
});

const ARTWORK_TIMEOUT_MS = 10_000;
const WIDTH = 1280;
const HEIGHT = 800;

// The native compositor addon (single SDL/GL window: mpv video + OSR UI).
// Loaded via a real require so esbuild leaves the .node resolution to runtime.
const nativeRequire = createRequire(__filename);

function webDir(): string {
  if (app.isPackaged) return path.join(process.resourcesPath, 'web');
  if (process.env.FLIKS_WEB_DIR) return process.env.FLIKS_WEB_DIR;
  return path.resolve(app.getAppPath(), '..', 'client', 'dist', 'client', 'browser');
}

// The Fliks logo for the dev (`electron .`) window. Packaged builds get their
// dock/launcher icon from electron-builder's `build/icon.*`, so this only needs
// to resolve when running unpackaged from `desktop/`. Returns undefined if the
// PNG is missing so Electron keeps its default rather than throwing.
function windowIcon(): string | undefined {
  const candidate = path.join(app.getAppPath(), 'build', 'icons', '512x512.png');
  return fs.existsSync(candidate) ? candidate : undefined;
}

// Where the tray reads its icon: the packaged build ships it as an extra resource.
function trayIcon(): string | undefined {
  const file = app.isPackaged ? path.join(process.resourcesPath, 'tray.png') : windowIcon();
  return file && fs.existsSync(file) ? file : undefined;
}

// The VISIBLE window is the native SDL compositor (the BrowserWindow above is
// offscreen), so the dock/taskbar icon comes from SDL_SetWindowIcon in the
// addon — not the BrowserWindow. SDL's core loader reads BMP only, so the
// addon takes a .bmp. Empty string → addon keeps no icon (rather than crash).
function compositorIcon(): string {
  const candidate = path.join(app.getAppPath(), 'build', 'icon.bmp');
  return fs.existsSync(candidate) ? candidate : '';
}

// Human host-OS name + version, resolved NATIVELY (the renderer's UA freezes the
// OS version, so it can't produce these). Computed once and cached.
let cachedSystemName: string | null = null;
function systemName(): string {
  if (cachedSystemName != null) return cachedSystemName;
  cachedSystemName = computeSystemName();
  return cachedSystemName;
}
function computeSystemName(): string {
  try {
    if (process.platform === 'darwin') {
      // os.release() is the Darwin kernel version; the marketing version comes
      // from sw_vers (e.g. "26.0" → "macOS 26").
      const v = execFileSync('sw_vers', ['-productVersion'], { encoding: 'utf8' }).trim();
      const major = v.split('.')[0];
      return major ? `macOS ${major}` : 'macOS';
    }
    if (process.platform === 'win32') {
      // os.release() → "10.0.22631"; build ≥ 22000 is Windows 11.
      const build = parseInt(os.release().split('.')[2] ?? '0', 10);
      return build >= 22000 ? 'Windows 11' : 'Windows 10';
    }
    if (process.platform === 'linux') {
      // /etc/os-release PRETTY_NAME → "Ubuntu 24.04.1 LTS" → "Ubuntu 24.04".
      const txt = fs.readFileSync('/etc/os-release', 'utf8');
      const m = /^PRETTY_NAME="?([^"\n]+)"?/m.exec(txt);
      if (m) {
        return m[1]
          .replace(/\s+LTS\b/i, '') // drop the LTS suffix
          .replace(/(\d+\.\d+)\.\d+/, '$1') // 24.04.1 → 24.04
          .trim();
      }
      return 'Linux';
    }
  } catch {
    /* fall through to the platform id */
  }
  return process.platform;
}

// User-assigned machine name ("MacBook de Clément"), resolved natively. Cached.
let cachedDeviceName: string | null = null;
function deviceName(): string {
  if (cachedDeviceName != null) return cachedDeviceName;
  cachedDeviceName = computeDeviceName();
  return cachedDeviceName;
}
function computeDeviceName(): string {
  try {
    if (process.platform === 'darwin') {
      // The friendly name set in System Settings ("MacBook de Clément"), not the
      // dotted local hostname.
      const name = execFileSync('scutil', ['--get', 'ComputerName'], {
        encoding: 'utf8',
      }).trim();
      if (name) return name;
    }
  } catch {
    /* fall through to hostname */
  }
  return os.hostname().replace(/\.local$/, '');
}

// Chromium cursor name → index into the addon's SDL system-cursor table. These
// are Blink's legacy names, where "pointer" is the plain arrow and "hand" is
// what CSS calls cursor:pointer. Anything unlisted falls back to the arrow;
// SDL has no grab cursor, so the hand stands in for the drag handles.
const CURSOR_SHAPES: Record<string, number> = {
  hand: 1,
  grab: 1,
  grabbing: 1,
  text: 2,
  move: 3,
};

// SDL reports wheel notches, Chromium wants pixels. GTK's own convention is
// about 53px a notch, which reads sluggish against a browser's smooth scroll.
const WHEEL_PIXELS_PER_NOTCH = 100;

let uiWin: BrowserWindow | null = null;
let notifier: Notifier | undefined;
// Brings the window the user sees back to the front; set by the start path of each platform.
let raiseWindow: (() => void) | null = null;
// Set where the OS has a media session to feed (Linux MPRIS, macOS Now Playing, Windows SMTC).
let setOsMediaSession: ((meta: DesktopMediaMetadata | null) => Promise<void>) | null = null;
// The rate the page set on the player, for the same OS media session.
let setOsPlaybackRate: ((rate: number) => void) | null = null;
const ipcHooks = { onPlaybackRate: (rate: number) => setOsPlaybackRate?.(rate) };
const inputCounts: Record<string, number> = {};

function send(ev: DesktopEvent): void {
  if (uiWin && !uiWin.isDestroyed()) uiWin.webContents.send(IPC.event, ev);
}

function parseMediaMetadata(v: unknown): DesktopMediaMetadata {
  const o = obj(v);
  return {
    title: str(o.title, 1000),
    ...(o.artist != null ? { artist: str(o.artist, 1000) } : {}),
    ...(o.artworkUrl != null ? { artworkUrl: str(o.artworkUrl, 4096) } : {}),
  };
}

function rendererUrl(haveApp: boolean): string {
  return haveApp ? APP_URL : 'data:text/html,<body style="background:%231d232a"></body>';
}

// Windows / macOS: PlayerSession owns the framed player window, with libmpv under the page on macOS
// and an --wid mpv subprocess in overlay windows on Windows.
async function startEmbedSession(haveApp: boolean): Promise<void> {
  const { PlayerSession } = await import('./window/player-session');
  const { registerPlayerIpc } = await import('./ipc');
  const session = new PlayerSession();
  // Registered before start() loads the renderer, so it can't invoke an unregistered channel.
  registerPlayerIpc(session, ipcHooks);
  session.hideOnClose = () => notifier?.hideOnClose() ?? false;
  session.quitOnClose = () => notifier?.quitOnClose() ?? false;
  session.onFullscreenChange = refreshMenu;
  setMenuFullscreen(() => session.isFullscreen());
  setMenuPlayback((key) => pressMediaKey(session.uiContents, key));
  session.onActive = (active) => notifier?.setActive(active);
  raiseWindow = () => {
    session.focus();
    if (process.platform === 'darwin') app.focus({ steal: true });
  };
  await session.start({
    rendererUrl: rendererUrl(haveApp),
    preloadPath: path.join(app.getAppPath(), 'dist', 'preload', 'index.cjs'),
    iconPath: windowIcon(),
  });
  await notifier?.attach({
    show: () => raiseWindow?.(),
    hide: () => session.hide(),
    setOverlay: (icon, description) => session.setOverlay(icon, description),
    setProgress: (value, mode) => session.setProgress(value, mode),
    sendToPage: (channel, payload) => {
      if (!session.uiContents.isDestroyed()) session.uiContents.send(channel, payload);
    },
  });
  try {
    const { loadMacAddon } = await import('./mpv/mac-addon');
    const { loadSmtcAddon } = await import('./smtc-win');
    const addon = process.platform === 'darwin' ? loadMacAddon() : loadSmtcAddon(session.windowHandle);
    if ('raise' in addon) {
      const raise = addon.raise;
      raiseWindow = () => {
        session.focus();
        raise();
      };
    }
    session.host.onStop = await startNowPlaying(session.host, session.uiContents, addon);
  } catch (e) {
    logFailure('now-playing unavailable', e);
  }
}

/** Feeds the OS media session (MPRIS, macOS Now Playing, Windows SMTC) from the player and the page's metadata, and routes its remote commands to the page as media keys. Returns what withdraws the session. */
async function startNowPlaying(player: PlayerHost, uiContents: Electron.WebContents, addon: NowPlayingAddon): Promise<() => void> {
  const { NowPlaying, mediaSessionSetter } = await import('./now-playing');
  const nowPlaying = new NowPlaying(addon);
  let playing = false;
  player.on('stateChanged', ({ state }) => {
    playing = state === 'playing';
    nowPlaying.setState(state);
  });
  player.on('timeUpdate', (p) => nowPlaying.setPosition(p));
  const KEYS: Record<string, MediaKey> = { toggle: 'MediaPlayPause', stop: 'MediaStop', next: 'MediaNextTrack', previous: 'MediaPreviousTrack' };
  addon.onRemoteCommand((name, position = 0) => {
    if (name === 'seek') {
      uiContents.send(IPC.event, { type: 'seekRequest', payload: { position } } satisfies DesktopEvent);
      return;
    }
    // Electron has no play-only / pause-only key: a play while playing (or the reverse) is a no-op.
    if (name === 'play' ? !playing : name === 'pause' ? playing : true) pressMediaKey(uiContents, KEYS[name] ?? 'MediaPlayPause');
  });
  setOsPlaybackRate = (rate) => nowPlaying.setRate(rate);
  // The OS fetches artwork without the page's session: the bytes come from here.
  const publish = mediaSessionSetter(nowPlaying, async (url) => {
    try {
      return await readCapped(await uiContents.session.fetch(url, { signal: AbortSignal.timeout(ARTWORK_TIMEOUT_MS) }));
    } catch (e) {
      logFailure('now-playing artwork', e);
    }
  });
  setOsMediaSession = publish;
  return () => void publish(null);
}

// Fallback for any platform without a playback backend (not Linux/Windows/macOS,
// which are all wired). Opens the web UI so the app launches + browses; playback
// IPC is intentionally not wired, so attempting to play surfaces a clear error.
async function startUiOnly(haveApp: boolean): Promise<void> {
  console.warn(`[main] playback not implemented on ${process.platform} — UI-only (needs a native libmpv compositor)`);
  uiWin = new BrowserWindow({
    width: WIDTH,
    height: HEIGHT,
    title: 'Fliks',
    icon: windowIcon(),
    webPreferences: {
      preload: path.join(app.getAppPath(), 'dist', 'preload', 'index.cjs'),
      contextIsolation: true,
      sandbox: true,
    },
  });
  echoRendererConsole(uiWin.webContents);
  raiseWindow = () => uiWin?.focus();
  const win = uiWin;
  const sync = () => notifier?.setActive(win.isVisible() && !win.isMinimized() && win.isFocused());
  win.on('focus', sync);
  win.on('blur', sync);
  win.on('show', sync);
  win.on('hide', sync);
  win.on('minimize', sync);
  win.on('restore', sync);
  win.on('close', (e) => {
    if (!notifier?.hideOnClose()) return;
    e.preventDefault();
    win.hide();
  });
  await notifier?.attach({
    show: () => win.show(),
    hide: () => win.hide(),
    setProgress: (value, mode) => win.setProgressBar(value, { mode }),
    sendToPage: (channel, payload) => {
      if (!win.isDestroyed()) win.webContents.send(channel, payload);
    },
  });
  await uiWin.loadURL(rendererUrl(haveApp));
}

app.whenReady().then(async () => {
  loadTrust(path.join(app.getPath('userData'), 'trusted-servers.json'));
  // net requests (downloads, notifications) raise no certificate-error: a pinned certificate passes here.
  session.defaultSession.setCertificateVerifyProc((req, done) =>
    done(isPinnedCertificate(req.hostname, req.certificate.fingerprint) ? 0 : -3),
  );
  // macOS needs the menu for Cmd+C/V/A/Z/Q; Windows and Linux have none.
  if (process.platform === 'darwin') refreshMenu();
  else Menu.setApplicationMenu(null);
  handle(MENU_IPC.setLabels, one, (labels) => {
    if (process.platform === 'darwin') setMenuLabels(labels);
  });
  handle1(
    IPC.setServerUrl,
    (v, e) => {
      if (!fromAppPage(e)) throw new Error('not the app page');
      return str(v, 2048);
    },
    async (url) => trustServer(url, await httpsUpgrade(url)),
  );

  // macOS ignores a BrowserWindow's `icon`; the dock icon comes from the app
  // bundle when packaged, but a dev `electron .` run shows Electron's default.
  // Set it explicitly from build/icon.png so the dock shows the Fliks mark.
  if (process.platform === 'darwin' && app.dock) {
    const icon = windowIcon();
    if (icon) app.dock.setIcon(icon);
  }

  installCorsBypass();
  notifier = new Notifier(trayIcon());

  // Available on every platform path (embed / compositor / ui-only) so the
  // renderer can label this device with its real OS + version.
  handle(IPC.getSystemInfo, none, () => ({
    systemName: systemName(),
    deviceName: deviceName(),
  }));

  const oidcPage = (v: unknown): OidcPage => {
    const o = obj(v);
    return { title: str(o.title, 500), message: str(o.message, 2000) };
  };
  handle(
    IPC.oidcListen,
    (a): [OidcPages] => {
      const o = obj(a[0]);
      return [{ done: oidcPage(o.done), failed: oidcPage(o.failed) }];
    },
    (pages) => oidcListen(pages),
  );
  handle(IPC.oidcWait, (a) => [num(a[0]), str(a[1], 512)] as [number, string], async (id, state) => {
    const query = await oidcWait(id, state);
    // Raising is a courtesy: a failure must not lose the sign-in it follows.
    if (query)
      try {
        raiseWindow?.();
      } catch (err) {
        console.warn('[oidc] could not raise the window', err);
      }
    return query;
  });
  handle1(IPC.oidcCancel, num, (id) => oidcCancel(id));

  // The renderer's file name is ignored: the OS runs whatever extension it is given.
  handle1(IPC.openCalendarEvent, (v) => str(v, 1_000_000), async (ics) => {
    const dir = await fs.promises.mkdtemp(path.join(os.tmpdir(), 'fliks-cal-'));
    const file = path.join(dir, 'event.ics');
    try {
      await fs.promises.writeFile(file, ics);
      const err = await shell.openPath(file);
      if (err) throw new Error(err);
    } finally {
      // The handler has to read the file shortly after openPath resolves.
      setTimeout(() => fs.rm(dir, { recursive: true, force: true }, () => {}), 60_000).unref();
    }
  });

  handle1(IPC.setMediaSession, nullable(parseMediaMetadata), (meta) => setOsMediaSession?.(meta));

  handle(IPC.getPlayerCapabilities, none, async () => {
    const { getPlayerCapabilities } = await import('./window/backends/capabilities');
    return getPlayerCapabilities();
  });

  // In-app updater (electron-updater on installable builds, GitHub-release
  // detect-only on .deb/dev). Registered on every platform path so the renderer
  // can always query capability + listen for status.
  setupUpdater();

  // Offline downloads (renderer→main fetch-to-disk). Registered on every
  // platform path so the desktop download UI works regardless of playback backend.
  registerDownloadIpc();

  // Chromecast sender (mDNS discovery + CASTV2). Electron carries no Cast SDK —
  // the web sender's cast_sender.js needs Chrome's media router — so the
  // protocol is spoken from the main process. Registered on every platform path.
  registerCastIpc();

  const dir = webDir();
  const haveApp = fs.existsSync(path.join(dir, 'index.html'));
  if (haveApp) registerAppProtocol(dir, localFilePath);

  // Both use PlayerSession, which picks the platform's window model and player.
  if (process.platform === 'win32' || process.platform === 'darwin') {
    await startEmbedSession(haveApp).catch((e) => logFailure('embed session failed', e));
    return;
  }
  if (process.platform !== 'linux') {
    await startUiOnly(haveApp).catch((e) => logFailure('ui-only failed', e));
    return;
  }

  // The .node addon and the dlopen'd libmpv are asarUnpack'd, so in a packaged
  // app they live under app.asar.unpacked — not inside app.asar (a file). The
  // addon require survives the asar path via Electron's shim, but libmpv is
  // dlopen'd natively (no shim) and must resolve to the unpacked path.
  const nativeBase = app.isPackaged
    ? app.getAppPath().replace(/app\.asar$/, 'app.asar.unpacked')
    : app.getAppPath();
  // A packaged build ignores a preset path: the addon dlopens whatever it names.
  if (app.isPackaged || !process.env.FLIKS_MPV_PATH) {
    process.env.FLIKS_MPV_PATH = path.join(nativeBase, 'native', 'vendor', 'libmpv.so.2');
  }
  const addon = nativeRequire(
    path.join(nativeBase, 'native', 'build', 'Release', 'fliks_compositor.node'),
  ) as CompositorAddon;
  (await import('./window/backends/capabilities')).probeListsWith(addon);

  // The OFFSCREEN window renders the Angular UI to a transparent bitmap; the
  // addon's SDL window is the only visible surface.
  uiWin = new BrowserWindow({
    width: WIDTH,
    height: HEIGHT,
    show: false,
    transparent: true,
    backgroundColor: '#00000000',
    title: 'Fliks',
    icon: windowIcon(),
    webPreferences: {
      offscreen: true,
      preload: path.join(app.getAppPath(), 'dist', 'preload', 'index.cjs'),
      contextIsolation: true,
      sandbox: true,
      // The bundled app is a secure origin reaching the user's plain-HTTP LAN server.
      allowRunningInsecureContent: true,
    },
  });
  uiWin.webContents.setFrameRate(60);
  // The window is never shown, so Electron's focus() is a no-op on it and
  // Chromium keeps the widget unfocused: no blinking caret in any text field.
  // Focus emulation is the one switch that sets it without a visible window.
  const wcUi = uiWin.webContents;
  const enableFocusEmulation = () => {
    try {
      if (!wcUi.debugger.isAttached()) wcUi.debugger.attach('1.3');
      void wcUi.debugger.sendCommand('Emulation.setFocusEmulationEnabled', {
        enabled: true,
      });
    } catch (e) {
      console.error('[main] focus emulation unavailable, the caret will not blink', e);
    }
  };
  enableFocusEmulation();
  // The crash detaches the debugger session: re-arm it for the reloaded page.
  uiWin.webContents.on('did-finish-load', enableFocusEmulation);
  // Chromium resolves the CSS cursor for the offscreen page and reports it
  // here; the pointer it applies to belongs to the compositor's window.
  uiWin.webContents.on('cursor-changed', (_e, type) => addon.setCursorShape(CURSOR_SHAPES[type] ?? 0));
  uiWin.webContents.on('paint', (_e, dirty, image) => {
    const { width, height } = image.getSize();
    if (width <= 0) return;
    // Offscreen paints at device scale 1, so the dirty rect is in bitmap pixels.
    addon.uploadUi(image.crop(dirty).toBitmap(), width, height, dirty.x, dirty.y, dirty.width, dirty.height);
  });
  echoRendererConsole(uiWin.webContents);

  raiseWindow = () => addon.raise();
  const compositor = new LinuxCompositor(addon, {
    width: WIDTH,
    height: HEIGHT,
    title: 'Fliks',
    icon: compositorIcon(),
  });
  const host = new PlayerHost({
    create: async () => new LibmpvAddonPlayer(addon, compositor),
    emit: send,
    respawn: false,
  });
  compositor.onWindowActive = (active) => notifier?.setActive(active);
  const fullscreen = linuxFullscreen(compositor, send);
  compositor.onCloseRequest = () => (notifier ? notifier.requestClose() : app.quit());
  host.start();
  await host.whenReady();
  await notifier?.attach({
    show: () => addon.raise(),
    hide: () => {
      addon.hide();
      host.windowHidden();
    },
    // Linux: the launcher entry of the app, whichever window carries it.
    setProgress: (value) => uiWin?.setProgressBar(value),
    sendToPage: (channel, payload) => {
      if (uiWin && !uiWin.isDestroyed()) uiWin.webContents.send(channel, payload);
    },
  });
  try {
    const { Mpris } = await import('./mpris');
    host.onStop = await startNowPlaying(host, uiWin.webContents, new Mpris());
  } catch (e) {
    logFailure('mpris unavailable', e);
  }
  watchRendererCrash(uiWin.webContents, {
    appUrl: rendererUrl(haveApp),
    stopPlayback: () => host.stop(),
    log: appendLog,
  });

  // The page renders at the window's pixel size, zoomed by the display scale. Zoom is
  // per origin, so the first app navigation needs it again.
  let zoom = 1;
  const applyZoom = () => uiWin?.webContents.setZoomFactor(zoom);
  uiWin.webContents.on('did-navigate', applyZoom);

  // SDL input (the addon owns the visible window) → the offscreen webContents.
  addon.onInput((json) => {
    let i: any;
    try {
      i = JSON.parse(json);
    } catch {
      return;
    }
    if (!uiWin || uiWin.isDestroyed()) return;
    if (i.kind === 'resize') {
      if (i.w > 0 && i.h > 0 && i.zoom > 0) {
        zoom = i.zoom;
        uiWin.setContentSize(i.w, i.h);
        applyZoom();
      }
      return;
    }
    inputCounts[i.kind] = (inputCounts[i.kind] || 0) + 1;
    if (inputCounts[i.kind] === 1 || (i.kind === 'move' && inputCounts.move % 60 === 0))
      console.log('[input]', i.kind, 'x=', i.x, 'y=', i.y, 'count=', inputCounts[i.kind]);
    const wc = uiWin.webContents;
    if (i.kind === 'leave') {
      wc.sendInputEvent({ type: 'mouseLeave', x: 0, y: 0 } as any);
      return;
    }
    if (i.kind !== 'move' && i.kind !== 'wheel') wc.focus();
    if (i.kind === 'move') wc.sendInputEvent({ type: 'mouseMove', x: i.x, y: i.y } as any);
    else if (i.kind === 'button') {
      // sendInputEvent only knows left/middle/right, so the thumb buttons are
      // history moves here. Chromium's session history is what the router
      // listens to, so this behaves like a browser's back button.
      const history = wc.navigationHistory;
      if (i.button === 'back') {
        if (i.down && history.canGoBack()) history.goBack();
      } else if (i.button === 'forward') {
        if (i.down && history.canGoForward()) history.goForward();
      } else {
        wc.sendInputEvent({ type: i.down ? 'mouseDown' : 'mouseUp', x: i.x, y: i.y, button: i.button, clickCount: i.clicks || 1 } as any);
      }
    }
    else if (i.kind === 'wheel')
      wc.sendInputEvent({
        type: 'mouseWheel',
        x: i.x,
        y: i.y,
        deltaX: i.dx * WHEEL_PIXELS_PER_NOTCH * zoom,
        deltaY: i.dy * WHEEL_PIXELS_PER_NOTCH * zoom,
        canScroll: true,
      } as any);
    else if (i.kind === 'text') wc.sendInputEvent({ type: 'char', keyCode: i.text } as any);
    else if (i.kind === 'key') {
      const k = toElectronKey(i.key, i.mod | 0);
      if (k) wc.sendInputEvent({ type: i.down ? 'keyDown' : 'keyUp', ...k } as any);
      // SDL sends no text for Enter, and Blink activates a button on its char event, not keydown.
      if (k && i.down && k.keyCode === 'Enter') wc.sendInputEvent({ type: 'char', ...k } as any);
    }
  });

  registerPlayerIpc({
    player: () => host.whenReady(),
    stop: () => host.stop(),
    setFullscreen: fullscreen.set,
    isFullscreen: fullscreen.get,
    setCursorVisible: (visible) => addon.setCursorVisible(visible),
  }, ipcHooks);

  uiWin.loadURL(haveApp ? APP_URL : 'data:text/html,<body style="background:%231d232a"></body>');

  // The player stops first, then the addon takes the window down.
  app.on('before-quit', () => {
    void host.destroy();
    try {
      addon.stop();
    } catch {
      /* already stopped */
    }
  });
});

app.on('window-all-closed', () => app.quit());
