import { Injectable, inject, signal } from '@angular/core';
import { AuthService } from '../../core/services/auth.service';
import { LocalNetworkDeniedError, LocalNetworkService } from '../../core/services/local-network.service';
import { ApplianceCommand, ApplianceError, ApplianceState, VERSION, encodeCommand } from './protocol';
import { APPLIANCE_TRANSPORT, NearbyAppliance } from './appliance-transport';

export type SetupPhase = 'search' | 'connecting' | 'form' | 'working' | 'confirm' | 'account' | 'done' | 'lost';

export type SetupError =
  | ApplianceError
  | 'bluetooth'
  | 'pairing'
  | 'out_of_range'
  | 'approve'
  | 'account'
  | 'other_network'
  | 'version_app';

const SIGN_IN_ERRORS = new Set<SetupError | null>(['approve', 'account', 'other_network']);

const POLL_MS = 1000;
const PAIRING_TIMEOUT_MS = 60_000;
const READ_TIMEOUT_MS = 10_000;
/** The appliance's radio drops the link while it joins Wi-Fi. */
const GIVE_UP_MS = 60_000;

/** One setup, seen from the phone: follows the appliance's state and approves its quick-connect code. */
@Injectable()
export class ApplianceSetupSession {
  private readonly transport = inject(APPLIANCE_TRANSPORT);
  private readonly auth = inject(AuthService);
  private readonly localNetwork = inject(LocalNetworkService);

  readonly phase = signal<SetupPhase>('search');
  readonly found = signal<NearbyAppliance[]>([]);
  readonly chosen = signal<NearbyAppliance | null>(null);
  readonly state = signal<ApplianceState | null>(null);
  readonly error = signal<SetupError | null>(null);
  /** The appliance's own server, once this phone has an account there. */
  readonly hosted = signal<string | null>(null);

  private device: string | null = null;
  /** `check`: the number the user typed from the TV; only an appliance showing it gets the command. */
  private command: { id: number; value: string; check?: string; taken?: boolean } | null = null;
  private nextId = 1 + Math.floor(Math.random() * 0x7fff0000);
  /** "Set up" was pressed here: the code it leads to needs no second confirmation. */
  private confirmed = false;
  private approved: string | null = null;
  /** The account is being created: the loop leaves the screen alone. */
  private opening = false;
  /** Back on the form while a code still waits for its approval. */
  private editing = false;
  /** Bumped to end the loop that follows the appliance. */
  private run = 0;

  /** Looks for appliances from scratch: nothing of another one's setup is kept. */
  async search(): Promise<void> {
    this.stop();
    const run = this.run;
    this.device = this.command = this.approved = null;
    this.confirmed = this.editing = false;
    this.found.set([]);
    this.chosen.set(null);
    this.state.set(null);
    this.error.set(null);
    this.hosted.set(null);
    this.phase.set('search');
    try {
      await this.transport.stopScan().catch(() => undefined);
      await this.transport.scan((appliance) => {
        if (run !== this.run || this.found().some((s) => s.id === appliance.id)) return;
        this.found.update((list) => [...list, appliance]);
      });
      // Left while the scan was starting.
      if (run !== this.run) await this.transport.stopScan();
    } catch {
      if (run === this.run) this.error.set('bluetooth');
    }
  }

  async choose(id: string): Promise<void> {
    await this.transport.stopScan().catch(() => undefined);
    this.device = id;
    this.chosen.set(this.found().find((a) => a.id === id) ?? null);
    await this.follow();
  }

  /** Also the way back from `lost`. */
  async follow(): Promise<void> {
    const device = this.device;
    if (!device) return;
    const run = ++this.run;
    this.phase.set('connecting');
    this.error.set(null);
    this.editing = false;
    let connected = false;
    let failingSince: number | null = null;
    let paired = false;
    while (run === this.run && this.phase() !== 'done') {
      try {
        if (!connected) {
          await this.transport.connect(device);
          connected = true;
        }
        const value = await this.transport.read(device, paired ? READ_TIMEOUT_MS : PAIRING_TIMEOUT_MS);
        if (run !== this.run) return;
        paired = true;
        failingSince = null;
        await this.apply(JSON.parse(value) as ApplianceState, device);
      } catch {
        if (run !== this.run) return;
        const linked = connected;
        connected = false;
        await this.transport.disconnect(device).catch(() => undefined);
        failingSince ??= Date.now();
        // Retrying a refused pairing would bring the system dialog back on its own.
        if (!paired || Date.now() - failingSince >= GIVE_UP_MS) {
          this.lose(linked && !paired ? 'pairing' : 'out_of_range');
          return;
        }
      }
      await new Promise((resolve) => setTimeout(resolve, POLL_MS));
    }
  }

