import { registerPlugin } from '@capacitor/core';

/** Android 17 local network permission; always granted on older Android. Absent elsewhere: `LocalNetworkService` skips it. */
export interface LocalNetworkPlugin {
  /** True when `host` resolves to a LAN address and the OS enforces the permission (Android 17+). */
  needsPermission(options: { host: string }): Promise<{ needed: boolean }>;
  /** Shows the system dialog unless Android answers at once (granted or permanently refused). */
  requestPermission(): Promise<{ granted: boolean }>;
  /** The app's system settings page, where a refused permission is given back. */
  openSettings(): Promise<void>;
}

export const LocalNetwork = registerPlugin<LocalNetworkPlugin>('LocalNetwork');
