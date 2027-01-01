import { Injectable, computed, inject, untracked } from '@angular/core';
import { homeOf } from '../../core/utils/app-urls';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { LikesApiService } from '../../core/services/api/likes-api.service';
import { DeviceService } from '../../core/services/device.service';
import { NavbarService } from '../../core/services/navbar.service';
import { NotificationLike } from '../../core/services/notification-like';
import { PlayerSettingsService } from '../../core/services/player-settings.service';
import { PlayerStateService } from '../../core/services/player-state.service';
import { OfflinePlaybackSyncService } from '../../core/services/offline-playback-sync.service';
import { PlaybackQueueService, type QueueItem } from '../../core/services/playback-queue.service';
import { ToastService } from '../../core/services/toast.service';
import { PlaybackAccess, type PlaybackMedia } from '../../core/services/playback/playback-access';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { PartyService } from '../../core/services/party/party.service';
import { PlaybackHeartbeat } from '../../core/services/playback/playback-heartbeat';
import { NativePlayer } from '../../core/plugins/native-player.plugin';
import { videoFinished } from '../../core/utils/player.utils';

export interface QueueHost {
  media(): PlaybackMedia | null;
  mediaId(): number;
  mediaFileId(): number;
  episodeId(): number | undefined;
  preRollActive(): boolean;
  hasEngine(): boolean;
  engineDuration(): number | undefined;
  duration(): number;
  served(): boolean;
  setBackdropUrl(url: string): void;
  /** Switches the open engine to another file; false when the switch did not run to its end. */
  reloadForEpisode(mediaFileId: number, mediaId: number, episodeId: number | undefined): Promise<boolean>;
  /** Leaves the player for the page that opened it. */
  close(): void;
}

/** What plays next: the playback queue (playlist or series), the notification controls,
 *  auto-advance at the end of a stream, and the in-place switch to another item. */
@Injectable()
export class QueueController {
  private readonly queue = inject(PlaybackQueueService);
  private readonly session = inject(PlaybackSession);
  private readonly state = inject(PlayerStateService);
  private readonly playerSettings = inject(PlayerSettingsService);
  private readonly device = inject(DeviceService);
  private readonly offlineSync = inject(OfflinePlaybackSyncService);
  private readonly heartbeat = inject(PlaybackHeartbeat);
  private readonly playbackAccess = inject(PlaybackAccess);
  private get access() {
    return this.playbackAccess.current();
  }
  private readonly navbar = inject(NavbarService);
  private readonly router = inject(Router);
  private readonly toast = inject(ToastService);
  private readonly party = inject(PartyService);
  private readonly translate = inject(TranslateService);
  private host!: QueueHost;

  readonly notificationLike = new NotificationLike(inject(LikesApiService));

  /** Nothing follows a pre-roll: it chains to the main item on its own. */
  readonly upNext = computed<QueueItem | null>(() => (this.host.preRollActive() ? null : this.queue.upNext()));

  /** An episode reads "next episode"; a queue that moves to a movie reads the generic "play next". */
  readonly nextLabelKey = computed(() =>
    this.upNext()?.episodeId != null ? 'player.next_episode' : 'player.play_next',
  );

  /** The queue panel: the waiting queue rows, then the context. */
  readonly queueItems = computed(() => [...this.queue.waiting(), ...this.queue.items()]);
  /** Position of the playing item in it, -1 while a queue row plays. */
  readonly queueIndex = computed(() => (this.queue.onContext() ? this.queue.waiting().length + this.queue.index() : -1));
  private readonly hasPrevious = computed(() => this.queue.onContext() && this.queue.index() > 0);

  /** Guards {@link advance} against re-entry while a switch resolves. */
  private advancing = false;

  attach(host: QueueHost): void {
    this.host = host;
  }

  trackNotificationLike(): void {
    if (!this.access.allows().library) return;
    const mediaId = this.host.mediaId();
    const episodeId = this.host.episodeId();
    if (!this.device.isAndroidNative() || !this.playerSettings.settings().backgroundAudio) return;
    untracked(() => void this.notificationLike.track(mediaId, episodeId));
  }

