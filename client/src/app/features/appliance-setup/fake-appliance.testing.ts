import { ApplianceState, VERSION } from './protocol';
import { LocationOffError, type NearbyAppliance, type ApplianceTransport } from './appliance-transport';

/** An appliance in memory, for the specs and for looking at the screens: `state` is what it answers. */
export class FakeAppliance implements ApplianceTransport {
  state: ApplianceState = {
    v: VERSION,
    id: 0,
    step: 'ready',
    ethernet: false,
    nets: [
      { ssid: 'Liveappliance-12AB', signal: 82, secure: true },
      { ssid: 'Café', signal: 40, secure: false },
    ],
  };
  readonly written: Array<Record<string, unknown>> = [];
  /** Reads and writes fail while true. */
  down = false;
  /** The next writes are lost on the way. */
  dropWrites = 0;
  nearby: NearbyAppliance[] = [{ id: 'appliance-1', name: 'Fliks Box 4821' }];
  scanning = false;
  /** Bluetooth off or refused. */
  noRadio = false;
  locationOff = false;

  async scan(onFound: (appliance: NearbyAppliance) => void): Promise<void> {
    if (this.noRadio) throw new Error('off');
    if (this.locationOff) throw new LocationOffError();
    this.scanning = true;
    this.nearby.forEach(onFound);
  }

  async stopScan(): Promise<void> {
    this.scanning = false;
  }

  async connect(): Promise<void> {
    this.check();
  }

  async read(): Promise<string> {
    this.check();
    return JSON.stringify(this.state);
  }

  async write(_id: string, value: string): Promise<void> {
    this.check();
    if (this.dropWrites > 0) {
      this.dropWrites--;
      return;
    }
    this.written.push(JSON.parse(value));
    this.take(this.written.at(-1)!);
  }

  async disconnect(): Promise<void> {}

  /** What the appliance does with a command; replaced to play a scenario. */
  take(command: Record<string, unknown>): void {
    this.state = { ...this.state, id: command['id'] as number, error: undefined };
  }

  private check(): void {
    if (this.down) throw new Error('out of range');
  }
}
