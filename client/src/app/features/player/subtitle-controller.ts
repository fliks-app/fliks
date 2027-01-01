import { Injectable, computed, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import type { ReloadWhy } from './player-qoe';
import type { PlaybackEngine } from '../../core/services/playback-engine/playback-engine';
import type { PlaybackMode } from '../../core/utils/player.utils';
import { burnsInTrack, subtitleManifestRank } from '../../core/utils/subtitle-tracks';
import { PlaybackAccess } from '../../core/services/playback/playback-access';
import { BrowserDeviceProfileService } from '../../core/services/browser-device-profile.service';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import { SubtitleOption, TrackManagerService } from '../../core/services/track-manager.service';
import { ToastService } from '../../core/services/toast.service';
import { ControlsVisibilityService } from './controls/controls-visibility';

const HLS_SUBTITLE_REQUEST_FEATURE = 'hlsSubtitleRequest';

export interface SubtitleHost {
  engine(): PlaybackEngine | null;
  served(): boolean;
  mediaId(): number;
  mediaFileId(): number;
  playbackMode(): PlaybackMode;
  /** ExoPlayer and AVPlayer read subtitles at load(); false on desktop mpv. */
  readsSubtitlesAtLoad(): boolean;
  reloadStream(at: number | undefined, why: ReloadWhy): Promise<unknown>;
}

/** Subtitle selection on the local engine: what is on screen, whether it is burned in or
 *  served as an HLS rendition, and the resync panel. */
@Injectable()
export class SubtitleController {
  private readonly session = inject(PlaybackSession);
  private readonly playbackAccess = inject(PlaybackAccess);
  private readonly deviceProfileService = inject(BrowserDeviceProfileService);
  private readonly trackManager = inject(TrackManagerService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly chrome = inject(ControlsVisibilityService);
  private host!: SubtitleHost;

  readonly activeSubtitleId = signal<string | null>(null);
  readonly availableSubtitles = signal<SubtitleOption[]>([]);
  /** The burned-in subtitle the stream is negotiated with. */
  activeBurnInId: number | null = null;
  /** Whether the text subtitle in use reaches this engine as an HLS rendition. */
  needsHlsSubtitles = false;
  /** Bumped by every request and by a track reset, so a stale async result can tell. */
  subtitleRequest = 0;

  readonly subtitleSyncOpen = signal(false);
  /** The panel takes the controls' place: none are shown, a tap plays or pauses. */
  readonly syncHidesControls = this.subtitleSyncOpen.asReadonly();
  subtitleSyncOpener: HTMLElement | null = null;
  readonly syncSubtitle = computed(
    () => this.availableSubtitles().find((s) => s.id === this.activeSubtitleId()) ?? null,
  );
  /** Tracks shown as soft text on this device: the only ones the resync panel can shift. */
  readonly syncTextTracks = computed(() => this.availableSubtitles().filter((s) => !s.isImage && !this.burnsIn(s)));
  /** The resync control is on offer: a soft text track exists and the one on screen is one of them. A
   *  download keeps its own copy, which a resync on the server never reaches. */
  readonly canSync = computed(() => {
    if (!this.playbackAccess.allows().library || !this.host.served()) return false;
    const tracks = this.syncTextTracks();
    const active = this.syncSubtitle();
    return tracks.length > 0 && (!active || tracks.includes(active));
  });
  readonly subtitleTime = () => this.host.engine()?.currentTime ?? 0;

  attach(host: SubtitleHost): void {
    this.host = host;
  }

  /** Whether a text subtitle reaches this engine in DirectPlay only as an HLS rendition,
   *  and the server can be asked for one. */
  textNeedsHls(): boolean {
    return (
      !this.deviceProfileService.engineTraits().sideloadsDirectPlaySubtitles &&
      this.playbackAccess.current().hasFeature(HLS_SUBTITLE_REQUEST_FEATURE)
    );
  }

  manifestRank(s: SubtitleOption): number {
    return subtitleManifestRank(s.trackKey ?? s.id);
  }

  /** 0-based ordinal of a text track among every text track sharing its (language, forced), burned in or not:
   *  the HLS master lists them all as renditions, and the engines pick the Nth. */
  subtitleOrdinal(sub: SubtitleOption): number {
    const peers = this.availableSubtitles()
      .filter(
        (s) =>
          !s.isImage &&
          s.language === sub.language &&
          !!s.forced === !!sub.forced,
      )
      .sort((a, b) => this.manifestRank(a) - this.manifestRank(b));
    const idx = peers.findIndex((s) => s.id === sub.id);
    return idx < 0 ? 0 : idx;
  }

  async selectById(id: string | null): Promise<void> {
    if (id === null) {
      await this.selectSubtitle(null);
      return;
    }
    const sub = this.availableSubtitles().find(s => s.id === id) ?? null;
    if (!sub) {
      // Falling through to selectSubtitle(null) would persist "off" for this media.
      console.warn('[player] onSelectSubtitleById: id not found, tracks may not be enumerated yet', id);
      return;
    }
    await this.selectSubtitle(sub);
  }

  /** A viewer's pick (menu, remote command): applied, then remembered. Automatic picks
   *  use {@link applySubtitle} alone, so they never harden into the viewer's choice. */
  async selectSubtitle(sub: SubtitleOption | null): Promise<void> {
    if (!(await this.applySubtitle(sub))) return;
    const image = !!sub?.isImage;
    this.trackManager.saveSubtitleSelection(
      this.host.mediaId(),
      sub?.language ?? null,
      sub?.forced,
      !!sub?.id.startsWith('emb-'),
      image,
      sub?.hearingImpaired,
      sub?.languageTag,
    );
  }

  /** Puts `sub` on screen (null: Off) and moves the active id. False when it did
   *  not take effect: no engine, casting, a load failure, or a newer request. */
  async applySubtitle(sub: SubtitleOption | null): Promise<boolean> {
    if (!this.host.engine()) return false;
    // Another output owns subtitle selection (Cast via CastPlayerService.selectSubtitle): an auto-select racing in
    // from the local engine must not reload it instead.
    if (!this.session.isLocal()) return false;
    const request = ++this.subtitleRequest;
    this.chrome.resetHideTimer();

    if (!sub) {
      this.hideSoftSubtitle();
      this.needsHlsSubtitles = false;
      this.activeSubtitleId.set(null);
      if (this.host.served() && this.activeBurnInId) {
        this.activeBurnInId = null;
        await this.host.reloadStream(undefined, { reason: 'subtitles' });
      }
      return request === this.subtitleRequest;
    }

    // A track the engine can't draw from this playback is burned in: the reload re-negotiates with it,
    // and the server answers with a transcode. A stream already negotiated with it needs no reload.
    if (this.burnsIn(sub) && sub.subtitleDbId) {
      // The reload doesn't touch the engine's own selection: without this the
      // soft track would show under the burned-in one.
      this.hideSoftSubtitle();
      this.needsHlsSubtitles = false;
      this.activeSubtitleId.set(sub.id);
      if (this.activeBurnInId !== sub.subtitleDbId) {
        this.activeBurnInId = sub.subtitleDbId;
        await this.host.reloadStream(undefined, { reason: 'subtitles', to: sub.language });
      }
      return request === this.subtitleRequest;
    }

    const previousNeedsHls = this.needsHlsSubtitles;
    try {
      this.needsHlsSubtitles = !sub.isImage && this.textNeedsHls();
      // A text sub on an engine that can't sideload it into a raw file needs the
      // HLS master's renditions: renegotiate once, before the track is selected.
      const leavesDirectPlay =
        this.needsHlsSubtitles && this.host.playbackMode() === 'direct' && this.host.served();
      const burnedIn = this.activeBurnInId != null;
      this.activeBurnInId = null;
      // The burned-in pick is replaced: the restore after the reload must not bring it back.
      if (burnedIn) this.activeSubtitleId.set(null);
      if ((burnedIn || leavesDirectPlay) && this.host.served()) {
        await this.host.reloadStream(undefined, {
          reason: 'subtitles',
          ...(leavesDirectPlay && { from: 'hls', to: sub.language }),
        });
      }
      if (!(await this.showSoftSubtitle(sub, request))) return false;
    } catch (e) {
      // Leave the prior selection and the picker in place so the user can pick another.
      console.error('[Player] Failed to load subtitle:', e);
      this.needsHlsSubtitles = previousNeedsHls;
      this.toast.error(this.translate.instant('player.subtitle_load_failed'));
      return false;
    }
    this.activeSubtitleId.set(sub.id);
    return true;
  }

  /** Publishes a re-read list; an active subtitle the server replaced moves to a same-language, same-kind successor. */
  replaceAvailable(list: SubtitleOption[]): void {
    const id = this.activeSubtitleId();
    const old = id ? this.availableSubtitles().find((s) => s.id === id) : undefined;
    this.availableSubtitles.set(list);
    if (old) {
      // A downloaded copy names its track by `trackKey`; one saved before that matches on language alone.
      const key = (s: SubtitleOption) => s.trackKey ?? s.id;
      const kind = (s: SubtitleOption) => key(s).split('-')[0];
      const next =
        list.find((s) => key(s) === key(old)) ??
        list.find(
          (s) => (kind(s) === kind(old) || kind(old) === 'offline') && s.language === old.language && !!s.forced === !!old.forced,
        );
      this.activeSubtitleId.set(next?.id ?? null);
    }
    // The reload that re-read the list negotiates from the active track as the list now describes it.
    const active = list.find((s) => s.id === this.activeSubtitleId());
    this.activeBurnInId = active && this.burnsIn(active) ? (active.subtitleDbId ?? null) : null;
  }

  /** Re-selects the active subtitle after a reload (engines drop it across load()); a bitmap sub can flip
   *  between engine-rendered (DirectPlay) and burned in (HLS) with the new mode. */
  async restoreSubtitle(position: number): Promise<void> {
    const id = this.activeSubtitleId();
    const sub = id ? this.availableSubtitles().find((s) => s.id === id) : undefined;
    if (!sub) return;
    if (this.burnsIn(sub)) {
      if (!sub.subtitleDbId || this.activeBurnInId === sub.subtitleDbId) return;
      this.hideSoftSubtitle();
      this.activeBurnInId = sub.subtitleDbId;
      await this.host.reloadStream(position, { reason: 'subtitles' });
      return;
    }
    try {
      await this.showSoftSubtitle(sub, this.subtitleRequest);
    } catch (e) {
      console.error('[Player] re-apply subtitle after reload failed:', e);
    }
  }

  hideSoftSubtitle(): void {
    try { this.host.engine()?.setTextVisibility(false); } catch {}
  }

  onOpenSubtitleSync(opener: HTMLElement | null) {
    if (!this.canSync()) return;
    this.subtitleSyncOpener = opener;
    this.subtitleSyncOpen.set(true);
    this.hideSoftSubtitle();
    const tracks = this.syncTextTracks();
    if (this.activeSubtitleId() === null && tracks.length) void this.selectById(tracks[0].id);
  }

  onCloseSubtitleSync() {
    this.subtitleSyncOpen.set(false);
    const sub = this.syncSubtitle();
    if (!sub || this.burnsIn(sub)) return;
    this.showSoftSubtitle(sub, this.subtitleRequest).catch((e) => console.error('[Player] restore subtitle failed:', e));
  }

  /** A new URL makes engines (Shaka caches sideloaded tracks by URL) load the edited file. */
  onSubtitleContentChanged(id: string) {
    const rev = `rev=${Date.now()}`;
    this.availableSubtitles.update((list) =>
      list.map((s) => (s.id === id ? { ...s, url: s.url.replace(/[?&]rev=\d+/, '') + (s.url.includes('?') ? '&' : '?') + rev } : s)),
    );
    // ExoPlayer reads subtitles at load(), so a new file needs a stream reload.
    if (this.host.readsSubtitlesAtLoad()) void this.host.reloadStream(undefined, { reason: 'other' });
  }

  /** Whether `sub` is burned into the video. A bitmap is engine-rendered only in DirectPlay, with the track
   *  in the container or as a file the engine loads. */
  burnsIn(sub: SubtitleOption, mode: PlaybackMode = this.host.playbackMode()): boolean {
    const traits = this.deviceProfileService.engineTraits();
    const embedded = sub.id.startsWith('emb-');
    const reachesEngine = embedded || (!!sub.imageFile && traits.sideloadsImageSubtitles === true);
    return burnsInTrack(sub, {
      image: traits.supportsImageSubtitles === true && mode === 'direct' && reachesEngine,
      styled: traits.rendersStyledSubtitles === true && (!embedded || this.drawnFromContainer(sub, mode)),
    });
  }

  /** Whether the engine draws this embedded text track from the container instead of a sidecar. */
  private drawnFromContainer(sub: SubtitleOption, mode: PlaybackMode): boolean {
    return (
      this.deviceProfileService.engineTraits().readsContainerSubtitles === true &&
      sub.id.startsWith('emb-') &&
      mode === 'direct'
    );
  }

  /** Loads `sub` into the engine and selects it unless a newer request took over;
   *  every engine gets the same descriptor (ordinal, embedded index, image flag). */
  private async showSoftSubtitle(sub: SubtitleOption, request: number): Promise<boolean> {
    const engine = this.host.engine();
    if (!engine) return false;
    const track = await engine.addTextTrack(
      this.drawnFromContainer(sub, this.host.playbackMode()) ? '' : sub.url, sub.language, sub.label, sub.forced, this.subtitleOrdinal(sub),
    );
    if (request !== this.subtitleRequest || engine !== this.host.engine()) return false;
    // Keep the engine track's own id: Shaka matches the rendition by it; the
    // other engines key off language/forced/embIndex.
    engine.selectTextTrack({
      ...track,
      embIndex: sub.id.startsWith('emb-') ? Number(sub.id.slice(4)) : null,
      image: sub.isImage,
      styled: !!sub.styled,
    });
    // The resync panel previews the cues itself, so the engine stays hidden meanwhile.
    if (this.subtitleSyncOpen()) this.hideSoftSubtitle();
    else try { engine.setTextVisibility(true); } catch {}
    return true;
  }
}
