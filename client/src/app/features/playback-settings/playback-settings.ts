import { Component, computed, inject } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { MusicSettingsComponent } from './music-settings/music-settings';
import { PlayerSettingsPageComponent } from './player-settings/player-settings';
import { SubtitleSettingsPageComponent } from './subtitle-settings/subtitle-settings';

const TABS = ['video', 'subtitles', 'music'] as const;

/** How this device plays: one tab per kind of content, held in `?tab=`. */
@Component({
  selector: 'app-playback-settings',
  imports: [RouterLink, TranslatePipe, PlayerSettingsPageComponent, SubtitleSettingsPageComponent, MusicSettingsComponent],
  templateUrl: './playback-settings.html',
})
export class PlaybackSettingsPageComponent {
  protected readonly tabs = TABS;
  private readonly query = toSignal(inject(ActivatedRoute).queryParamMap);
  protected readonly tab = computed(() => TABS.find((t) => t === this.query()?.get('tab')) ?? 'video');
}
