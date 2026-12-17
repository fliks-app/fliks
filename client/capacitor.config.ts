import type { CapacitorConfig } from '@capacitor/cli';

const config: CapacitorConfig = {
  appId: 'media.fliks.app',
  appName: 'Fliks',
  webDir: 'dist/client/browser',
  // Capacitor logs every plugin call (call + result = 2 lines each). 'none'
  // silences that bridge chatter so it doesn't drown our own diagnostics;
  // app code still uses console.* directly.
  loggingBehavior: 'none',
  server: {
    androidScheme: 'http',
  },
  // WebView background before any HTML loads: never a white frame under the launch screen.
  backgroundColor: '#1d232a',
  android: {
    flavor: 'proprietary',
  },
  ios: {
    // The default ('recommended') makes the iPad WebView claim to be a desktop Mac.
    preferredContentMode: 'mobile',
    // AppDelegate handles notification taps and presentation; the bridge would take the delegate over.
    handleApplicationNotifications: false,
  },
};

export default config;
