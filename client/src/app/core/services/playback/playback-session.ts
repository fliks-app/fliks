import { EffectRef, Injectable, Injector, computed, effect, inject, signal, untracked } from '@angular/core';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import type { MusicTrackRequest } from '../audio-player/music-queue';
import { StreamingApiService } from '../api/streaming-api.service';
import { AirPlayService } from '../airplay.service';
import { AudioPlayerService } from '../audio-player/audio-player.service';
import { MusicCastOutput, type MusicCastState } from '../audio-player/music-cast-output';
import { CastPlaybackTarget } from '../cast-playback-target';
import { CastPlayerService } from '../cast-player.service';
import { CastService } from '../cast.service';
import { DeviceService } from '../device.service';
import { PartyService } from '../party/party.service';
import { PlaybackQueueService } from '../playback-queue.service';
import { FullPlayerState } from './full-player-state';
import { OffPagePlayer } from './off-page-player';
import { NowPlayingMetadataService } from './now-playing-metadata.service';
import type { Media } from '../api/media.service';
import { SessionSyncService } from '../session-sync.service';
import { RemotePlaybackTarget } from '../remote-playback-target';
import { deviceLabelText } from '../../utils/format-device-label';
import { isMediaKind, playsInAudioPlayer, videoKindOf } from '../../media-kinds';
import { sameTarget } from '../remote-target-id';
import { launchPickFor, type LaunchTracks } from '../track-manager.service';
import { PlaybackAccess } from './playback-access';
import { launchTracksToWire, RemoteService, snapshotFromWire, snapshotToWire } from '../remote.service';
import { ToastService } from '../toast.service';
import type { LocalOutput, MusicSnapshot, PlaybackOutput, PlaybackSnapshot, VideoHandoff } from './playback-output';

const CONNECT_WAIT_MS = 30_000;

/** What `play` opens: the identity of a file. Display metadata comes from `NowPlayingMetadataService`. */
export interface PlayItem {
  fileId: number;
  mediaId: number;
  episodeId?: number;
  /** The media when the caller already loaded it, so the output does not fetch it again. */
  media?: Media;
  /** Loading-screen backdrop of the local player, before its media has loaded. */
  backdropUrl?: string | null;
  streamInfo?: any;
  /** Where the caller knows playback stopped; a remote target and the cast receiver start there. */
  positionSeconds?: number;
  /** The cast receiver loads paused. */
  paused?: boolean;
  /** Picks made on the detail header; the target honours them once, whichever it is. */
  tracks?: LaunchTracks;
}

export interface PlayOptions {
  fromStart?: boolean;
  /** Extra player query params (e.g. `playlistId`). */
  query?: Record<string, number>;
  /** Open the player route on the item once it is sent to another output (default true). */
  expand?: boolean;
}

/** What the cast or remote output last held, by the kind of player it came from. */
type Away = { kind: 'video'; snapshot: PlaybackSnapshot } | { kind: 'music'; snapshot: MusicSnapshot };

export type OutputKind = 'local' | 'cast' | 'remote';

export type PlaybackCommand =
  | { type: 'toggle' }
  | { type: 'seek'; at: number }
  | { type: 'next' }
  | { type: 'prev' }
  | { type: 'item'; index: number }
  | { type: 'enqueue'; tracks: readonly MusicTrackRequest[]; where: 'next' | 'last' }
  | { type: 'queue'; tracks: readonly MusicTrackRequest[] };

/** `drives`: does a party drive that player; `external`: a start from outside the party, refused (and said) while one does. */
export type PartyQuery = { type: 'drives' } | { type: 'external' };
export type PartyPlayer = 'video' | 'audio';

/** Takes a command for the active party; false when it did not. */
export type PartyRouter = (c: PlaybackCommand | PartyQuery, player: PartyPlayer) => boolean;

/** Owns where playback is happening: which output is active and where transport commands go. */
@Injectable({ providedIn: 'root' })
export class PlaybackSession {
  // Resolved on first use, so injecting the session pulls in neither the targets nor the party.
  private readonly injector = inject(Injector);
  private readonly party = () => this.injector.get(PartyService);
  private readonly castSvc = () => this.injector.get(CastService);
  private readonly castPlayer = () => this.injector.get(CastPlayerService);
  private readonly audio = () => this.injector.get(AudioPlayerService);
  private readonly musicCast = () => this.injector.get(MusicCastOutput);
  private readonly remoteSvc = () => this.injector.get(RemoteService);
  private readonly router = () => this.injector.get(Router);
  private readonly sync = () => this.injector.get(SessionSyncService);

