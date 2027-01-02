import { SeekbarComponent } from '../components/seekbar/seekbar';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { CdkDrag, CdkDragHandle, CdkDropList } from '@angular/cdk/drag-drop';
import { NgTemplateOutlet } from '@angular/common';
import { DeviceChipComponent } from '../device-chip/device-chip';
import { DeviceIconComponent } from '../device-chip/device-icon';
import { PlaybackDevice } from '../../core/services/playback-device.service';
import { DropdownMenuComponent } from '../components/dropdown-menu';
import { RemotePickerListComponent } from '../remote-picker/remote-picker-list';
import { Component, ElementRef, Injector, afterNextRender, computed, effect, inject, linkedSignal, signal, untracked, viewChild } from '@angular/core';
import { RouterLink } from '@angular/router';
import { morph, relayout } from '../utils/morph-transition';
import { PlayerBarComponent } from '../player-bar/player-bar';
import { FullPlayerState } from '../../core/services/playback/full-player-state';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import {
  AudioPlayerService,
  SKIP_STEPS,
  SPEEDS,
  type AudioBookmark,
  type AudioRequest,
} from '../../core/services/audio-player/audio-player.service';
import { KaraokeRequestsService } from '../../core/services/karaoke/karaoke-requests.service';
import { KaraokeService } from '../../core/services/karaoke/karaoke.service';
import type { SingKind } from '../../core/services/karaoke/karaoke-prep';
import type { AudioOutput } from '../../core/services/audio-player/audio-output';
import type { RemoteAction } from '../../core/services/remote.service';
import { RemoteAudioOutput } from '../../core/services/audio-player/remote-audio-output';
import type { MusicTrackRequest } from '../../core/services/audio-player/music-queue';
import { AddToPlaylistService } from '../../core/services/add-to-playlist.service';
import { LikesApiService } from '../../core/services/api/likes-api.service';
import { MediaService } from '../../core/services/api/media.service';
import { LyricsApiService } from '../../core/services/api/lyrics-api.service';
import type { AlbumDetail } from '../../core/services/api/music.models';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { AuthService } from '../../core/services/auth.service';
import { DeviceService } from '../../core/services/device.service';
import { PartyApiService } from '../../core/services/api/party-api.service';
import { PartyService } from '../../core/services/party/party.service';
import { isTrack, itemIn, programmeOf } from '../../core/services/party/party-item';
import { PartyInviteComponent } from '../../features/party/party-invite';
import { SessionSyncService } from '../../core/services/session-sync.service';
import { PlaybackSurface } from '../../core/services/playback/playback-surface';
import { formatTime } from '../../core/utils/player.utils';
import { BottomSheetComponent } from '../components/bottom-sheet';
import { MarqueeComponent } from '../components/marquee';
import { PopoverMenuComponent } from '../components/popover-menu';
import { CachedSrcDirective } from '../directives/cached-src.directive';
import { DropListSettleDirective } from '../directives/drop-list-settle.directive';
import { KeyboardReorderDirective, type ReorderEvent } from '../directives/keyboard-reorder.directive';
import { SwipeRemoveDirective } from '../directives/swipe-remove.directive';
import { coverTint } from '../utils/cover-tint';
import { SwipeTrackComponent } from './swipe-track';
import { KaraokeSearchComponent } from './karaoke/karaoke-search';
import { KaraokeWaitComponent } from './karaoke/karaoke-wait';
import { LyricsPanelComponent } from './lyrics/lyrics-panel';
import { TvRowDirective } from '../directives/tv-row.directive';
import { TvSectionDirective } from '../directives/tv-section.directive';

/** The Sing button's tooltip and label per state. */
const SING_KEYS: Record<SingKind, string> = {
  prepare: 'karaoke.sing',
  queued: 'karaoke.queued',
  running: 'karaoke.preparing_pct',
  retry: 'karaoke.retry',
  enter: 'karaoke.title',
  exit: 'karaoke.title',
};
const SLEEP_STEPS = [5, 10, 15, 30, 45, 60];

const FULLSCREEN_KEY = 'fliks.audioPlayer.fullscreen';
const LYRICS_KEY = 'fliks.audioPlayer.lyrics';
const LYRICS_HUGE_KEY = 'fliks.audioPlayer.lyricsHuge';

function readFlag(key: string): boolean {
  try {
    return localStorage.getItem(key) === 'true';
  } catch {
    return false;
  }
}

