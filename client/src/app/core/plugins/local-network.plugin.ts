import { registerPlugin } from '@capacitor/core';

/** Android 17 local network permission; always granted on older Android. Absent elsewhere: `LocalNetworkService` skips it. */
export interface LocalNetworkPlugin {
  /** True when `host` resolves to a LAN address and the OS enforces the permission (Android 17+). */
  needsPermission(options: { host: string }): Promise<{ needed: boolean }>;
  /** Shows the system dialog unless Android answers at once; `blocked`: refused for good, only the settings page gives it back. */
  requestPermission(): Promise<{ granted: boolean; blocked: boolean }>;
  /** `blocked` as for {@link requestPermission}, so a refusal from an earlier run is known at start. */
  checkPermission(): Promise<{ granted: boolean; blocked: boolean }>;
  /** The app's system settings page, where a refused permission is given back. */
  openSettings(): Promise<void>;
}

export const LocalNetwork = registerPlugin<LocalNetworkPlugin>('LocalNetwork');