  private readonly local = signal<LocalOutput | null>(null);
  private moving: Promise<boolean> | null = null;
  private wasCasting = false;
  private wasAway = false;
  private watchReturns: EffectRef | null = null;
  /** What the cast or remote output last held: once it is gone, its own position reads nothing. */
  private away: Away | null = null;
  private readonly partyRouter = signal<PartyRouter | null>(null);
  /** File the output already holds, set by whoever opens the player route on it. */
  private opened = 0;

  readonly partyActive = computed(() => this.party().drives());

  /** The remote target while remoting, the cast receiver while connected, else the registered local output. */
  readonly output = computed<PlaybackOutput | null>(() => {
    const kind = this.kind();
    if (kind === 'remote') return this.injector.get(RemotePlaybackTarget);
    return kind === 'cast' ? this.injector.get(CastPlaybackTarget) : this.local();
  });

  private readonly fullPlayer = inject(FullPlayerState);
  private readonly offPagePlayer = inject(OffPagePlayer);
  /** This device's own video plays on a receiver, its page left: a bar stands for it. */
  readonly offPage = this.offPagePlayer.active;
  /** The video player is open on the account session's owner, with no device selected. */
  readonly viewing = computed(() => this.fullPlayer.open() === 'video' && this.fullPlayer.remote());

  readonly kind = computed<OutputKind>(() =>
    this.injector.get(RemotePlaybackTarget).isConnected() || this.viewing()
      ? 'remote'
      : this.injector.get(CastPlaybackTarget).isConnected()
        ? 'cast'
        : 'local',
  );
  /** The player family of what the selected device plays, from its own report; null before a report names it. */
  readonly remoteFamily = computed<'audio' | 'video' | null>(() => {
    const kind = this.remoteSvc().isRemoting() ? this.remoteSvc().targetState()?.mediaType : null;
    return kind ? (playsInAudioPlayer(kind) ? 'audio' : 'video') : null;
  });

  /** A video plays: in the open player, on the Cast receiver, or on the remote or observed device. */
  readonly videoPlaying = computed(() => {
    if (this.fullPlayer.open() === 'video' || this.offPage()) return true;
    if (this.kind() === 'cast') return !!this.playing();
    if (this.kind() === 'local' && !this.injector.get(RemotePlaybackTarget).isObserving()) {
      // Not observed while this device plays outside the shared session, yet Play would replace it there.
      const sync = this.sync();
      const held = sync.session();
      return !!held && !!sync.observableOwner() && !sync.isAudio(held) && !sync.isReading(held);
    }
    const media = this.remoteSvc().targetState()?.mediaType;
    return !!media && !playsInAudioPlayer(media);
  });

  /** What the open video route on another device does once that device moves on: `audio` hands over to the audio player,
   *  `none` closes; null follows the item. */
  readonly viewEnd = computed<'audio' | 'none' | null>(() => {
    if (this.remoteFamily() === 'audio') return 'audio';
    const sync = this.sync();
    // A claim in flight is replacing the view: closing it would cancel that navigation.
    if (!this.viewing() || sync.claimPending()) return null;
    const s = sync.session();
    if (!s || !sync.observedOwnerTargetId() || sync.isReading(s)) return 'none';
    if (sync.isAudio(s)) return 'audio';
    return s.item.mediaFileId ? null : 'none';
  });
  readonly isLocal = computed(() => this.kind() === 'local');

  /** Following the account session's owner while this device plays nothing itself or elsewhere. */
  readonly observing = computed(() => this.kind() === 'local' && this.injector.get(RemotePlaybackTarget).isObserving());

