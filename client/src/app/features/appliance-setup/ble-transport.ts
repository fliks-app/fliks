import { Injectable } from '@angular/core';
import { BleClient } from '@capacitor-community/bluetooth-le';
import { COMMAND, SERVICE, STATE } from './protocol';
import type { NearbyAppliance, ApplianceTransport } from './appliance-transport';

const TIMEOUT = 10_000;

@Injectable({ providedIn: 'root' })
export class BleTransport implements ApplianceTransport {
  async scan(onFound: (appliance: NearbyAppliance) => void): Promise<void> {
    await BleClient.initialize({ androidNeverForLocation: true });
    if (!(await BleClient.isEnabled())) throw new Error('Bluetooth is off');
    await BleClient.requestLEScan({ services: [SERVICE] }, ({ device, localName }) =>
      onFound({ id: device.deviceId, name: localName ?? device.name ?? 'Fliks' }),
    );
  }

  stopScan(): Promise<void> {
    return BleClient.stopLEScan();
  }

  connect(id: string): Promise<void> {
    return BleClient.connect(id, undefined, { timeout: TIMEOUT });
  }

  async read(id: string, timeout: number): Promise<string> {
    return new TextDecoder().decode(await BleClient.read(id, SERVICE, STATE, { timeout }));
  }

  write(id: string, value: string): Promise<void> {
    const bytes = new DataView(new TextEncoder().encode(value).buffer);
    return BleClient.write(id, SERVICE, COMMAND, bytes, { timeout: TIMEOUT });
  }

  disconnect(id: string): Promise<void> {
    return BleClient.disconnect(id);
  }
}