function writeFlag(key: string, on: boolean): void {
  try {
    localStorage.setItem(key, String(on));
  } catch {
    /* storage unavailable: the choice lasts for the session */
  }
}

/** The persistent mini-player bar and the full-screen audio player, mounted once in the layout. The full player shows the local player, or the audio session of another device while that one is opened. */
import { ReportProblemService } from '../../core/services/report-problem.service';
import { problemsSupported } from '../../core/services/api/problems.service';
import { ServerVersionService } from '../../core/services/server-version.service';
@Component({
  selector: 'app-audio-player',
  imports: [
    PartyInviteComponent,
    CdkDrag,
    SeekbarComponent,
    CdkDragHandle,
    CdkDropList,
    DropListSettleDirective,
    KeyboardReorderDirective,
    SwipeRemoveDirective,
    SwipeTrackComponent,
    RouterLink,
    NgTemplateOutlet,
    BottomSheetComponent,
    PopoverMenuComponent,
    MarqueeComponent,
    DeviceChipComponent,
    DeviceIconComponent,
    DropdownMenuComponent,
    RemotePickerListComponent,
    TranslatePipe,
    ResolveUrlPipe,
    CachedSrcDirective,
    LyricsPanelComponent,
    KaraokeWaitComponent,
    KaraokeSearchComponent,
    TvRowDirective,
    PlayerBarComponent,
    TvSectionDirective, LucideDynamicIcon],
  templateUrl: './audio-player.html',
})
export class AudioPlayerComponent {
  protected readonly icons = icons;

  protected readonly local = inject(AudioPlayerService);
  protected readonly allows = inject(PlaybackAccess).allows;
  private readonly remoteOut = inject(RemoteAudioOutput);
  protected readonly sync = inject(SessionSyncService);
  protected readonly surface = inject(PlaybackSurface);
  protected readonly playingOn = inject(PlaybackDevice);
  private readonly fullPlayer = inject(FullPlayerState);
  /** The full player drives another device's session; it stays on it while the player closes. */
  protected readonly remoteView = this.fullPlayer.remote;
  /** Transport and seek answer: always locally, and remotely only while the owner reports itself. */
  protected readonly controllable = computed(() => !this.remoteView() || this.remoteOut.controllable());
  protected readonly canToggle = computed(() => this.controllable() || this.parkedView());
  /** A touch device uses its buttons and sets a remote's level in the device picker; a TV uses its remote. */
  protected readonly showVolume = computed(() => !this.isTv() && !this.isTouch() && this.audio.canSetVolume());
  protected readonly queueControls = computed(() => this.controllable() && (!this.remoteView() || this.audio.queue().length > 0));

  private readonly remoteCan = (action: RemoteAction) => !this.remoteView() || this.remoteOut.supports(action);
  protected readonly canPickRow = computed(() => this.controllable() && this.remoteCan('queue'));
  protected readonly canShuffle = computed(() => this.queueControls() && this.remoteCan('shuffle'));
  protected readonly canRepeat = computed(() => this.queueControls() && this.remoteCan('repeat'));

  protected get audio(): AudioOutput {
    return this.remoteView() ? this.remoteOut : this.local;
  }

  /** Where the playing track hands over: its end, less the crossfade into the next one. */
  protected readonly end = computed(() => endOf(this.audio));
  protected readonly remaining = computed(() => Math.max(0, this.end() - this.audio.position()));

  /** The mini-player's output: the local player, else a parked music session shown as this device's own. */
  protected readonly mini = computed<AudioOutput | null>(() => (this.local.track() ? this.local : this.surface.parkedMusic() ? this.remoteOut : null));
  /** The full player of a parked music session: it reads as this device's, paused, and play takes it here. */
  protected readonly parkedView = computed(() => this.remoteView() && this.remoteOut.parked());
  /** Driving another device's live session: entries that act on this device's player are left out. */
  protected readonly drivingRemote = computed(() => this.remoteView() && !this.parkedView());
  /** The remote view drives a selected device, which plays outside the account session. */
  protected readonly remoteSelected = this.remoteOut.selected;
  private readonly translate = inject(TranslateService);
  /** Where the remote view's playback is: the selected device, else the account session's line. */
  protected readonly remoteLine = computed(() => {
    if (this.remoteSelected()) return this.translate.instant('session.playing_on', { device: this.playingOn.name() }) as string;
    const s = this.sync.session();
    return s ? this.sync.line(s) : null;
  });

