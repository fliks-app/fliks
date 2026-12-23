/** Bridge to the Fire TV (Vega OS) app, whose WebView loads this client from the server; null anywhere else. */
export function vegaShell(): { postMessage(message: 'exit' | 'change-server'): void } | null {
  return (window as unknown as { ReactNativeWebView?: ReturnType<typeof vegaShell> }).ReactNativeWebView ?? null;
}
