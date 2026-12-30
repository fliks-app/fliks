import { Injectable, computed, effect, inject, untracked } from '@angular/core';
import { CastService } from './cast.service';
import { CastPlayerService } from './cast-player.service';
import { inIntroRange, parseAudioIndex } from '../utils/player.utils';
import { TranslateService } from '@ngx-translate/core';
import { PlaybackOption, PlaybackOutput, PlaybackSnapshot, PlaybackSync } from './playback/playback-output';
import { PlaybackSession } from './playback/playback-session';
import { PartyService } from './party/party.service';
import { CAST_DRIFT_IGNORE_S, CAST_SEEK_COOLDOWN_MS } from './party/party-drift';
import { CastSettingsService, CastSubtitleStyle } from './cast-settings.service';
import { PlaybackQueueService } from './playback-queue.service';

/** The Chromecast receiver as a playback output: a pass-through facade to CastService + CastPlayerService. */
@Injectable({ providedIn: 'root' })
export class CastPlaybackTarget implements PlaybackOutput {
  private readonly cast = inject(CastService);
  private readonly cp = inject(CastPlayerService);
  private readonly translate = inject(TranslateService);
  private readonly queue = inject(PlaybackQueueService);
  private readonly castSettings = inject(CastSettingsService);
  private readonly session = inject(PlaybackSession);
  private readonly party = inject(PartyService);

  readonly buffering = this.cast.buffering;
  readonly duration = this.cast.duration;
  readonly isConnected = this.cast.isConnected;
  readonly sessionId = () => this.cp.liveSessionId() ?? undefined;
  readonly reportsHere = () => this.cp.landed && !this.cp.controlOnly() && this.cast.receiverPlays(this.cp.mediaFileId());
  readonly audioStreamIndex = () => this.cp.activeAudioStreamIndex() ?? null;
  readonly paused = this.cast.isPaused;
  readonly uiPaused = this.cast.isPaused;
  readonly ended = this.cast.ended;
  readonly seekLocked = computed(() => false);
  readonly position = this.cast.currentTime;
  snapshot(): PlaybackSnapshot | null {
    const fileId = this.cp.mediaFileId();
    const { mediaId, episodeId } = this.item();
    if (!fileId || !mediaId) return null;
    return {
      item: { fileId, mediaId, episodeId },
      position: this.position(),
      paused: this.paused(),
      tracks: { fileId, audioStreamIndex: this.cp.activeAudioStreamIndex(), subtitleId: this.cp.activeSubtitleId() },
    };
  }
  /** Not while a LOAD is in flight: a party applied to the old media would be undone when the new one starts. */
  readonly ready = computed(
    () => this.cast.isConnected() && this.cp.hasMedia() && !this.cp.reloading() && this.cast.duration() > 0,
  );
  readonly item = computed(() => ({ mediaId: this.cp.mediaId(), episodeId: this.cp.episodeId() }), {
    equal: (a, b) => a.mediaId === b.mediaId && a.episodeId === b.episodeId,
  });
  readonly sync: PlaybackSync = { slackS: CAST_DRIFT_IGNORE_S, drift: { ignoreS: CAST_DRIFT_IGNORE_S, cooldownMs: CAST_SEEK_COOLDOWN_MS } };
  readonly muted = this.cast.muted;
  readonly volume = this.cast.volume;
  readonly hasMedia = this.cp.hasMedia;
  readonly spriteUrl = this.cp.spriteUrl;
  readonly spriteMetadata = this.cp.spriteMetadata;
  readonly availableSubtitles = this.cp.availableSubtitles;
  readonly availableAudioTracks = this.cp.availableAudioTracks;
  /** Same second line as a remote target: one eco rung per height would
   *  otherwise show the same label twice. */
  readonly availableQualities = computed<PlaybackOption[]>(() =>
    this.cp.availableQualities().map((q) => ({
      id: q.id,
      label: q.label,
      sub: q.lowBandwidth ? this.translate.instant('player.low_bandwidth') : undefined,
      lowBandwidth: q.lowBandwidth,
    })),
  );
  readonly activeSubtitleId = this.cp.activeSubtitleId;
  readonly activeAudioTrackId = this.cp.activeAudioTrackId;
  readonly activeQualityId = this.cp.activeQualityId;

  readonly subtitleStyle = computed(() => this.castSettings.settings().subtitleStyle);

  setSubtitleStyle(style: CastSubtitleStyle): void {
    this.castSettings.save({ ...this.castSettings.get(), subtitleStyle: style });
    void this.cast.setTextTrackStyle(style);
  }

  seek(time: number): void {
    this.cast.seek(time);
  }

  play(): void {
    this.cast.play();
  }

  pause(): Promise<void> {
    this.cast.pause();
    return Promise.resolve();
  }

  setVolume(level: number): void {
    this.cast.setVolume(level);
  }

  toggleMute(): void {
    this.cast.toggleMute();
  }

  togglePlayPause(): void {
    this.cast.togglePlayPause();
  }