  /** Reset by every new cover: a cover that fails to load shows the placeholder, not a broken image. */
  protected readonly coverFailed = linkedSignal<string | null | undefined, boolean>({
    source: () => this.audio.uiTrack()?.coverUrl,
    computation: () => false,
  });
  /** The mini-player's own, keyed on its cover: the full player can show another output's track. */
  protected readonly miniCoverFailed = linkedSignal<string | null | undefined, boolean>({
    source: () => this.mini()?.uiTrack()?.coverUrl,
    computation: () => false,
  });
  /** Kept across tracks until the new cover has loaded, so the bar doesn't flash back to grey. */
  protected readonly tint = linkedSignal<string | null | undefined, string | null>({
    source: () => this.mini()?.uiTrack()?.coverUrl,
    computation: (url, prev) => (url ? (prev?.value ?? null) : null),
  });
  /** The full player's own tint: it can show another device's track than the bar. */
  protected readonly fullTint = linkedSignal<string | null | undefined, string | null>({
    source: () => this.audio.uiTrack()?.coverUrl,
    computation: (url, prev) => (url ? (prev?.value ?? null) : null),
  });
  /** TV backs the full player with its cover's tint; a static gradient, since a blur costs the GPU every frame. */
  protected readonly backdrop = computed(() => {
    const t = this.isTv() ? this.fullTint() : null;
    return t
      ? `radial-gradient(ellipse 70% 90% at 15% 40%, color-mix(in srgb, ${t} 70%, transparent), transparent), linear-gradient(color-mix(in srgb, ${t} 45%, var(--color-base-100)), var(--color-base-100) 75%)`
      : null;
  });
  private readonly likes = inject(LikesApiService);
  private readonly playlists = inject(AddToPlaylistService);
  private readonly mediaApi = inject(MediaService);
  private readonly lyricsApi = inject(LyricsApiService);
  private readonly mayEditLyrics = inject(AuthService).hasPermission('media.edit');
  protected readonly canEditLyrics = computed(() => this.allows().library && this.mayEditLyrics);
  private readonly dialog = viewChild<ElementRef<HTMLDialogElement>>('dialog');
  private readonly device = inject(DeviceService);
  private readonly injector = inject(Injector);
  protected readonly party = inject(PartyService);
  private readonly partyApi = inject(PartyApiService);
  protected readonly invite = viewChild(PartyInviteComponent);
  /** The host invites people; a member only shares the link, when the party has one. */
  protected readonly canInviteParty = computed(() => this.party.isHost() || !!this.party.party()?.inviteToken);
  private readonly me = inject(AuthService).user;
  /** The queue's move and drag: not on another device's session, and in a party only for the host of an all-track programme. */
  protected readonly queueLocked = computed(() => {
    if (this.remoteView()) return true;
    const rows = this.party.programme();
    return this.party.active() && !(this.party.isHost() && rows.length > 0 && rows.every(isTrack));
  });
  /** Removing a row: where the queue is editable, or in a party an upcoming row the member added. */
  protected canRemove(q: MusicTrackRequest, i: number): boolean {
    if (!this.queueLocked()) return true;
    if (this.remoteView() || !this.party.active() || this.party.isHost()) return false;
    return i > this.audio.queueIndex() && this.party.programme().find((r) => r.itemId === q.itemId)?.addedBy === this.me()?.id;
  }

  /** The user who added a track of a party's queue, empty outside a party. */
  protected author(q: MusicTrackRequest): string {
    return this.party.active() ? this.party.userName(this.party.programme().find((r) => r.itemId === q.itemId)?.addedBy ?? null) : '';
  }

  /** A solo track of the local player the user may turn into a party (not an audiobook, not a remote's session). */
  protected readonly canStartParty = computed(
    () => !this.party.active() && this.partyApi.canCreate() && this.local.musicMode() && !!this.local.track() && !this.remoteView() && !this.local.isCasting(),
  );
  /** Touch and TV get a full-height sheet; a modal dialog sits in the top layer and would hide the menu's own sheet. */
  protected readonly isTouch = this.device.isTouch;
  protected readonly isTv = this.device.isTv;
  private readonly deviceList = viewChild(RemotePickerListComponent);
  protected readonly deviceMenu = viewChild<DropdownMenuComponent>('deviceMenu');

  protected refreshDevices(): void {
    this.deviceList()?.browse();
  }
  protected readonly asSheet = computed(() => this.device.isTouch() || this.device.isTv());