  syncNotificationNav(): void {
    const hasNext = this.upNext() !== null;
    const hasPrevious = !this.host.preRollActive() && this.hasPrevious();
    const liked = this.notificationLike.liked();
    // Nothing to step through (a film alone): ±10 s instead.
    const seekButtons = !this.queue.active() && !hasNext;
    if (this.device.isAndroidNative() || this.device.isIosNative()) {
      NativePlayer.setQueueNav({ hasPrevious, hasNext, liked, seekButtons }).catch(() => {});
    }
  }

  /** Advances at the natural end of a stream, or closes the player when nothing follows. Never while an error
   *  card is up: a mid-stream failure must not be mistaken for an end and skip the item. */
  autoAdvance(): void {
    if (!this.state.ended()) return;
    if (this.state.error()) return;
    // Acted on once per end: a queue that changes afterwards must not start anything.
    untracked(() => {
      if (!this.upNext()) {
        // A pre-roll chains to the main item, a party's server picks what plays next, and a switch in flight ends on its own.
        if (!this.advancing && !this.host.preRollActive() && !this.session.partyActive()) this.host.close();
        return;
      }
      if (this.queue.autoplayNext()) void this.advance(true);
    });
  }

  /** Hands the playing item to the queue, which follows it or builds its series context. */
  itemStarted(): void {
    this.queue.itemStarts(
      { mediaId: this.host.mediaId(), episodeId: this.host.episodeId() },
      this.host.media(),
      this.host.served(),
    );
  }

  private duration(): number {
    return this.session.output()?.duration() || this.host.engineDuration() || this.host.duration() || 0;
  }

  /** Marks the playing item watched and holds it so: the beats that follow must not report it unfinished. */
  markCurrentComplete(): void {
    if (!this.host.mediaId() || this.host.preRollActive()) return;
    const dur = this.duration();
    if (dur <= 0) return;
    this.offlineSync.queue({
      mediaId: this.host.mediaId(),
      mediaFileId: this.host.mediaFileId(),
      episodeId: this.host.episodeId(),
      positionSeconds: dur,
      durationSeconds: dur,
    });
    this.heartbeat.holdWatched(this.host.mediaFileId(), this.host.episodeId(), dur);
  }

  /** Plays {@link upNext} in place, skipping playlist items whose file is unavailable.
   *  Offline and Cast remount instead: their source is not a re-negotiable local stream. */
  async advance(auto = false): Promise<void> {
    // In a party the server owns what plays next: only a manual press asks it.
    if (this.session.partyActive()) {
      if (!auto) this.session.command({ type: 'next' });
      return;
    }
    if (this.advancing) return;
    if (!this.upNext()) {
      console.warn('[player] advance: no next item in the queue');
      return;
    }
    this.advancing = true;
    let left = false;
    try {
      // A film skipped short of its end keeps its resume point; an episode counts as watched.
      const position = this.session.output()?.position() ?? 0;
      if (auto || this.host.episodeId() || videoFinished(position, this.duration())) this.markCurrentComplete();
      const outgoing = this.queue.playing();
      const next = await this.queue.nextPlayable(auto);
      // What took over is neither loaded over nor closed on.
      if (next === 'superseded') return;
      if (!next) {
        // With autoplay off for what is left, the viewer stays.
        // The credits countdown leaves a title still playing alone.
        if (auto && this.state.ended() && (this.queue.autoplayNext() || !this.upNext())) this.host.close();
        return;
      }
      const settle = this.queue.leaving(outgoing);
      try {
        left = await this.loadItem(next.item, next.mediaFileId);
      } finally {
        settle(left);
      }
    } finally {
      // A manual Next that opened nothing leaves the viewer here; an automatic one leaves from the end.
      if (!left && !auto) this.heartbeat.releaseWatched();
      this.advancing = false;
    }
  }

  /** Loads the item a party switched to, counting the one it ends as watched; false when it cannot be opened. */
  async openPartyItem(item: { mediaId: number; mediaFileId: number | null; episodeId: number | null }): Promise<boolean> {
    this.queue.syncTo(item.mediaId, item.episodeId ?? undefined);
    const queueItem: QueueItem = {
      mediaId: item.mediaId,
      mediaFileId: item.mediaFileId ?? undefined,
      episodeId: item.episodeId ?? undefined,
      title: '',
    };
    const mediaFileId = await this.queue.resolveFileId(queueItem);
    if (mediaFileId == null) {
      this.toast.error(this.translate.instant('player.next_unavailable'));
      return false;
    }
    if (this.state.ended()) this.markCurrentComplete();
    return this.loadItem(queueItem, mediaFileId);
  }

