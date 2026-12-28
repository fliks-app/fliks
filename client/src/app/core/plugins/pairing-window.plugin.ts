import { registerPlugin } from '@capacitor/core';

/** Android only: lets the system's Bluetooth code window open over the app. */
export const PairingWindow = registerPlugin<{ allow(): Promise<void> }>('PairingWindow');