  protected readonly clock = formatTime;
  protected readonly miniPercent = computed(() => percentOf(this.mini() ?? this.audio));
  protected readonly chapter = computed(() => this.local.chapters()[this.local.chapterIndex()] ?? null);
  protected readonly sleepLabel = computed(() => {
    const s = this.local.sleep();
    return s?.kind === 'duration' ? this.clock(this.local.sleepLeft()) : null;
  });

  /** The Lyrics toggle, remembered across tracks and visits. */
  protected readonly lyricsOn = signal(readFlag(LYRICS_KEY));
  protected readonly lyricsHuge = signal(readFlag(LYRICS_HUGE_KEY));
  /** Whether the playing track has lyrics; keeps the previous track's answer until this one's arrives. */
  protected readonly hasLyrics = signal<boolean | null>(null);
  /** The edit tools of the lyrics panel, opened from the menu. */
  protected readonly lyricsEdit = signal(false);
  /** The panel has something to show: lyrics, MP3+G graphics or the karaoke stage. */
  protected readonly panelContent = computed(() => this.hasLyrics() !== false || this.karaoke.cdgFile() !== null || this.karaoke.stage());
  /** What is shown: a track with nothing for the panel has none, whatever the viewer chose. */
  protected readonly lyricsShown = computed(() => this.lyricsOn() && (this.lyricsEdit() || this.panelContent()));
  /** Desktop and TV list the queue inline in place of the lyrics; desktop fullscreen has room for both. */
  protected readonly queueInline = computed(
    () => this.audio.musicMode() && (this.isTv() || !this.asSheet()) && (!this.lyricsShown() || (this.fullscreen() && !this.isTv())),
  );
  /** The side column fills the height and scrolls itself: the lyrics, or the inline queue. */
  protected readonly panelFills = computed(() => this.lyricsShown() || this.queueInline());
  protected readonly karaoke = inject(KaraokeService);
  protected readonly requests = inject(KaraokeRequestsService);
  protected readonly canAddSong = computed(() => this.requests.enabled() && !this.isTv());
  /** The mounted lyrics panel: the translation entries read its state. */
  protected readonly lyricsPanel = viewChild(LyricsPanelComponent);
  /** What the menu still offers while driving another device: lyrics layers and editing, the party. */
  protected readonly remoteMenu = computed(() => this.canEditLyrics() || !!this.lyricsPanel()?.layers().length || this.party.active());
  protected readonly singKeys = SING_KEYS;
  protected readonly queueOpen = signal(false);
  protected readonly queueEditing = signal(false);
  protected readonly selected = signal<ReadonlySet<MusicTrackRequest>>(new Set());
  /** The desktop dialog fills the viewport instead of its centred box; remembered across openings. */
  protected readonly fullscreen = signal(readFlag(FULLSCREEN_KEY));
  protected readonly menuOpen = signal(false);
  protected readonly fav = signal(false);
  /** The track's first credited artist, else the album's. */
  protected readonly artistId = signal<number | null>(null);
  private readonly albums = new Map<number, Promise<AlbumDetail | null>>();

  constructor() {
    effect(() => {
      const t = this.audio.musicMode() ? this.audio.uiTrack() : null;
      if (t) {
        untracked(() => {
          this.lyricsEdit.set(false);
          void this.loadTrackState(t.mediaId, t.itemId);
          void this.loadLyricsState(t.itemId);
        });
      }
    });
    effect(() => {
      const c = this.likes.changed();
      if (!c) return;
      untracked(() => {
        this.albums.delete(c.mediaId);
        if (c.itemId !== undefined && c.itemId === this.audio.uiTrack()?.itemId) this.fav.set(c.liked);
      });
    });
    effect(() => {
      const expand = this.fullPlayer.open() === 'audio';
      untracked(() => this.present(expand));
    });
    effect(() => writeFlag(FULLSCREEN_KEY, this.fullscreen()));
    effect(() => writeFlag(LYRICS_KEY, this.lyricsOn()));
    effect(() => writeFlag(LYRICS_HUGE_KEY, this.lyricsHuge()));
  }

  /** The sheet slides over the bar, which stays under it: it follows `open` with no morph. */
  protected readonly sheetOpen = computed(() => this.fullPlayer.open() === 'audio');