  /** Display metadata of what the cast, remote or observed output plays, or this device off its page; null otherwise or while loading. */
  readonly nowPlaying = inject(NowPlayingMetadataService).track(() => {
    const observing = this.observing();
    if (this.kind() === 'local' && !observing && !this.offPage()) return null;
    const music = this.musicCast();
    const playing = !observing && music.active() ? music.current() : null;
    if (playing) return { mediaId: playing.mediaId, itemId: playing.itemId };
    const { mediaId, episodeId, itemId } = (observing ? this.injector.get(RemotePlaybackTarget) : this.output())?.item() ?? {};
    return mediaId ? { mediaId, episodeId, itemId } : null;
  });

  /** Name of the device playing, null while local on its page and not observing one. */
  readonly deviceName = computed<string | null>(() => {
    const kind = this.kind();
    const translate = this.injector.get(TranslateService);
    if (kind === 'cast') {
      return this.castSvc().deviceName();
    }
    if (kind === 'local' && this.offPage()) {
      return this.injector.get(AirPlayService).deviceName() ?? translate.instant('remote.airplay_row');
    }
    if (kind !== 'remote' && !this.observing()) return null;
    const cast = this.remoteSvc().observedCast();
    if (cast) return cast;
    const t = this.remoteSvc().observedTarget();
    return t ? deviceLabelText(translate, t.userAgent, t.systemName, t.deviceName) : null;
  });

  constructor() {
    this.injector.get(PlaybackAccess).beforeSwitch(() => this.stop());
    this.remoteSvc().registerLoader('video', async (cmd) => {
      const s = snapshotFromWire(cmd);
      // Without a position on the wire the server's resume point applies, which the snapshot's 0 would hide.
      if (s) await this.openHere({ ...s.item, positionSeconds: cmd.positionSeconds, paused: s.paused, tracks: s.tracks });
    });
    this.sync().registerResumer('video', async ({ item, playing }, positionSeconds) => {
      if (!item.mediaFileId) return;
      await this.openHere({
        fileId: item.mediaFileId,
        mediaId: item.mediaId,
        episodeId: item.episodeId ?? undefined,
        positionSeconds,
        paused: !playing,
      });
    });
    // The one place a connect that nobody asked for (Android resume, the top-bar chip) lands.
    effect(() => {
      const casting = this.castSvc().isConnected();
      untracked(() => {
        if (casting === this.wasCasting) return;
        this.wasCasting = casting;
        if (casting) this.onCastConnected();
      });
    });
    // A session that outlived the renderer is rejoined as soon as a bridge hands its state back.
    effect(() => {
      if (this.castSvc().resumedState()) untracked(() => this.rejoin());
    });
    // An audio view follows an owner that now plays a video into the video player.
    effect(() => {
      if (this.fullPlayer.open() !== 'audio' || !this.fullPlayer.remote()) return;
      if (this.remoteSvc().isRemoting()) {
        if (this.remoteFamily() === 'video') untracked(() => this.openPlayer());
        return;
      }
      const sync = this.sync();
      const s = sync.session();
      const item = s && sync.videoItem(s);
      if (!s || !item || sync.isAudio(s) || sync.isReading(s) || !sync.observedOwnerTargetId()) return;
      untracked(() => this.viewObserved(item));
    });
  }

  /** The player registers its local output once its route is set up; the disposer only detaches that output. */
  attachLocal(o: LocalOutput): () => void {
    this.watchReturns ??= this.watchReturnsToLocal();
    this.local.set(o);
    if (this.takeBackOnAttach) {
      this.takeBackOnAttach = false;
      void this.moveTo('local');
    }
    return () => this.local.update((cur) => (cur === o ? null : cur));
  }

  /** The file this device itself is playing: none while another device has the playback. */
  playingHereFileId(): number | undefined {
    return this.isLocal() ? this.local()?.snapshot()?.item.fileId : undefined;
  }

  /** This device plays `fileId` with its page left. */
  playsOffPage(fileId: number): boolean {
    return this.offPage() && this.offPagePlayer.fileId() === fileId;
  }

  /** The party sync registers how it takes commands; the disposer only clears its own registration. */
  setPartyRouter(router: PartyRouter): () => void {
    this.partyRouter.set(router);
    return () => this.partyRouter.update((cur) => (cur === router ? null : cur));
  }

  /** The party's answer for a player; false when no party router is registered. */
  toParty(c: PlaybackCommand | PartyQuery, player: PartyPlayer): boolean {
    return this.partyRouter()?.(c, player) ?? false;
  }

