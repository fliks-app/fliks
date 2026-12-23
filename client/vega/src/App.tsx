import { useHideSplashScreenCallback, usePreventHideSplashScreen } from '@amazon-devices/react-native-kepler';
import { WebView } from '@amazon-devices/webview';
import type { WebViewMethods } from '@amazon-devices/webview/dist/types/WebViewTypes';
import * as React from 'react';
import { BackHandler, StyleSheet, View } from 'react-native';
import { probe } from './probe';

const ADDRESS_PAGE = 'file:///pkg/assets/index.html';
const PROBE = 'probe ';

export const App = () => {
  const web = React.useRef<WebViewMethods>(null);
  const [uri, setUri] = React.useState(ADDRESS_PAGE);
  const visits = React.useRef(0);
  const splashShown = React.useRef(true);
  const hideSplash = useHideSplashScreenCallback();
  usePreventHideSplashScreen();

  const reveal = () => {
    if (!splashShown.current) return;
    splashShown.current = false;
    hideSplash();
  };

  // The page navigates by itself, so `uri` must change each time for the WebView to come back to it.
  const askServer = (reason: 'change' | 'offline') => setUri(`${ADDRESS_PAGE}?${reason}=${++visits.current}`);

  const onMessage = async (message: string) => {
    if (message === 'exit') BackHandler.exitApp();
    else if (message === 'change-server') askServer('change');
    else if (message === 'ready') reveal();
    else if (message.startsWith(PROBE)) {
      const base = message.slice(PROBE.length);
      const result = await probe(base);
      web.current?.injectJavaScript(`window.onProbe?.(${JSON.stringify(base)}, ${JSON.stringify(result)})`);
    }
  };

  return (
    <View style={styles.container}>
      <WebView
        ref={web}
        style={styles.webview}
        source={{ uri }}
        allowSystemKeyEvents
        domStorageEnabled
        hasTVPreferredFocus
        javaScriptEnabled
        mediaPlaybackRequiresUserAction={false}
        onMessage={(e) => void onMessage(e.nativeEvent.data)}
        onLoad={(e) => {
          if (!e.nativeEvent.url.startsWith('file:')) reveal();
        }}
        onError={(e) => console.error('[shell] error', JSON.stringify(e.nativeEvent))}
        onHttpError={(e) => console.error('[shell] http error', JSON.stringify(e.nativeEvent))}
      />
    </View>
  );
};

const styles = StyleSheet.create({
  container: { flex: 1, backgroundColor: '#1d232a' },
  webview: { backgroundColor: '#1d232a' },
});