  selectSubtitle(sub: PlaybackOption | null): void {
    void this.cp.selectSubtitle(sub?.id ?? null);
  }

  selectAudio(track: PlaybackOption | null): void {
    if (!track) return;
    this.cp.activeAudioTrackId.set(track.id);
    this.cp.changeAudio(parseAudioIndex(track.id));
  }

  selectQuality(quality: PlaybackOption): void {
    if (quality.id === this.cp.activeQualityId()) return;
    this.cp.changeQuality(quality.id);
  }

  async selectAudioById(trackId: string): Promise<void> {
    const idx = parseAudioIndex(trackId);
    if (Number.isNaN(idx)) {
      console.warn('[remote] cast cannot resolve audio track', trackId);
      return;
    }
    await this.cp.changeAudio(idx);
  }

  async selectSubtitleById(id: string | null): Promise<void> {
    await this.cp.selectSubtitle(id);
  }

  selectQualityById(id: string): Promise<void> {
    return this.cp.changeQuality(id);
  }

  readonly canSetVolume = computed(() => true);
  readonly timeline = this.cp.timeline;
  readonly skipCue = computed<{ labelKey: string } | null>(() =>
    inIntroRange(this.cp.timeline().intro, this.cast.currentTime()) ? { labelKey: 'player.skip_intro' } : null,
  );
  readonly isStarting = computed(() => false);
  /** Connected with nothing loaded, e.g. after a stop: the bar names no media. */
  readonly isIdle = computed(() => this.cast.isConnected() && !this.cp.hasMedia());
  readonly targetOffline = computed(() => false);
  /** A receiver is started by the sender's own gesture, so this cannot arise. */
  readonly autoplayBlocked = computed(() => false);

  skip(): void {
    const intro = this.cp.timeline().intro;
    if (intro) this.cast.seek(intro.endSeconds);
  }

  private readonly next = computed(() => (this.cp.mediaId() ? this.queue.upNext() : null));
  readonly canPlayNext = computed(() => this.next() !== null);

  /** Every LOAD starts an item, a replay of the same one too. */
  private readonly itemStartEffect = effect(() => {
    this.cp.loads();
    const item = this.item();
    untracked(() => {
      if (item.mediaId) void this.queue.itemStartsUnloaded(item, () => this.item() === item);
    });
  });

  private held = false;
  private readonly goneEffect = effect(() => {
    const has = this.cp.hasMedia();
    if (this.held && !has) untracked(() => this.session.castMediaGone());
    this.held = has;
  });

  /** Solo auto-next; a party host's end goes through the party's `ended` intent. */
  private readonly endedEffect = effect(() => {
    if (!this.cast.ended()) return;
    untracked(() => {
      if (this.party.drives() || !this.queue.autoplayNext() || !this.canPlayNext()) return;
      this.playNext(true);
    });
  });

  /** The receiver skips and picks the next episode itself; it needs the ranges and whether one follows. */
  private readonly cuesEffect = effect(() => {
    if (!this.cast.isConnected() || !this.cp.hasMedia()) return;
    const { intro, outro } = this.cp.timeline();
    const next = this.next();
    this.cast.sendFliks({
      kind: 'cues',
      fileId: this.cp.mediaFileId(),
      intro,
      outro,
      hasNext: next !== null,
      labels: {
        intro: this.translate.instant('player.skip_intro'),
        next: this.translate.instant(next?.episodeId != null ? 'player.next_episode' : 'player.play_next'),
        introHint: this.translate.instant('cast.receiver.intro_hint'),
        nextHint: this.translate.instant('cast.receiver.next_hint'),
      },
    });
  });

  private readonly nextRequest = this.cast.nextRequested$.subscribe(() => {
    if (!this.canPlayNext()) return;
    // In a party the server owns what plays next.
    if (this.party.drives()) this.session.command({ type: 'next' });
    else this.playNext();
  });

  playNext(auto = false): void {
    if (!this.canPlayNext()) {
      console.warn('[cast-playback-target] playNext with nothing queued');
      return;
    }
    const item = this.item();
    void this.queue.nextPlayable(auto).then(async (next) => {
      // Stopped, disconnected or moved on while the file was looked up.
      if (!next || next === 'superseded' || this.item() !== item || !this.cast.isConnected()) return;
      const settle = this.queue.leaving(item);
      let loaded = false;
      try {
        await this.session.play(
          { fileId: next.mediaFileId, mediaId: next.item.mediaId, episodeId: next.item.episodeId },
          // A queued title resumes where it was left.
          { fromStart: next.item.queueRow == null, expand: false },
        );
        loaded = true;
      } finally {
        settle(loaded);
      }
    });
  }

  /** Stop the media but stay on the device: the session outlives it, and the
   *  top-bar chip is how you come back to it. */
  stopPlayback(): void {
    // The receiver must keep a stream for the party to drive: stopping leaves the cast instead.
    if (this.party.drives()) return this.disconnect();
    this.cp.stop();
  }

  /** Leave the device. Ends the Cast session, which stops the receiver with it. */
  disconnect(): void {
    this.cp.leave();
  }
}