  /** True when a party or a non-local output took the command; false leaves the local player to act on it. */
  command(c: PlaybackCommand): boolean {
    if (this.partyActive() && this.toParty(c, 'video')) return true;
    const o = this.output();
    if (!o || o === this.local()) return false;
    switch (c.type) {
      case 'toggle':
        o.togglePlayPause();
        return true;
      case 'seek':
        o.seek(c.at);
        return true;
      case 'next':
        o.playNext();
        return true;
      default:
        return false;
    }
  }

  /** Ends what plays: another output is left (a Cast session ends with its receiver), then this device's player closes. */
  stop(): void {
    const o = this.output();
    const local = this.local();
    if (o && o !== local) this.end(o);
    local?.disconnect();
  }

  /** The viewer ends what plays on `o`; a move to another device leaves it through {@link leave}. */
  end(o: PlaybackOutput): void {
    o.disconnect();
  }

  /** The receiver lost its media. An open player takes the title back and a move carries it; else playback is over. */
  castMediaGone(): void {
    if (!this.local() && !this.moving) this.injector.get(PlaybackQueueService).playerClosed();
  }

  private takeBackOnAttach = false;

  /** Brings playback back here; with no player mounted it opens one first, and an idle output is just released. */
  takeBack(): void {
    if (this.isLocal()) return;
    if (this.remoteFamily() === 'audio') {
      void this.takeAudioBack();
    } else if (this.local()) {
      void this.moveTo('local');
    } else if (this.playing()) {
      this.takeBackOnAttach = true;
      this.openPlayer();
    } else if (this.kind() === 'remote') {
      this.remoteSvc().selectTarget(null);
    } else {
      this.castSvc().disconnect();
    }
  }

  /** Whether the playing item can be loaded on `deviceId`; only a remote target can refuse it. */
  canMoveTo(kind: OutputKind, deviceId?: string): boolean {
    if (kind !== 'remote' || !deviceId) return true;
    if (!this.remoteSvc().allowed()) return false;
    if (this.transfersTo(deviceId)) return true;
    if (this.isLocal() && !this.local() && this.audio().holds()) return false;
    const fileId = this.output()?.snapshot()?.item.fileId;
    return !fileId || this.remoteSvc().canLoad(deviceId, fileId);
  }

  /** Whether a move to `deviceId` hands the account session over, which carries the queue: music held here,
   *  or a session this device follows. Video loads on the device directly. */
  transfersTo(deviceId: string): boolean {
    const sync = this.sync();
    const remote = this.remoteSvc();
    const s = sync.session();
    if (!s || !sync.canTransfer() || this.local() || this.viewing() || !remote.canLoad(deviceId, s.item.mediaFileId)) return false;
    if (!sync.parked() && s.owner.targetId && sameTarget(s.owner.targetId, deviceId)) return false;
    if (this.audio().holds()) return !this.toParty({ type: 'drives' }, 'audio');
    return sync.role() === 'observer' && this.isLocal();
  }

  /** The only handoff between outputs. False when refused (TV, nothing to hand over, a target that takes no load) or failed. */
  moveTo(kind: OutputKind, deviceId?: string): Promise<boolean> {
    if (this.injector.get(DeviceService).isTv() || !this.canMoveTo(kind, deviceId)) return Promise.resolve(false);
    if (this.moving) return this.moving;
    const from = this.kind();
    // Another device of the same kind is a switch too, not only another kind of output.
    const current = kind === 'remote' ? this.remoteSvc().selectedTargetId() : this.castSvc().connectedDeviceId();
    const switching = from !== 'local' && (from !== kind || (kind === 'remote' ? deviceId !== current : !!deviceId && deviceId !== current));
    const run =
      kind === 'local'
        ? this.toLocal()
        : kind === 'remote' && deviceId && this.transfersTo(deviceId)
          ? this.transfer(deviceId)
          : switching
          ? this.switchAway(kind, deviceId)
          : kind === 'cast'
            ? this.toCast(deviceId)
            : this.toRemote(deviceId);
    const settled = run
      .catch((err) => {
        console.error('[playback-session] moveTo failed', kind, err);
        return false;
      })
      .finally(() => {
        this.moving = null;
        this.closeOffPage();
      });
    this.moving = settled;
    return settled;
  }