  /** `typed`: the TV's number, without which no setup leaves the phone. */
  async send(command: ApplianceCommand, typed?: string): Promise<void> {
    if (!this.device || (command.cmd === 'setup' && typed !== this.state()?.check)) return;
    const id = this.nextId++;
    this.command = { id, value: encodeCommand(id, command), check: this.state()?.check };
    this.editing = false;
    this.error.set(null);
    if (command.cmd === 'setup') {
      this.confirmed = true;
      this.phase.set('working');
    }
    // A write lost on the way is sent again by the loop.
    await this.transport.write(this.device, this.command.value).catch(() => undefined);
  }

  /** The "Sign in" button, when the code was not asked for from this screen. */
  async approve(typed: string): Promise<void> {
    const state = this.state();
    if (!state?.code || typed !== state.check) return;
    if (state.url) {
      this.confirmed = true;
      this.error.set(null);
      this.phase.set('account');
    } else await this.signIn(state.code);
  }

  /** The appliance is the server: its first account, or one it already has, then the appliance signs in with it. */
  async openAccount(username: string, password: string): Promise<void> {
    const { code, url, setup } = this.state() ?? {};
    if (!code || !url || this.phase() !== 'account') return;
    this.error.set(null);
    this.opening = true;
    this.phase.set('working');
    try {
      await this.localNetwork.guard(url, () => this.auth.joinServer(url, { username, password, setup }, code));
      this.approved = code;
      this.hosted.set(url);
    } catch (err) {
      const unreachable = err instanceof LocalNetworkDeniedError || (err as { status?: number }).status === 0;
      this.error.set(unreachable ? 'other_network' : 'account');
      this.phase.set('account');
    } finally {
      this.opening = false;
    }
  }

  /** The way out of a refused sign-in: send the settings again. */
  edit(): void {
    this.editing = true;
    this.error.set(null);
    this.phase.set('form');
  }

  stop(): void {
    this.run++;
    void this.transport.stopScan().catch(() => undefined);
    if (this.device) void this.transport.disconnect(this.device).catch(() => undefined);
  }

  private lose(error: SetupError): void {
    this.run++;
    this.error.set(error);
    this.phase.set('lost');
  }

  private async apply(state: ApplianceState, device: string): Promise<void> {
    if (state.v !== VERSION) return this.lose('version_app');
    this.state.set(state);
    // Another number, another appliance or a restarted one: the user compares it again.
    if (this.command && state.check !== this.command.check) {
      this.command = null;
      this.confirmed = false;
    }
    // An error is about the attempt before; one of the sign-in waits for its button.
    if (state.step !== 'ready' && !SIGN_IN_ERRORS.has(this.error())) this.error.set(null);
    if (this.command && state.id !== this.command.id) {
      if (!this.command.taken) {
        // The appliance ignores an id it already has.
        await this.transport.write(device, this.command.value);
        return;
      }
      // Another phone's command came after ours: resending would cancel it, and theirs ours.
      this.command = null;
      this.confirmed = false;
    } else if (this.command) {
      this.command.taken = true;
    }
    switch (state.step) {
      case 'ready':
        this.confirmed = false;
        if (this.phase() !== 'form' || state.error) this.error.set(state.error ?? null);
        this.phase.set('form');
        break;
      case 'joining':
      case 'downloading':
      case 'starting':
      case 'checking':
        this.phase.set('working');
        break;
      case 'approve':
        if (!state.code || this.editing) break;
        if (state.code === this.approved) this.phase.set('working');
        else if (!this.confirmed) this.phase.set('confirm');
        else if (!state.url) await this.signIn(state.code);
        else if (!this.opening) this.phase.set('account');
        break;
      case 'done':
        this.error.set(null);
        this.phase.set('done');
        void this.transport.disconnect(device).catch(() => undefined);
    }
  }

  /** The appliance's quick-connect code, approved with this app's own session. */
  private async signIn(code: string): Promise<void> {
    this.phase.set('working');
    try {
      const { pairingId } = await this.auth.pairingLookup(code);
      await this.auth.pairingApprove(code, pairingId);
      this.approved = code;
      this.error.set(null);
    } catch {
      this.confirmed = false;
      this.error.set('approve');
      this.phase.set('confirm');
    }
  }
}
