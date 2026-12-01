import { Capacitor, registerPlugin, type PluginListenerHandle } from '@capacitor/core';

interface AppUpdaterPlugin {
  /** False when a store or an update manager owns this install's updates. */
  getCapability(): Promise<{ selfUpdate: boolean }>;
  /** Downloads the APK to the app cache, emitting `progress` (`total` is -1 when the server sends no length). */
  download(o: { url: string }): Promise<void>;
  /** Reads a small text file over https; a release asset cannot be fetched from the WebView (no CORS). */
  fetchText(o: { url: string }): Promise<{ text: string }>;
  addListener(event: 'progress', cb: (p: { bytes: number; total: number }) => void): Promise<PluginListenerHandle>;
  /** Installs the downloaded APK through the system installer, which asks for the unknown-sources permission itself.
   *  Resolves once it is done (`cancelled` when dismissed); a failed install rejects with the installer's message. */
  install(): Promise<{ cancelled?: boolean }>;
}

/** The sideload APK's updater, or null in the store, debug and non-Android builds that do not carry it. */
export function appUpdaterOrNull(): AppUpdaterPlugin | null {
  return Capacitor.getPlatform() === 'android' && Capacitor.isPluginAvailable('AppUpdater')
    ? registerPlugin<AppUpdaterPlugin>('AppUpdater')
    : null;
}