  /** Playback moved to another output: nothing is left to play on without its page. */
  private closeOffPage(): void {
    if (this.offPage() && !this.isLocal()) this.offPagePlayer.close();
  }

  /** The device `play` loads on (`RemoteService.playTarget`); a party plays on this device or the output it drives. */
  playTarget(item: Pick<PlayItem, 'episodeId' | 'media'>): string | null {
    if (this.kind() === 'local' && this.partyActive()) return null;
    return this.remoteSvc().playTarget(item.media?.type ?? videoKindOf(!!item.episodeId));
  }

  /** A play of `item` started now stays on this device. */
  playsHere(item: Pick<PlayItem, 'episodeId' | 'media'>): boolean {
    return this.isLocal() && !this.playTarget(item);
  }

  /** Opens an item where this device's plays go: a remote device, the cast receiver, else the player route here. */
  async play(item: PlayItem, opts: PlayOptions = {}): Promise<OutputKind> {
    const kind = this.kind();
    const startAt = opts.fromStart ? 0 : undefined;
    const targetId = this.playTarget(item);
    if (targetId) {
      void this.remoteSvc().send(targetId, {
        action: 'load',
        mediaId: item.mediaId,
        mediaFileId: item.fileId,
        episodeId: item.episodeId,
        // The launcher's position, not the target's: a remote launch counts for whoever started it.
        positionSeconds: startAt ?? item.positionSeconds,
        ...launchTracksToWire(launchPickFor(item.tracks, item.fileId)),
      });
    } else if (kind === 'cast') {
      await this.castPlayer().quickStart({
        mediaFileId: item.fileId,
        mediaId: item.mediaId,
        episodeId: item.episodeId,
        media: item.media,
        streamInfo: item.streamInfo,
        startTime: startAt ?? item.positionSeconds,
        tracks: item.tracks,
        autoplay: !item.paused,
      });
    } else if (this.playsOffPage(item.fileId) && (!(opts.fromStart || item.tracks) || this.local()?.open({ ...item, positionSeconds: startAt }))) {
      this.openPlayer();
    } else if (kind === 'local') {
      this.offPagePlayer.close(true);
      const query: Record<string, number> = { mediaId: item.mediaId, ...opts.query };
      if (item.episodeId) query['episodeId'] = item.episodeId;
      if (opts.fromStart) query['t'] = 0;
      // Router state lets the player paint the backdrop on its first tick.
      void this.router().navigate([this.playerPath(), item.fileId], {
        queryParams: query,
        state: { backdropUrl: item.backdropUrl ?? null, tracks: item.tracks ?? null },
      });
    }
    // A play sent to the session's owner from here opens no player: the bar follows that device.
    if (kind !== 'local' && (opts.expand ?? true)) this.openPlayer(item);
    return targetId ? 'remote' : kind;
  }

  private playerPath(): string {
    return this.injector.get(PlaybackAccess).current().playerPath;
  }

  /** Opens a video sent to this device: in the player already open when it can switch, else through a new mount of its route. */
  private async openHere(item: PlayItem): Promise<void> {
    if (this.isLocal() && !this.partyActive() && this.local()?.open(item)) return;
    this.offPagePlayer.close(true);
    const router = this.router();
    // The router reuses a mounted player: leaving its route first makes it mount again.
    const overPlayer = router.url.startsWith(this.playerPath());
    if (overPlayer) await router.navigateByUrl('/', { skipLocationChange: true });
    this.remoteSvc().releaseSelection();
    const queryParams: Record<string, number> = {};
    if (item.mediaId) queryParams['mediaId'] = item.mediaId;
    if (item.episodeId) queryParams['episodeId'] = item.episodeId;
    if (item.positionSeconds !== undefined) queryParams['t'] = Math.floor(item.positionSeconds);
    await router.navigate([this.playerPath(), item.fileId], {
      queryParams,
      replaceUrl: overPlayer,
      state: { tracks: item.tracks ?? null, paused: item.paused === true },
    });
  }

