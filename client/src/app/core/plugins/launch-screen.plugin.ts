import { registerPlugin } from '@capacitor/core';

interface LaunchScreenPlugin {
  /** Fades the native launch screen kept over the app until its first page. */
  hide(): Promise<void>;
}
export const LaunchScreen = registerPlugin<LaunchScreenPlugin>('LaunchScreen');