  /** Desktop opens the dialog out of the bar and closes back into it. */
  private present(expand: boolean): void {
    const dialog = this.dialog()?.nativeElement;
    const box = dialog?.querySelector<HTMLElement>('.player-box');
    const presented = expand ? 'audio' : null;
    if (!dialog || !box || this.fullPlayer.presented() === presented) return;
    const bar = () => document.querySelector<HTMLElement>('[data-player-bar="audio"]');
    morph({
      from: expand ? bar() : box,
      scrim: dialog,
      update: async () => {
        this.fullPlayer.presented.set(presented);
        await this.rendered();
        if (expand) dialog.showModal();
        else dialog.close();
        return expand ? box : bar();
      },
    });
  }

  protected toggleLyrics(): void {
    relayout(this.dialog()?.nativeElement ?? null, () => {
      this.lyricsEdit.set(false);
      this.lyricsOn.set(!this.lyricsShown());
      return this.rendered();
    });
  }

  protected toggleLyricsHuge(): void {
    relayout(this.dialog()?.nativeElement ?? null, () => {
      this.lyricsHuge.set(!this.lyricsHuge());
      return this.rendered();
    });
  }

  protected toggleLane(): void {
    relayout(this.dialog()?.nativeElement ?? null, () => {
      this.karaoke.toggleLane();
      return this.rendered();
    });
  }

  /** Settles after Angular's next render; registering it schedules one. */
  private rendered(): Promise<void> {
    return new Promise((resolve) => afterNextRender(() => resolve(), { injector: this.injector }));
  }

  /** Entering the stage shows the lyrics panel it lives in. */
  protected sing(): void {
    if (this.karaoke.singKind() === 'enter') {
      this.lyricsEdit.set(false);
      this.lyricsOn.set(true);
    }
    this.karaoke.sing();
  }

  private readonly reports = inject(ReportProblemService);
  private readonly serverVersion = inject(ServerVersionService);
  protected readonly reportable = () => this.allows().library && problemsSupported(this.serverVersion);

  /** A track is reported under its album, the track as the scope. */
  protected report(t: AudioRequest): void {
    this.reports.open({ mediaId: t.mediaId, itemId: t.itemId, title: t.album ?? t.title, ...(t.album ? { scopeLabel: t.title } : {}) });
  }

  protected editLyrics(): void {
    this.lyricsOn.set(true);
    this.lyricsEdit.set(true);
  }

  protected cycleRate(): void {
    this.local.setRate(SPEEDS[(SPEEDS.indexOf(this.local.rate()) + 1) % SPEEDS.length]);
  }

  protected cycleSkipBack(): void {
    this.local.setSkips(next(SKIP_STEPS, this.local.skipBack()), this.local.skipForward());
  }

  protected cycleSkipForward(): void {
    this.local.setSkips(this.local.skipBack(), next(SKIP_STEPS, this.local.skipForward()));
  }

  /** Off, then each duration, then the end of the chapter, then off. */
  protected cycleSleep(): void {
    const s = this.local.sleep();
    if (!s) this.local.setSleep({ minutes: SLEEP_STEPS[0] });
    else if (s.kind === 'chapter') this.local.setSleep(null);
    else {
      const minutes = SLEEP_STEPS[SLEEP_STEPS.indexOf(s.minutes) + 1];
      this.local.setSleep(minutes ? { minutes } : 'chapter');
    }
  }

  /** The caller's favourite and rating come with the album detail. */
  private async loadTrackState(mediaId: number, itemId: number): Promise<void> {
    this.fav.set(false);
    this.artistId.set(null);
    if (!this.allows().library) return;
    let album = this.albums.get(mediaId);
    if (!album) {
      album = this.mediaApi
        .getOne(mediaId)
        .then((m) => (m as { album?: AlbumDetail }).album ?? null)
        .catch(() => null);
      this.albums.set(mediaId, album);
    }
    const a = await album;
    const track = a?.tracks.find((x) => x.itemId === itemId);
    if (this.audio.uiTrack()?.itemId !== itemId) return;
    if (track) this.fav.set(track.favourite);
    this.artistId.set(track?.artists.find((x) => x.id != null)?.id ?? a?.artists[0]?.id ?? null);
  }

  private async loadLyricsState(itemId: number): Promise<void> {
    const found = await this.lyricsApi.get(itemId).then(
      (r) => r.structuredLyrics.length > 0,
      () => false,
    );
    if (this.audio.uiTrack()?.itemId === itemId) this.hasLyrics.set(found);
  }