  /** Opens the video player on the account session's owner, without selecting its device. */
  viewObserved(item: { fileId: number; mediaId: number; episodeId?: number }): void {
    this.fullPlayer.show('video', true);
    this.openPlayer(item);
  }

  /** The route of a view that `viewEnd` ended is closing: the audio family's player takes the view over. */
  handOverView(to: 'audio' | 'none'): void {
    if (to === 'audio') this.fullPlayer.show('audio', true);
  }

  /** The local video route is up: it owns the full player, as a view when it was opened on the observed session. */
  beginRoute(): void {
    this.fullPlayer.show('video', this.viewing());
  }

  /** The player route is gone: a view of another device's playback ends with it. */
  endView(): void {
    if (this.fullPlayer.open() === 'video') this.fullPlayer.hide();
  }

  /** Opens the full player on what the active output plays, without reloading it: the route of `item` or of a video, the
   *  audio player for a selected device's audio. Nothing to open while the output is idle. */
  openPlayer(item?: { fileId: number; mediaId: number; episodeId?: number }): void {
    if (!item && this.remoteFamily() === 'audio') return this.fullPlayer.show('audio', true);
    const target = item ?? this.playing();
    if (!target?.fileId || this.router().url.startsWith(this.playerPath())) return;
    if (!this.isLocal()) this.opened = target.fileId;
    const query: Record<string, number> = { mediaId: target.mediaId };
    if (target.episodeId) query['episodeId'] = target.episodeId;
    const party = this.party();
    if (party.drives()) query['party'] = party.party()!.id;
    // The route drops a playlist it is not named.
    const queue = this.injector.get(PlaybackQueueService);
    if (this.kind() === 'cast' && queue.source() === 'playlist') query['playlistId'] = queue.sourceId()!;
    void this.router().navigate([this.playerPath(), target.fileId], { queryParams: query });
  }

  /** The player route asks whether the output was already opened on this file; true once, so a reload loads normally. */
  claimOpened(fileId: number): boolean {
    const held = this.opened === fileId;
    this.opened = 0;
    return held;
  }

  /** What the cast receiver, the remote target or this device off its page is playing, with the file the route needs. */
  readonly playing = computed<{ fileId: number; mediaId: number; episodeId?: number } | null>(() => {
    const kind = this.kind();
    if (kind === 'local' && !this.offPage()) return null;
    const { mediaId, episodeId } = this.output()!.item();
    if (kind === 'local') return { fileId: this.offPagePlayer.fileId(), mediaId, episodeId };
    const held = this.sync().session();
    const observed = held?.item.mediaId === mediaId ? (held.item.mediaFileId ?? 0) : 0;
    const fileId = kind === 'cast' ? this.castPlayer().mediaFileId() : (this.remoteSvc().targetState()?.mediaFileId || observed);
    return fileId && mediaId ? { fileId, mediaId, episodeId } : null;
  });

  /** Video or music plays on another output; `playing` is the video route's. */
  readonly playingAway = computed(() => !!this.playing() || (this.kind() === 'cast' && this.musicCast().active()));

  private activeLocal(): LocalOutput | AudioPlayerService {
    return this.local() ?? this.audio();
  }

  private async toCast(deviceId?: string): Promise<boolean> {
    const cast = this.castSvc();
    if (!cast.isConnected() && !(await this.connectCast(deviceId))) return false;
    // No video player mounted (opening one closes the audio player): the audio player is what plays here.
    const handoff = await this.activeLocal().release();
    if (!handoff) {
      // Nothing plays here: the account session starts on the receiver as it would here, unless it already plays there.
      const sync = this.sync();
      if (sync.canPlayHere() && sync.canTransfer() && !this.receiverBusy()) await sync.playHere();
      return true;
    }
    if (handoff.kind !== 'music') return this.castVideo(handoff);
    await this.musicCast().start(handoff);
    return true;
  }

  /** The selected device's item plays on here in the audio player, where it stands; it reports no queue, so only that item. */
  private async takeAudioBack(): Promise<void> {
    const target = this.injector.get(RemotePlaybackTarget);
    const s = this.remoteSvc().targetState();
    if (!s?.itemId || !s.mediaId || !isMediaKind(s.mediaType)) return;
    const [positionSeconds, paused] = [target.position(), target.paused()];
    void target.pause();
    const loaded = await this.audio().loadFromRemote({ kind: s.mediaType, mediaId: s.mediaId, itemId: s.itemId, positionSeconds, paused });
    if (!loaded) {
      if (!paused) target.play();
      return;
    }
    this.fullPlayer.handTo('audio', false);
    this.leave(target);
  }

