import { Component, computed, inject, signal } from '@angular/core';
import { DatePipe, DecimalPipe } from '@angular/common';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import {
  PlayerSettings,
  PlayerSettingsService,
} from '../../../core/services/player-settings.service';
import { BrowserDeviceProfileService } from '../../../core/services/browser-device-profile.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';
import { DeviceService } from '../../../core/services/device.service';
import { UsersApiService } from '../../../core/services/api/users-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { persistOnChange } from '../../../core/utils/persist-on-change';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { AUDIO_SELECTION_MODE_OPTIONS, LANGUAGE_CODE_OPTIONS } from '../playback-options';
import { QualityManagerService } from '../../../core/services/quality-manager.service';
import { MANUAL_RUN, SpeedTestService } from '../../../core/services/speed-test.service';
import { LocalizeLanguagePipe } from '../../../core/pipes/localize-language.pipe';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { PREAMP_STEPS, REPLAY_GAINS } from '../../../core/services/audio-player/replay-gain';
import { CROSSFADE_MAX_S } from '../../../core/services/audio-player/crossfade';

@Component({
  selector: 'app-player-settings',
  imports: [
    DatePipe,
    DecimalPipe,
    FormsModule,
    TranslatePipe,
    LocalizeLanguagePipe,
    ToggleFieldComponent,
    SelectFieldComponent, LucideDynamicIcon,
  ],
  templateUrl: './player-settings.html',
})
export class PlayerSettingsPageComponent {
  protected readonly icons = icons;

  private readonly ps = inject(PlayerSettingsService);
  private readonly deviceProfile = inject(BrowserDeviceProfileService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly device = inject(DeviceService);
  private readonly usersApi = inject(UsersApiService);
  private readonly auth = inject(AuthService);
  private readonly quality = inject(QualityManagerService);
  protected readonly speedTest = inject(SpeedTestService);
  protected readonly audio = inject(AudioPlayerService);
  protected readonly replayGains = REPLAY_GAINS;
  protected readonly preampSteps = PREAMP_STEPS;
  protected readonly crossfadeMax = CROSSFADE_MAX_S;

  readonly languageOptions = LANGUAGE_CODE_OPTIONS;
  readonly audioModeOptions = AUDIO_SELECTION_MODE_OPTIONS;

  private readonly initial = this.ps.get();
  readonly preferredAudioLanguage = signal(this.initial.preferredAudioLanguage);
  readonly audioSelectionMode = signal<PlayerSettings['audioSelectionMode']>(
    this.initial.audioSelectionMode,
  );
  readonly rememberAudioSelections = signal(this.initial.rememberAudioSelections);
  readonly forceDisableHdr = signal(this.initial.forceDisableHdr);
  readonly showEcoQualities = signal(this.initial.showEcoQualities);
  readonly autoSkipIntro = signal(this.initial.autoSkipIntro);
  readonly autoPlayNext = signal(this.initial.autoPlayNext);
  readonly backgroundAudio = signal(this.initial.backgroundAudio);
  readonly landscapeOnOpen = signal(this.initial.landscapeOnOpen);
  readonly avoidNotch = signal(this.initial.avoidNotch);
  readonly edlEnabled = signal(this.auth.user()?.edlEnabled ?? true);
  readonly edlAutoSkip = signal(this.auth.user()?.edlAutoSkipCommercials !== false);
  readonly showBackgroundAudio =
    (this.device.isAndroidNative() || this.device.isIosNative()) && !this.device.isTv();
  // Shortest screen side, not the viewport: stays a phone when held in landscape.
  readonly showLandscapeOnOpen =
    this.showBackgroundAudio && Math.min(screen.width, screen.height) < 600;
  readonly autoSpeedTest = signal(this.initial.autoSpeedTest);
  readonly isTv = this.device.isTv;
  /** Bumped after each run so the stored estimate is read again. */
  private readonly measured = signal(0);
  readonly estimate = computed(() => {
    this.measured();
    const at = this.quality.bandwidthStoredAt();
    return at === null ? null : { mbps: Math.round(this.quality.startBandwidthEstimate() / 1e6), at };
  });
  readonly showHdrToggle = signal(this.deviceProfile.hardwareSupportsHdr);

  constructor() {
    persistOnChange(
      () => ({
        preferredAudioLanguage: this.preferredAudioLanguage(),
        audioSelectionMode: this.audioSelectionMode(),
        rememberAudioSelections: this.rememberAudioSelections(),
        forceDisableHdr: this.forceDisableHdr(),
        showEcoQualities: this.showEcoQualities(),
        autoSkipIntro: this.autoSkipIntro(),
        autoPlayNext: this.autoPlayNext(),
        backgroundAudio: this.backgroundAudio(),
        landscapeOnOpen: this.landscapeOnOpen(),
        autoSpeedTest: this.autoSpeedTest(),
        avoidNotch: this.avoidNotch(),
      }),
      // Spread first: other pages own fields of this store.
      (values) => this.ps.save({ ...this.ps.get(), ...values }),
    );
  }

  async measureSpeed(): Promise<void> {
    const result = await this.speedTest.measure(MANUAL_RUN);
    if ('error' in result && result.error !== 'aborted') {
      this.toast.error(this.translate.instant(`playback_settings.speed_test_${result.error}`));
    }
    this.measured.update((n) => n + 1);
  }

  async onEdlEnabledChange(value: boolean): Promise<void> {
    this.edlEnabled.set(value);
    const user = this.auth.user();
    if (!user) return;
    try {
      await this.usersApi.update(user.id, { edlEnabled: value });
      this.auth.patchUser({ edlEnabled: value });
      this.toast.success(this.translate.instant('playback_settings.player_edl_saved'));
    } catch {
      this.edlEnabled.set(user.edlEnabled ?? true);
    }
  }

  async onEdlAutoSkipChange(value: boolean): Promise<void> {
    this.edlAutoSkip.set(value);
    const user = this.auth.user();
    if (!user) return;
    try {
      await this.usersApi.update(user.id, { edlAutoSkipCommercials: value });
      this.auth.patchUser({ edlAutoSkipCommercials: value });
      this.toast.success(this.translate.instant('playback_settings.player_edl_saved'));
    } catch {
      this.edlAutoSkip.set(user.edlAutoSkipCommercials !== false);
    }
  }

  async clearAudioSelections() {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('playback_settings.player_clear_saved'),
      message: this.translate.instant('playback_settings.player_clear_saved_confirm'),
      confirmLabel: this.translate.instant('common.clear'),
      variant: 'danger',
    });
    if (!confirmed) return;
    this.ps.clearRememberedAudioTracks();
    this.toast.success(this.translate.instant('common.selections_cleared'));
  }
}
