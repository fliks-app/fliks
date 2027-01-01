import {
  Component,
  computed,
  signal,
  inject,
  OnInit,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { DEFAULT_LOCALE } from '../../../core/constants/app-locale';
import { FULL_ACCESS } from '../../../core/permissions';
import { AuthService } from '../../../core/services/auth.service';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { ToastService } from '../../../core/services/toast.service';
import { SetupChecklistComponent } from '../../../shared/components/setup-checklist/setup-checklist';
import {
  METADATA_LANGUAGE_OPTIONS,
  metadataRegionOptions,
} from '../../../core/constants/metadata-locale';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';

@Component({
  selector: 'app-general-settings',
  imports: [LoadFailedComponent, TvSelectDirective, FormsModule, TranslatePipe, SetupChecklistComponent],
  templateUrl: './general.html',
})
export class GeneralSettingsComponent implements OnInit {
  private readonly api = inject(SettingsApiService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);

  readonly loading = signal(true);
  readonly loadFailed = signal(false);

  // Server
  readonly publicUrl = signal('');
  protected readonly canSetPublicUrl = inject(AuthService).hasPermission(FULL_ACCESS);
  readonly usersPublicMode = signal('everyone');
  readonly savingServer = signal(false);

  // Network
  readonly trustedProxies = signal('');
  readonly savingNetwork = signal(false);

  // Metadata language + region
  readonly metadataLanguage = signal('en');
  readonly metadataRegion = signal('US');
  readonly savingMetadataLanguage = signal(false);
  readonly metadataLanguageOptions = METADATA_LANGUAGE_OPTIONS;
  readonly metadataRegionOptions = metadataRegionOptions(this.translate.currentLang() ?? DEFAULT_LOCALE);

  // Automation
  readonly autoDetectMarkersOnImport = signal('true');
  readonly autoGenerateSpritesOnImport = signal('true');
  readonly companionFileExtensions = signal('');
  readonly savingAutomation = signal(false);

  // Watch party voice
  readonly partyIceServers = signal('');
  readonly savingParty = signal(false);

  // Kobo
  readonly koboStoreProxy = signal('false');
  readonly savingKobo = signal(false);

  ngOnInit(): void {
    void this.load();
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.loadFailed.set(false);
    try {
      const map = await this.api.getAll(true);
      this.publicUrl.set(map['public_url'] ?? '');
      this.usersPublicMode.set(map['users_public_mode'] ?? 'everyone');
      this.trustedProxies.set(parseProxyList(map['trusted_proxies']));
      this.metadataLanguage.set(map['metadata_language'] ?? 'en');
      this.metadataRegion.set(map['metadata_region'] ?? 'US');
      this.partyIceServers.set(map['party_voice_ice_servers'] ?? '');
      this.koboStoreProxy.set(map['kobo_store_proxy'] === 'true' ? 'true' : 'false');
      this.autoDetectMarkersOnImport.set(map['markers_auto_detect_on_import'] ?? 'true');
      this.autoGenerateSpritesOnImport.set(map['sprites_auto_generate_on_import'] ?? 'true');
      this.companionFileExtensions.set(
        map['companion_file_extensions'] ??
        '.nfo,.srt,.ass,.ssa,.sub,.idx,.vtt,.sup,.txt,.jpg,.jpeg,.png,.tbn,.nfo-orig,.edl',
      );
    } catch {
      this.loadFailed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  async saveNetwork() {
    this.savingNetwork.set(true);
    try {
      const lines = this.trustedProxies().split(/[\s,]+/).filter(Boolean);
      await this.api.setBulk({ trusted_proxies: lines.length ? JSON.stringify(lines) : '' });
      this.toast.success(this.translate.instant('settings.general.saved'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.savingNetwork.set(false);
    }
  }

  async saveServer() {
    this.savingServer.set(true);
    try {
      await this.api.setBulk({
        public_url: this.publicUrl(),
        users_public_mode: this.usersPublicMode(),
      });
      this.toast.success(this.translate.instant('settings.general.saved'));
    } catch { /* interceptor */ } finally { this.savingServer.set(false); }
  }

  async saveMetadataLanguage() {
    this.savingMetadataLanguage.set(true);
    try {
      await this.api.setBulk({
        metadata_language: this.metadataLanguage(),
        metadata_region: this.metadataRegion(),
      });
      this.toast.success(this.translate.instant('settings.general.saved'));
    } catch { /* interceptor */ } finally { this.savingMetadataLanguage.set(false); }
  }

  async saveAutomation() {
    this.savingAutomation.set(true);
    try {
      await this.api.setBulk({
        markers_auto_detect_on_import: this.autoDetectMarkersOnImport(),
        sprites_auto_generate_on_import: this.autoGenerateSpritesOnImport(),
        companion_file_extensions: this.companionFileExtensions(),
      });
      this.toast.success(this.translate.instant('settings.general.saved'));
    } catch { /* interceptor */ } finally { this.savingAutomation.set(false); }
  }

  async saveParty() {
    this.savingParty.set(true);
    try {
      await this.api.setBulk({ party_voice_ice_servers: this.partyIceServers().trim() });
      this.toast.success(this.translate.instant('settings.general.saved'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.savingParty.set(false);
    }
  }

  async saveKobo() {
    this.savingKobo.set(true);
    try {
      await this.api.setBulk({ kobo_store_proxy: this.koboStoreProxy() });
      this.toast.success(this.translate.instant('settings.general.saved'));
    } catch { /* interceptor */ } finally { this.savingKobo.set(false); }
  }
}

function parseProxyList(raw: string | null | undefined): string {
  try {
    const list: unknown = JSON.parse(raw ?? '');
    return Array.isArray(list) ? list.join('\n') : '';
  } catch {
    return '';
  }
}