  /** False when the receiver never took the video: playback is back on this device. */
  private async castVideo(handoff: VideoHandoff): Promise<boolean> {
    const cp = this.castPlayer();
    if (handoff.resolveSubtitle) {
      const sub = await cp.resolveStartSubtitle(
        handoff.cast.subtitles, handoff.cast.mediaFileId, handoff.cast.mediaId, handoff.audioLanguage,
      );
      handoff.cast.activeSubtitleId = sub?.id ?? null;
    }
    cp.startCast(handoff.cast);
    // The cast ladder comes from the cast profile's own playback-info, not the browser one.
    const { position, paused } = handoff.snapshot;
    const settled = (load: ReturnType<typeof cp.reloadCastStream>) =>
      load.catch((err) => {
        console.error('[playback-session] cast load failed', err);
        return 'refused' as const;
      });
    let load = cp.reloadCastStream(position, !paused, handoff.cast.activeQualityId);
    let outcome = await settled(load);
    // A quality or track picked meanwhile replaced this load: its outcome is the one that counts.
    while (cp.currentLoad && cp.currentLoad !== load) {
      load = cp.currentLoad;
      outcome = await settled(load);
    }
    const sid = handoff.localSessionId;
    if (sid && sid !== cp.liveSessionId()) this.stopStream(sid);
    if (outcome === 'refused') this.leave(this.injector.get(CastPlaybackTarget));
    else if (!this.isLocal()) return true;
    if (!this.sync().observableOwner()) await this.local()?.resume(handoff.snapshot);
    return false;
  }

  private async transfer(deviceId: string): Promise<boolean> {
    await this.sync().transferTo(deviceId);
    return true;
  }

  private async toRemote(targetId?: string): Promise<boolean> {
    const local = this.local();
    if (!targetId || !local) return false;
    const handoff = await local.release();
    if (!handoff) return false;
    // Until the target reports, what it was handed is the way back here.
    this.away = { kind: 'video', snapshot: handoff.snapshot };
    const remote = this.remoteSvc();
    remote.selectTarget(targetId);
    void remote.send(targetId, snapshotToWire(handoff.snapshot));
    this.stopStream(handoff.localSessionId);
    return true;
  }

  /** Another device took the account session: the local engine unloads in place and the open route becomes the view of the new owner. */
  async yieldToView(): Promise<boolean> {
    if (!this.isLocal()) return false;
    const handoff = await this.local()?.release();
    if (!handoff) return false;
    this.fullPlayer.handTo('video', true);
    this.stopStream(handoff.localSessionId);
    return true;
  }

  private stopStream(sid: string | undefined): void {
    if (sid) void this.injector.get(StreamingApiService).stopSession(sid).catch(() => {});
  }

  /** Moves playback between two other devices without the local engine starting in between. */
  private async switchAway(kind: 'cast' | 'remote', deviceId?: string): Promise<boolean> {
    const from = this.output();
    const snap = from?.snapshot();
    if (!from || !snap || (kind === 'remote' && !deviceId)) return false;
    if (kind === 'cast') {
      // A receiver left first reads as disconnected, so connecting the next one really waits for it.
      const fromCast = this.kind() === 'cast';
      if (fromCast) this.leave(from);
      if (!(await this.connectCast(deviceId))) return false;
      if (!fromCast) this.leave(from);
      await this.castPlayer().quickStart({
        mediaFileId: snap.item.fileId,
        mediaId: snap.item.mediaId,
        episodeId: snap.item.episodeId,
        startTime: snap.position,
        tracks: snap.tracks,
        autoplay: !snap.paused,
      });
      return true;
    }
    this.leave(from);
    const remote = this.remoteSvc();
    remote.selectTarget(deviceId!);
    void remote.send(deviceId!, snapshotToWire(snap));
    return true;
  }