  protected async tintFrom(img: HTMLImageElement, into = this.tint): Promise<void> {
    const src = img.currentSrc;
    const tint = await coverTint(src);
    if (img.isConnected && img.currentSrc === src) into.set(tint);
  }

  protected toggleSelected(q: MusicTrackRequest): void {
    const next = new Set(this.selected());
    if (!next.delete(q)) next.add(q);
    this.selected.set(next);
  }

  /** Editing selects a row; the playing one is neither selectable nor a restart. */
  protected onQueueRowClick(q: MusicTrackRequest, i: number): void {
    if (!this.queueEditing()) void this.audio.playQueueAt(i);
    else if (i !== this.audio.queueIndex()) this.toggleSelected(q);
  }

  protected async startParty(): Promise<void> {
    const queue = this.local.queue();
    const at = this.local.queueIndex();
    const current = queue[at];
    if (!current) return;
    const dto = await this.party.startHere(current.albumTitle || current.title, programmeOf(queue, current), itemIn(current), this.local.position());
    // The dialog mounts with the party: open it once rendered.
    if (dto) afterNextRender(() => this.invite()?.open(), { injector: this.injector });
  }

  protected openPartyPage(): void {
    const id = this.party.party()?.id;
    if (id != null) this.party.openPage(id);
  }

  protected closeMenu(): void {
    this.menuOpen.set(false);
  }

  protected closeQueue(): void {
    this.queueOpen.set(false);
    this.stopEditingQueue();
  }

  protected stopEditingQueue(): void {
    this.queueEditing.set(false);
    this.selected.set(new Set());
  }

  /** Puts the selected tracks right after the playing one, in queue order. */
  protected moveSelectedToTop(): void {
    const current = this.local.queue()[this.local.queueIndex()];
    let slot = 0;
    for (const q of this.local.queue().filter((t) => this.selected().has(t) && t !== current)) {
      const from = this.local.queue().indexOf(q);
      const cur = this.local.queueIndex();
      this.local.moveInQueue(from, from > cur ? cur + 1 + slot : cur + slot);
      slot++;
    }
    this.selected.set(new Set());
  }

  protected removeSelected(): void {
    const indexes = this.local.queue().flatMap((t, i) => (this.selected().has(t) ? [i] : []));
    for (const i of indexes.reverse()) this.local.removeFromQueue(i);
    this.selected.set(new Set());
  }

  /** The queue view starts at the current track: played ones stay reachable by previous, not listed. */
  protected readonly queueStart = computed(() => Math.max(0, this.audio.queueIndex()));
  protected readonly upcoming = computed(() => this.audio.queue().slice(this.queueStart()));

  /** Rendered indexes: the playing track stays put, and a track never crosses it. */
  protected readonly sortAllowed = (index: number): boolean => index > 0;

  protected onQueueDrop(e: ReorderEvent): void {
    const start = this.queueStart();
    if (e.previousIndex !== e.currentIndex) this.local.moveInQueue(e.previousIndex + start, e.currentIndex + start);
  }

  protected addToPlaylist(): void {
    const t = this.audio.uiTrack();
    if (t) this.playlists.open({ itemId: t.itemId });
  }

  protected async toggleFavourite(): Promise<void> {
    const t = this.audio.uiTrack();
    if (!t) return;
    const target = { mediaId: t.mediaId, itemId: t.itemId };
    const was = this.fav();
    this.fav.set(!was);
    try {
      await (was ? this.likes.unlike(target) : this.likes.like(target));
    } catch {
      this.fav.set(was);
    }
  }

  protected goTo(b: AudioBookmark): void {
    void this.local.seek(b.position);
  }

  /** Stopping ends the session for every device of the account, not just this player. */
  protected async stop(): Promise<void> {
    if (this.parkedView()) return this.sync.dismiss();
    this.sync.dismissOnPark(this.local.track()?.itemId);
    await this.local.close();
  }

  protected async listenHere(): Promise<void> {
    await this.sync.playHere();
  }

  protected onDialogClose(): void {
    this.audio.collapse();
  }
}

function next<T>(steps: T[], value: T): T {
  return steps[(steps.indexOf(value) + 1) % steps.length];
}

function endOf(o: AudioOutput): number {
  return Math.max(0, o.duration() - (o.fadeOut?.() ?? 0));
}

function percentOf(o: AudioOutput): number {
  const d = endOf(o);
  return d ? Math.min(100, (o.position() / d) * 100) : 0;
}
