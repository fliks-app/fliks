import { DatePipe } from '@angular/common';
import { TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import { Component, computed, inject, input, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import type { Media } from '../../../core/services/api/media.service';
import type { PodcastEpisode } from '../../../core/services/api/podcast.models';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { CardActionsService } from '../../../core/services/card-actions.service';
import { MediaActionsController } from '../../../shared/utils/media-actions-controller';
import { openMediaMenu } from '../../../shared/utils/media-menu';
import { AuthService } from '../../../core/services/auth.service';
import { TvService } from '../../../core/services/tv.service';
import { remainingLabel } from '../../../core/utils/player.utils';
import { DetailHeroComponent } from '../../../shared/components/detail-hero/detail-hero';
import { DetailSectionComponent } from '../../../shared/components/detail-section/detail-section';
import { heroDesktopLayout } from '../../../shared/components/hero-base/hero-base';
import { formatDuration } from '../../music/music-utils';
import { MEDIA_DETAIL_HOST } from '../media-detail-host';
import { asPodcastMedia, episodeRequest, isNewEpisode } from './podcast-media';
import { PodcastRetentionDialogComponent } from './podcast-retention-dialog.component';

/** The page of a podcast show, rendered by the media detail page for the `podcast` kind. */
@Component({
  selector: 'app-podcast-page',
  imports: [DatePipe, TranslatePipe, TranslatePluralPipe, DetailHeroComponent, DetailSectionComponent, LucideDynamicIcon, PodcastRetentionDialogComponent],
  templateUrl: './podcast-page.component.html',
  host: { class: 'block' },
})
export class PodcastPageComponent {
  protected readonly icons = icons;

  /** The card handoff (list shape) until the full show lands. */
  readonly media = input.required<Media>();
  protected readonly desktop = heroDesktopLayout();

  private readonly detailHost = inject(MEDIA_DETAIL_HOST);
  private readonly player = inject(AudioPlayerService);
  private readonly translate = inject(TranslateService);
  private readonly auth = inject(AuthService);
  protected readonly isTv = inject(TvService).isTv;

  protected readonly podcast = computed(() => asPodcastMedia(this.media())?.podcast ?? null);
  protected readonly episodes = computed(() => this.podcast()?.episodes ?? []);
  protected readonly latest = computed(() => this.episodes().find((e) => e.hasFile) ?? null);
  protected readonly canManage = computed(() => this.auth.hasPermission('media.edit'));
  protected readonly canConfigure = computed(() => this.canManage() && !this.isTv());
  protected readonly monitoredLoading = this.detailHost.monitoredLoading;
  protected readonly retentionOpen = signal(false);
  private readonly now = Date.now();
  private readonly cardActions = inject(CardActionsService);
  private readonly activeEpisode = signal<PodcastEpisode | null>(null);
  private readonly episodeActions = new MediaActionsController({
    base: () => ({ mediaId: this.media().id, kind: 'podcast', level: 'item', itemId: this.activeEpisode()?.itemId }),
    facts: () => ({ isAdmin: this.auth.hasPermission('settings.access'), hasFiles: false, identified: true }),
  });
  protected readonly canAcquire = computed(() => !this.isTv() && this.episodeActions.rows().length > 0);

  protected openDownloadMenu(e: PodcastEpisode, anchor: HTMLElement): void {
    this.activeEpisode.set(e);
    openMediaMenu(this.cardActions, this.episodeActions.rows(), anchor, { title: e.title, imageUrl: null });
  }

  protected isPlaying(e: PodcastEpisode): boolean {
    return this.player.track()?.itemId === e.itemId && this.player.playing();
  }

  /** Pauses the episode loaded, else starts it from its saved position. */
  protected play(e: PodcastEpisode): void {
    if (!e.hasFile) return;
    if (this.player.track()?.itemId === e.itemId) return this.player.toggle();
    void this.player.play(episodeRequest(this.media(), e));
  }

  protected reload(): void {
    void this.detailHost.reload();
  }

  protected follow(): void {
    void this.detailHost.toggleMonitored();
  }

  protected isNew(e: PodcastEpisode): boolean {
    return isNewEpisode(e, this.now);
  }

  protected percent(e: PodcastEpisode): number {
    return e.durationSeconds ? Math.min(100, Math.round((e.positionSeconds / e.durationSeconds) * 100)) : 0;
  }

  /** Time left of a started episode, else its length. */
  protected timeLabel(e: PodcastEpisode): string | null {
    if (!e.durationSeconds) return null;
    if (!e.played && e.positionSeconds > 0) return remainingLabel(e.durationSeconds - e.positionSeconds, this.translate);
    return formatDuration(e.durationSeconds);
  }
}
