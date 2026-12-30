import { Injectable } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { Device } from '@capacitor/device';
import { BleClient } from '@capacitor-community/bluetooth-le';
import { PairingWindow } from '../../core/plugins/pairing-window.plugin';
import { COMMAND, SERVICE, STATE } from './protocol';
import { LocationOffError, type NearbyAppliance, type ApplianceTransport } from './appliance-transport';

const TIMEOUT = 10_000;

@Injectable({ providedIn: 'root' })
export class BleTransport implements ApplianceTransport {
  async scan(onFound: (appliance: NearbyAppliance) => void): Promise<void> {
    await BleClient.initialize({ androidNeverForLocation: true });
    if (!(await BleClient.isEnabled())) throw new Error('Bluetooth is off');
    if (Capacitor.getPlatform() === 'android') {
      const { androidSDKVersion = Infinity } = await Device.getInfo();
      if (androidSDKVersion <= 30 && !(await BleClient.isLocationEnabled())) throw new LocationOffError();
    }
    await BleClient.requestLEScan({ services: [SERVICE] }, ({ device, localName }) =>
      onFound({ id: device.deviceId, name: localName ?? device.name ?? 'Fliks' }),
    );
  }

  stopScan(): Promise<void> {
    return BleClient.stopLEScan();
  }

  async connect(id: string): Promise<void> {
    if (Capacitor.getPlatform() === 'android') await PairingWindow.allow();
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
