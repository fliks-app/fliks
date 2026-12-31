import { Component, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { CROSSFADE_MAX_S } from '../../../core/services/audio-player/crossfade';
import { PREAMP_STEPS, REPLAY_GAINS } from '../../../core/services/audio-player/replay-gain';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';

@Component({
  selector: 'app-music-settings',
  imports: [TranslatePipe, SelectFieldComponent],
  templateUrl: './music-settings.html',
})
export class MusicSettingsComponent {
  protected readonly audio = inject(AudioPlayerService);
  protected readonly replayGains = REPLAY_GAINS;
  protected readonly preampSteps = PREAMP_STEPS;
  protected readonly crossfadeMax = CROSSFADE_MAX_S;
}
