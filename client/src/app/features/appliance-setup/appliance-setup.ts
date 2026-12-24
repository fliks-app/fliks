import { Component, OnDestroy, OnInit, computed, inject, linkedSignal, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { SUPPORTED_LOCALES } from '../../core/constants/app-locale';
import { AuthService } from '../../core/services/auth.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { InputFieldComponent } from '../../shared/components/forms/input-field/input-field';
import { SelectFieldComponent } from '../../shared/components/forms/select-field/select-field';
import { icons } from '../../shared/icons';
import { ApplianceSetupSession } from './appliance-setup.session';

/** The network typed by hand; no SSID holds a NUL. */
export const OTHER = '\u0000';

type Page = 'wifi' | 'password' | 'check';

@Component({
  selector: 'app-appliance-setup',
  imports: [RouterLink, TranslatePipe, LucideDynamicIcon, InputFieldComponent, SelectFieldComponent],
  providers: [ApplianceSetupSession],
  templateUrl: './appliance-setup.html',
})
export class ApplianceSetupComponent implements OnInit, OnDestroy {
  protected readonly session = inject(ApplianceSetupSession);
  private readonly auth = inject(AuthService);
  protected readonly user = this.auth.user;
  protected readonly icons = icons;
  protected readonly locales = SUPPORTED_LOCALES;
  protected readonly OTHER = OTHER;

  private readonly ownServer = inject(ServerConfigService).serverUrl();
  readonly server = signal(this.ownServer);
  /** Without an account there is no server to give: the appliance becomes one. */
  private readonly hostPicked = signal(false);
  readonly canHost = computed(() => !!this.session.state()?.host);
  readonly host = computed(() => this.canHost() && (this.hostPicked() || !this.user()));
  readonly username = signal(this.user()?.username ?? '');
  readonly accountPassword = signal('');
  readonly accountReady = computed(
    () => !!this.username().trim() && this.accountPassword().length >= (this.session.state()?.setup ? 8 : 1),
  );
  readonly name = linkedSignal(() => this.session.chosen()?.name ?? '');
  readonly lang = signal(inject(TranslateService).currentLang() || 'en');
  private readonly picked = signal('');
  /** The network the user picked, else the one the appliance is on. */
  readonly network = computed(() => this.picked() || (this.session.state()?.wifi ?? ''));
  /** The TV's number as typed: it proves this is the appliance in front of the user. */
  readonly typed = signal('');
  readonly checked = computed(() => this.typed() === this.session.state()?.check);
  readonly otherSsid = signal('');
  readonly password = signal('');
  readonly reveal = signal(false);

  private readonly chosenPage = signal<Page | null>(null);
  /** A refused network comes back to the page that can fix it. */
  readonly page = computed<Page>(() => {
    const chosen = this.chosenPage();
    if (chosen) return chosen;
    const error = this.session.error();
    if (error === 'wrong_password') return 'password';
    if (error === 'network_not_found') return 'wifi';
    return this.session.state()?.ethernet || this.network() ? 'check' : 'wifi';
  });

  private readonly joined = computed(() => this.network() === this.session.state()?.wifi);
  private readonly secure = computed(
    () => !!this.session.state()?.nets.find((n) => n.ssid === this.network())?.secure,
  );
  readonly networkReady = computed(() => {
    if (this.session.state()?.ethernet || this.joined()) return true;
    if (this.network() === OTHER) return !!this.otherSsid();
    return !!this.network() && (!this.secure() || !!this.password());
  });
  /** The app's own server needs no field until the appliance fails to reach it. */
  readonly showServer = computed(
    () =>
      !!this.user() &&
      !this.host() &&
      (this.session.error() === 'server_unreachable' || !this.server() || this.server() !== this.ownServer),
  );
  readonly complete = computed(
    () =>
      this.checked() &&
      this.networkReady() &&
      (this.host() || (!!this.user() && !!this.server().trim())) &&
      !!this.name().trim(),
  );

  readonly progress = computed(() => {
    const state = this.session.state();
    const step = state?.step;
    const own = step === 'downloading' || step === 'starting';
    const at = own || step === 'checking' ? 1 : step === 'approve' ? 2 : 0;
    return (['network', 'server', 'account'] as const).map((key, i) => ({
      key,
      done: i < at,
      running: i === at,
      label: key === 'server' && own ? step : key,
      pct: state?.pct ?? 0,
    }));
  });

  ngOnInit(): void {
    void this.session.search();
  }

  ngOnDestroy(): void {
    this.session.stop();
  }

  go(page: Page): void {
    this.chosenPage.set(page);
  }

  pickNetwork(ssid: string): void {
    if (ssid !== this.network()) this.password.set('');
    this.picked.set(ssid);
    this.go(ssid === OTHER || (!this.joined() && this.secure()) ? 'password' : 'check');
  }

  submit(event?: Event): void {
    event?.preventDefault();
    if (!this.complete()) return;
    this.chosenPage.set(null);
    const hidden = this.network() === OTHER;
    void this.session.send({
      cmd: 'setup',
      ...(this.host() ? { host: true as const } : { server: this.server().trim() }),
      lang: this.lang(),
      name: this.name().trim(),
      wifi:
        this.session.state()?.ethernet || this.joined()
          ? undefined
          : {
              ssid: hidden ? this.otherSsid() : this.network(),
              password: this.password() || undefined,
              hidden,
            },
    }, this.typed());
  }

  pickServer(choice: string): void {
    this.hostPicked.set(choice === 'host');
  }

  openAccount(event: Event): void {
    event.preventDefault();
    if (this.accountReady()) void this.session.openAccount(this.username().trim(), this.accountPassword());
  }

  /** Signed in nowhere else: the app goes on with the appliance's server. */
  finish(): void {
    void this.auth.switchToServer(this.session.hosted()!);
  }

  rescan(): void {
    void this.session.send({ cmd: 'scan' });
  }
}
