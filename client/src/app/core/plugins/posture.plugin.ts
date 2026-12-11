import { registerPlugin, type PluginListenerHandle } from '@capacitor/core';

/** The hinge band is in CSS px from the WebView's top, set only in the tabletop posture. */
export interface PostureState {
  tabletop: boolean;
  hingeTop?: number;
  hingeBottom?: number;
}

interface PosturePlugin {
  get(): Promise<PostureState>;
  addListener(event: 'change', listener: (state: PostureState) => void): Promise<PluginListenerHandle>;
}

/** Android only. */
export const Posture = registerPlugin<PosturePlugin>('Posture');