  /** Only one device plays: a remote device left behind closes its player, a Cast session ends with its receiver. */
  private leave(from: PlaybackOutput): void {
    if (from === this.injector.get(RemotePlaybackTarget)) from.stopPlayback();
    from.disconnect();
  }

  private async toLocal(): Promise<boolean> {
    const local = this.local();
    const from = this.output();
    if (!local || !from || from === local) return false;
    const snap = from.snapshot() ?? (this.away?.kind === 'video' ? this.away.snapshot : null);
    if (!snap) return false;
    // The account session's owner is superseded instead of stopped: it stays open as the view of this device.
    const sync = this.sync();
    const owner = sync.observableOwner();
    const takeover = from === this.injector.get(RemotePlaybackTarget) && !!owner && owner === this.remoteSvc().observedTargetId();
    if (takeover) from.disconnect();
    else this.leave(from);
    this.fullPlayer.handTo('video', false);
    if (takeover) await sync.claim(() => local.resume(snap));
    else await local.resume(snap);
    return true;
  }

  private async connectCast(deviceId?: string): Promise<boolean> {
    const cast = this.castSvc();
    if (deviceId) {
      try {
        await cast.selectCastDevice(deviceId);
      } catch (err) {
        console.warn('[playback-session] selectCastDevice failed', deviceId, err);
        this.injector.get(ToastService).error(this.injector.get(TranslateService).instant('remote.error_cast_select_failed'));
        return false;
      }
    } else {
      cast.requestSession();
    }
    return new Promise<boolean>((resolve) => {
      const finish = (ok: boolean) => {
        clearTimeout(timer);
        ref.destroy();
        resolve(ok);
      };
      const timer = setTimeout(() => finish(false), CONNECT_WAIT_MS);
      const ref = effect(
        () => {
          if (cast.isConnected()) finish(true);
          else if (!cast.connecting()) finish(false);
        },
        { injector: this.injector },
      );
    });
  }

  /** Restores the session a native or desktop sender kept alive; the player route awaits this before it launches locally. */
  async rejoinCast(): Promise<void> {
    await this.castSvc().settled;
    this.rejoin();
  }

  private rejoin(): void {
    const state = this.castSvc().resumedState();
    if (!state) return;
    if (state.kind === 'music') this.musicCast().adopt(state as unknown as MusicCastState);
    else this.castPlayer().adopt(state);
  }

  private receiverBusy(): boolean {
    return this.castPlayer().hasMedia() || this.musicCast().hasMedia();
  }

  private onCastConnected(): void {
    this.watchReturns ??= this.watchReturnsToLocal();
    this.rejoin();
    const local = this.activeLocal();
    if (this.moving || !local.holds()) return;
    // A receiver that already plays keeps its media: only this device falls silent.
    if (this.receiverBusy()) {
      local.stepAside();
      this.closeOffPage();
    } else void this.moveTo('cast');
  }

  /** Any way back to this device that `moveTo` did not take (receiver lost, the mini-bar's
   *  close) restarts the local player where the other output was. Created on first attach or connect: it reads the targets. */
  private watchReturnsToLocal() {
    return effect(
      () => {
        const away = this.kind() !== 'local';
        const o = this.output();
        if (away && o) this.away = this.awayState(o);
        untracked(() => {
          if (away === this.wasAway) return;
          this.wasAway = away;
          if (!away) this.onBackToLocal();
        });
      },
      { injector: this.injector },
    );
  }

  /** Music on the receiver is read fresh every time (null once it is closed); a video keeps its last position. */
  private awayState(o: PlaybackOutput): Away | null {
    const music = this.musicCast();
    if (music.active()) {
      const snapshot = music.snapshot();
      return snapshot && { kind: 'music', snapshot };
    }
    const prev = this.away?.kind === 'video' ? this.away : null;
    const s = o.snapshot();
    return s ? { kind: 'video', snapshot: { ...s, position: s.position || prev?.snapshot.position || 0 } } : prev;
  }

  private onBackToLocal(): void {
    const away = this.away;
    this.away = null;
    // The account session playing on another device is no playback of this one's to resume.
    if (!away || this.moving || this.sync().observableOwner()) return;
    if (away.kind === 'music') void this.audio().resume(away.snapshot);
    else void this.local()?.resume(away.snapshot);
  }
}
