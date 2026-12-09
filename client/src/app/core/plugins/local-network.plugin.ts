import { registerPlugin } from '@capacitor/core';

export type LocalNetworkPermission = 'granted' | 'denied' | 'prompt';

/** Android 17 local network permission; always `granted` on older Android. Absent elsewhere: `LocalNetworkService` skips it. */
export interface LocalNetworkPlugin {
  status(): Promise<{ permission: LocalNetworkPermission }>;
  /** Shows the system dialog while it can still appear. */
  requestPermission(): Promise<{ permission: LocalNetworkPermission }>;
  /** The app's system settings page, where a refused permission is given back. */
  openSettings(): Promise<void>;
}

export const LocalNetwork = registerPlugin<LocalNetworkPlugin>('LocalNetwork');
