import { InjectionToken, inject } from '@angular/core';
import { BleTransport } from './ble-transport';

export interface NearbyAppliance {
  id: string;
  name: string;
}

/** The Bluetooth link to an appliance; the values are the JSON of `protocol.ts`. */
export interface ApplianceTransport {
  /** Reports each nearby appliance until `stopScan`. */
  scan(onFound: (appliance: NearbyAppliance) => void): Promise<void>;
  stopScan(): Promise<void>;
  connect(id: string): Promise<void>;
  /** The first read pairs: it waits for the code to be typed. */
  read(id: string, timeout: number): Promise<string>;
  write(id: string, value: string): Promise<void>;
  disconnect(id: string): Promise<void>;
}

export const APPLIANCE_TRANSPORT = new InjectionToken<ApplianceTransport>('appliance transport', {
  providedIn: 'root',
  factory: () => inject(BleTransport),
});

/** Android 11 and older find nothing over Bluetooth with Location off. */
export class LocationOffError extends Error {}