  /** The previous queue item, or the party's. */
  async playPrevious(): Promise<void> {
    if (this.session.partyActive()) this.session.command({ type: 'prev' });
    else if (this.hasPrevious()) await this.playQueueItem(this.queueIndex() - 1);
  }

  /** Jumps to a queue item the user picked: unlike {@link advance} it does not mark the
   *  current item watched and does not skip. */
  async playQueueItem(index: number): Promise<void> {
    if (this.session.partyActive()) {
      this.session.command({ type: 'item', index });
      return;
    }
    if (this.advancing || this.host.preRollActive()) return;
    if (index === this.queueIndex()) return; // already playing it
    const item = this.queueItems()[index];
    if (!item) return;
    this.advancing = true;
    try {
      const playing = this.queue.playing();
      const mediaFileId = await this.queue.resolveFileId(item);
      // Another item took over while the file was looked up.
      if (this.queue.playing() !== playing) return;
      if (mediaFileId == null) {
        if (item.queueRow != null && mediaFileId === null) this.queue.hide(item.queueRow);
        this.toast.error(this.translate.instant('player.next_unavailable'));
        return;
      }
      await this.loadItem(item, mediaFileId);
    } finally {
      this.advancing = false;
    }
  }

  /** Loads a resolved item in place, or through a full remount for offline / Cast. */
  private async loadItem(item: QueueItem, mediaFileId: number): Promise<boolean> {
    // Clear the end-of-stream latch so a reload that no-ops can't re-trigger auto-advance.
    this.state.ended.set(false);

    const qp: Record<string, number> = { mediaId: item.mediaId };
    if (item.episodeId) qp['episodeId'] = item.episodeId;
    const partyId = this.party.party()?.id;
    if (partyId != null) qp['party'] = partyId;
    const sourceId = this.queue.sourceId();
    // Only a playlist queue is re-established from the URL; a series queue is
    // rebuilt from the loaded media, so it needs no param.
    if (this.queue.source() === 'playlist' && sourceId != null) {
      qp['playlistId'] = sourceId;
    }

    if (!this.session.isLocal()) {
      // A remount would close the player: the active output switches in place.
      await this.session.play(
        { fileId: mediaFileId, mediaId: item.mediaId, episodeId: item.episodeId },
        // A queued title resumes where it was left.
        { fromStart: item.queueRow == null, expand: false },
      );
      return true;
    }

    const canReloadInPlace =
      this.host.hasEngine() && this.host.served() && this.session.isLocal();
    if (canReloadInPlace) {
      // Match the incoming item's backdrop during the brief reload (the episode
      // still, else the media fanart) so it's not the outgoing frame.
      const backdrop = item.stillUrl ?? item.fanartUrl;
      if (backdrop) this.host.setBackdropUrl(backdrop);
      // replaceUrl + markAsBackNavigation keep both histories clear of the old
      // item so Back never reopens the player. Route reuse → no remount.
      // Off its page the player leaves the URL to the page on screen.
      if (!this.session.offPage()) {
        this.navbar.markAsBackNavigation();
        void this.router.navigate([this.access.playerPath, mediaFileId], { queryParams: qp, replaceUrl: true });
      }
      return this.host.reloadForEpisode(mediaFileId, item.mediaId, item.episodeId);
    }

    // Off its page the player's route opens anew, and Back returns to the page it covers.
    if (this.session.offPage()) {
      void this.router.navigate([this.access.playerPath, mediaFileId], { queryParams: qp });
      return true;
    }

    // Local copy / Cast fallback: detour through home to force a remount, as the router would reuse the component.
    void this.router
      .navigateByUrl(homeOf(this.router.url), { skipLocationChange: true })
      .then(() =>
        this.router.navigate([this.access.playerPath, mediaFileId], {
          queryParams: qp,
          replaceUrl: true,
        }),
      );
    return true;
  }
}
