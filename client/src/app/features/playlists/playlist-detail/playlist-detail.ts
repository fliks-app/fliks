import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  linkedSignal,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { MusicDownloadButtonComponent } from '../../../shared/components/music-download-button/music-download-button';
import { TrackDownloadGlyphComponent } from '../../../shared/components/track-download-glyph/track-download-glyph';
import { MusicDownloadsService } from '../../../core/services/music-downloads.service';
import { NgTemplateOutlet } from '@angular/common';
import { ActivatedRoute, Router } from '@angular/router';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import {
  CdkDrag,
  CdkDragDrop,
  CdkDragHandle,
  CdkDropList,
  moveItemInArray,
} from '@angular/cdk/drag-drop';
import { DropListSettleDirective } from '../../../shared/directives/drop-list-settle.directive';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { EmptyStateComponent } from '../../../shared/components/empty-state/empty-state';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { PartyService } from '../../../core/services/party/party.service';
import { PartyApiService } from '../../../core/services/api/party-api.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { WatchQueueService } from '../../../core/services/watch-queue.service';
import { AutoDownloadService } from '../../../core/services/auto-download.service';
import { CardAction, CardActionsService } from '../../../core/services/card-actions.service';
import { CollapseComponent } from '../../../shared/components/collapse/collapse';
import { HeroPage } from '../../../core/services/navbar.service';
import { MediaStartService } from '../../../core/services/media-start.service';
import { QueueItem } from '../../../core/services/playback-queue.service';
import {
  Playlist,
  PlaylistItem,
  PlaylistMember,
  PlaylistsApiService,
  PlaylistShareRole,
  PlaylistVisibility,
} from '../../../core/services/api/playlists-api.service';
import { SocialApiService, SocialUser } from '../../../core/services/api/social-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ToastService } from '../../../core/services/toast.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { TvService } from '../../../core/services/tv.service';
import { CachedSrcDirective } from '../../../shared/directives/cached-src.directive';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { mediaDetailLink } from '../../../core/media-kinds';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import type { MusicTrackRequest } from '../../../core/services/audio-player/music-queue';
import { safeFileName, saveFile } from '../../../core/plugins/save-file.plugin';
import type { SmartRules } from '../../../core/services/api/smart-rules';
import { formatDuration } from '../../music/music-utils';
import { HeroBaseComponent, heroDesktopLayout } from '../../../shared/components/hero-base/hero-base';
import { SmartPlaylistEditorComponent } from '../smart-playlist-editor/smart-playlist-editor';
import { RowSkeletonComponent } from '../../../shared/components/row-skeleton/row-skeleton';
import { ModalComponent } from '../../../shared/components/modal';

interface PlaylistSeriesGroup {
  seriesId: number;
  media: PlaylistItem['media'];
  episodes: PlaylistItem[];
}

/** A grouped-view root entry: a movie item, or a series block. */
type PlaylistGroupedEntry =
  | { kind: 'movie'; item: PlaylistItem }
  | { kind: 'series'; group: PlaylistSeriesGroup };

@Component({
  selector: 'app-playlist-detail',
  imports: [ModalComponent, RowSkeletonComponent, TvSelectDirective, MusicDownloadButtonComponent, TrackDownloadGlyphComponent,
    ModalFooterComponent,
    CachedSrcDirective,
    TranslatePipe,
    FormsModule,
    NgTemplateOutlet,
    CdkDropList,
    DropListSettleDirective,
    CdkDrag,
    CdkDragHandle,
    ToggleFieldComponent,
    EmptyStateComponent,
    CollapseComponent,
    ModalHeaderComponent,
    ResolveUrlPipe,
    HeroBaseComponent,
    SmartPlaylistEditorComponent, LucideDynamicIcon,
  ],
  templateUrl: './playlist-detail.html',
})
export class PlaylistDetailComponent implements HeroPage {
  protected readonly icons = icons;

  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly api = inject(PlaylistsApiService);
  protected readonly m3uSupported = this.api.m3uSupported;
  private readonly toast = inject(ToastService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);
  readonly tv = inject(TvService);
  private readonly streamingApi = inject(StreamingApiService);
  private readonly autoDownload = inject(AutoDownloadService);
  private readonly mediaStart = inject(MediaStartService);
  private readonly social = inject(SocialApiService);
  private readonly party = inject(PartyService);
  private readonly audio = inject(AudioPlayerService);
  protected readonly musicDownloads = inject(MusicDownloadsService);
  protected readonly partyApi = inject(PartyApiService);
  private readonly auth = inject(AuthService);
  private readonly cardActions = inject(CardActionsService);
  private readonly watchQueue = inject(WatchQueueService);

  /** The signed-in user's id — a member can't edit their own role. */
  readonly myUserId = computed(() => this.auth.user()?.id ?? 0);
  /** Opted out of sharing → hide save + collaborator controls. */
  readonly sharingDisabled = this.auth.sharingDisabled;

  private readonly routeParams = toSignal(this.route.paramMap);
  readonly playlistId = computed(() => Number(this.routeParams()?.get('id')));

  private readonly renameDialog = viewChild<string, ElementRef<HTMLDialogElement>>('renameDialog', { read: ElementRef });
  private readonly settingsDialog = viewChild<string, ElementRef<HTMLDialogElement>>('settingsDialog', { read: ElementRef });
  private readonly membersDialog = viewChild<string, ElementRef<HTMLDialogElement>>('membersDialog', { read: ElementRef });

  readonly loading = signal(true);
  private readonly queuePage = signal(false);
  private readonly storeQueue = computed(() => (this.queuePage() ? this.watchQueue.playlist() : null));
  /** The queue's page follows the store: a clear elsewhere and the next add give it a new id. */
  readonly playlist = linkedSignal<Playlist | null, Playlist | null>({
    source: () => this.storeQueue(),
    computation: (queue, prev) => queue ?? prev?.value ?? null,
  });
  /** The account's queue: rows come from its store, and it plays, reorders and clears through it. */
  readonly isQueue = computed(() => !!this.playlist()?.queue);
  private readonly queueRows = computed(() => (this.isQueue() ? this.watchQueue.rows() : null));
  protected readonly title = computed(() => {
    const p = this.playlist();
    return p?.queue ? this.translate.instant('queue.title') : (p?.name ?? '');
  });
  private readonly heroHost: Element = inject(ElementRef).nativeElement;
  readonly heroChrome = computed(() => ({
    host: this.heroHost,
    title: this.title(),
    menu: this.desktop() || !this.menuActions().length ? null : (anchor: HTMLElement) => this.openMenu(anchor),
  }));
  /** Writable for the optimistic edits; in queue mode the store's next list replaces them. */
  readonly items = linkedSignal<PlaylistItem[] | null, PlaylistItem[]>({
    source: () => this.queueRows(),
    computation: (rows, prev) => rows ?? prev?.value ?? [],
  });
  readonly renameValue = signal('');
  readonly renaming = signal(false);
  // Settings edits stay local until the user clicks "Save".
  readonly savingSettings = signal(false);
  readonly draftAutoRemoveWatched = signal(false);
  readonly draftAutoDownload = signal(false);
  readonly draftAutoPlay = signal(false);
  readonly draftVisibility = signal<PlaylistVisibility>('private');
  // Members / collaboration
  readonly members = signal<PlaylistMember[]>([]);
  readonly memberQuery = signal('');
  readonly memberResults = signal<SocialUser[]>([]);
  readonly memberBusy = signal(false);
  readonly savingBookmark = signal(false);
  /** Auto-download is native-mobile only, so its toggle is hidden elsewhere. */
  readonly showAutoDownload = this.autoDownload.enabled;

  /** Add / remove / reorder items — editor and above. */
  readonly canEditItems = computed(() => {
    const r = this.playlist()?.role;
    return !this.isSmart() && (r === 'owner' || r === 'editor' || r === 'administrator');
  });
  /** Smart playlists are evaluated at read time: no item can be added, removed or moved. */
  readonly isSmart = computed(() => !!this.playlist()?.rules);
  readonly hasTracks = computed(() => this.items().some((i) => i.track));
  /** Rename + settings — administrator and above. */
  readonly canManage = computed(() => {
    const r = this.playlist()?.role;
    return r === 'owner' || r === 'administrator';
  });
  protected readonly desktop = heroDesktopLayout();
  readonly isOwner = computed(() => this.playlist()?.role === 'owner');

  /** Rows of the ⋮ panel, shared by the phone topbar and the desktop button. */
  protected readonly menuActions = computed<CardAction[]>(() => {
    if (this.isQueue()) return [{ labelKey: 'queue.clear', icon: 'trash-2', tone: 'danger', run: () => void this.clearQueue() }];
    const rows: CardAction[] = [];
    if (this.canManage()) {
      if (!this.sharingDisabled()) rows.push({ labelKey: 'playlists.members', icon: 'users', run: () => void this.openMembers() });
      rows.push(
        { labelKey: 'playlists.settings', icon: 'settings', run: () => this.openSettings() },
        { labelKey: 'playlists.rename', icon: 'pencil', run: () => this.openRename() },
      );
    }
    // The server exports music tracks only.
    if (this.hasTracks() && this.m3uSupported()) rows.push({ labelKey: 'playlists.export_m3u', icon: 'download', run: () => void this.exportM3u() });
    if (this.isOwner()) rows.push({ labelKey: 'common.delete', icon: 'trash-2', tone: 'danger', section: 'danger', run: () => void this.deletePlaylist() });
    return rows;
  });

  protected openMenu(anchor: HTMLElement): void {
    const pl = this.playlist();
    if (!pl) return;
    this.cardActions.register({ actions: this.menuActions(), anchor, placement: 'button', title: this.title(), imageUrl: pl.posters[0] ?? null, imageAspect: 'square' });
    this.cardActions.show();
  }

  /** One line naming the match mode, rule count, sort and limit. */
  readonly rulesSummary = computed(() => {
    const r: SmartRules | null | undefined = this.playlist()?.rules;
    if (!r) return '';
    return this.translate.instant(r.limit ? 'playlists.summary_limit' : 'playlists.summary', {
      match: this.translate.instant(r.match === 'all' ? 'playlists.match_all' : 'playlists.match_any'),
      count: r.criteria.length,
      sort: this.translate.instant('playlists.sort_' + r.sort.by),
      limit: r.limit,
    });
  });

  protected readonly formatDuration = formatDuration;

  readonly expandedSeries = signal<Set<number>>(new Set());

  toggleSeries(seriesId: number) {
    this.expandedSeries.update((s) => {
      const next = new Set(s);
      if (next.has(seriesId)) next.delete(seriesId);
      else next.add(seriesId);
      return next;
    });
  }

  /** Episode items grouped by their series. Episodes are always kept in
   *  SERIES order (season, then episode), independent of playlist position. */
  readonly seriesGroups = computed<PlaylistSeriesGroup[]>(() => {
    const groups = new Map<number, PlaylistSeriesGroup>();
    for (const it of this.items()) {
      if (!it.episode) continue;
      let g = groups.get(it.media.id);
      if (!g) {
        g = { seriesId: it.media.id, media: it.media, episodes: [] };
        groups.set(it.media.id, g);
      }
      g.episodes.push(it);
    }
    for (const g of groups.values()) {
      g.episodes.sort(
        (a, b) =>
          (a.episode?.season?.seasonNumber ?? 0) - (b.episode?.season?.seasonNumber ?? 0) ||
          (a.episode?.episodeNumber ?? 0) - (b.episode?.episodeNumber ?? 0),
      );
    }
    return [...groups.values()];
  });

  /** Grouped-view root entries (movies + one block per series) in first-appearance order: the order the user reorders. */
  readonly groupedEntries = computed<PlaylistGroupedEntry[]>(() => {
    const seriesById = new Map<number, PlaylistSeriesGroup>();
    for (const g of this.seriesGroups()) seriesById.set(g.seriesId, g);
    const entries: PlaylistGroupedEntry[] = [];
    const seenSeries = new Set<number>();
    for (const it of this.items()) {
      // The queue plays in its own order: no series block, which would regroup episodes.
      if (!it.episode || this.isQueue()) {
        entries.push({ kind: 'movie', item: it });
      } else if (!seenSeries.has(it.media.id)) {
        seenSeries.add(it.media.id);
        const group = seriesById.get(it.media.id);
        if (group) entries.push({ kind: 'series', group });
      }
    }
    return entries;
  });

  private episodeCode(ep: NonNullable<PlaylistItem['episode']>): string {
    const s = ep.season?.seasonNumber;
    const end =
      ep.endEpisodeNumber && ep.endEpisodeNumber !== ep.episodeNumber
        ? `-${ep.endEpisodeNumber}`
        : '';
    return s != null ? `S${s}E${ep.episodeNumber}${end}` : `E${ep.episodeNumber}${end}`;
  }

  episodeLabel(ep: NonNullable<PlaylistItem['episode']>): string {
    const code = this.episodeCode(ep);
    return ep.title ? `${code} · ${ep.title}` : code;
  }

  protected itemTitle(it: PlaylistItem): string {
    return it.track?.title ?? (it.episode?.title || it.media.title);
  }

  protected itemSubtitle(it: PlaylistItem): string {
    if (it.track) return `${it.track.artists.join(', ')} · ${it.track.albumTitle}`;
    const min = it.episode ? it.episode.runtime : it.media.runtime;
    const runtime = min ? `${min} ${this.translate.instant('common.min')}` : null;
    const lead = it.episode ? [this.episodeCode(it.episode), it.media.title] : [it.media.year ? String(it.media.year) : null];
    return [...lead, runtime].filter(Boolean).join(' · ');
  }

  private itemSeconds(it: PlaylistItem): number | null {
    if (it.track) return it.track.durationSeconds;
    const min = it.episode ? it.episode.runtime : it.media.runtime;
    return min ? min * 60 : null;
  }

  protected readonly totalDuration = computed(() =>
    formatDuration(this.items().reduce((sum, i) => sum + (this.itemSeconds(i) ?? 0), 0) || null),
  );

  protected openItemMenu(item: PlaylistItem, anchor: HTMLElement): void {
    const actions: CardAction[] = [
      { labelKey: 'playlists.view_details', icon: 'info', route: this.itemLink(item).join('/'), run: () => undefined },
      ...(item.track && this.musicDownloads.available()
        ? [{ labelKey: this.musicDownloads.itemIds().has(item.track.itemId) ? 'downloads.remove_from_device' : 'downloads.download', icon: 'download', run: () => this.toggleTrackDownload(item) }]
        : []),
      ...(item.track ? [] : [{ labelKey: item.watched ? 'media_card.mark_unwatched' : 'media_card.mark_watched', icon: 'check', run: () => void this.toggleItemWatched(item) }]),
      ...(this.canEditItems() ? [{ labelKey: this.isQueue() ? 'queue.remove' : 'common.delete', icon: 'trash-2', tone: 'danger' as const, section: 'danger', run: () => void this.removeItem(item) }] : []),
    ];
    const thumb = item.track?.posterUrl ?? this.itemThumb(item);
    this.cardActions.register({ actions, anchor, placement: 'button', title: this.itemTitle(item), subtitle: this.itemSubtitle(item), imageUrl: thumb, imageAspect: item.track ? 'square' : 'landscape' });
    this.cardActions.show();
  }

  protected openSeriesMenu(group: PlaylistSeriesGroup, anchor: HTMLElement): void {
    const actions: CardAction[] = [
      { labelKey: 'playlists.view_details', icon: 'info', route: mediaDetailLink(group.media.type, group.seriesId).join('/'), run: () => undefined },
      ...(this.canEditItems() ? [{ labelKey: 'common.delete', icon: 'trash-2', tone: 'danger' as const, section: 'danger', run: () => void this.removeSeries(group) }] : []),
    ];
    const subtitle = this.translate.instant('playlists.episodes_count', { count: group.episodes.length });
    this.cardActions.register({ actions, anchor, placement: 'button', title: group.media.title, subtitle, imageUrl: group.media.fanartUrl ?? group.media.posterUrl, imageAspect: 'landscape' });
    this.cardActions.show();
  }

  episodeLink(it: PlaylistItem): string[] {
    return ['/series', String(it.media.id), 'episode', String(it.episode!.id)];
  }

  /** Route for a row: the episode page for an episode item, else the movie or
   *  series detail. */
  itemLink(it: PlaylistItem): string[] {
    if (it.episode) return this.episodeLink(it);
    return mediaDetailLink(it.media.type, it.media.id);
  }

  itemThumb(it: PlaylistItem): string | null {
    // Prefer a landscape image (episode still, else the movie/series fanart),
    // like the history list; fall back to the poster.
    return it.episode?.stillUrl ?? it.media.fanartUrl ?? it.media.posterUrl ?? null;
  }

  // ── Playback ──

  /** Items in the grouped view's order (movies, series blocks, episodes in series order): playback follows it so the queue matches what is shown. */
  readonly orderedItems = computed<PlaylistItem[]>(() => {
    const out: PlaylistItem[] = [];
    for (const e of this.groupedEntries()) {
      if (e.kind === 'movie') out.push(e.item);
      else out.push(...e.group.episodes);
    }
    return out;
  });

  /** Map a playlist row to a queue item. The file id is resolved later (on
   *  launch / advance) since the playlist payload doesn't carry it. */
  private toQueueItem(it: PlaylistItem): QueueItem {
    return {
      mediaId: it.media.id,
      episodeId: it.episode?.id ?? undefined,
      title: it.media.title,
      episodeTitle: it.episode ? this.episodeLabel(it.episode) : undefined,
      fanartUrl: it.media.fanartUrl ?? null,
      stillUrl: it.episode?.stillUrl ?? null,
    };
  }

  /** Play the whole playlist, starting at the first unwatched item (or the
   *  first item when everything is watched). */
  watchTogether(): void {
    const pl = this.playlist();
    if (pl) this.party.createRequest.set({ title: this.title(), playlistId: pl.id });
  }

  /** Video and music entries play through different players: a mixed playlist plays the kind of the row it starts from. */
  private readonly videoItems = computed(() => this.orderedItems().filter((i) => !i.track));
  private readonly trackItems = computed(() => this.orderedItems().filter((i) => i.track));

  private toTrackRequest(it: PlaylistItem): MusicTrackRequest {
    const t = it.track!;
    return {
      itemId: t.itemId,
      mediaId: t.mediaId,
      title: t.title,
      artists: t.artists.join(', '),
      albumTitle: t.albumTitle,
      coverUrl: t.posterUrl,
      durationSeconds: t.durationSeconds,
      gain: t.gain,
      peak: t.peak,
      albumGain: null,
      albumPeak: null,
    };
  }

  protected readonly trackIds = computed(() => this.trackItems().map((i) => i.track!.itemId));
  protected readonly tracksSource = () => Promise.resolve(this.trackItems().map((i) => this.toTrackRequest(i)));

  protected toggleTrackDownload(item: PlaylistItem): void {
    const id = item.track!.itemId;
    void (this.musicDownloads.itemIds().has(id) ? this.musicDownloads.remove([id]) : this.musicDownloads.download([this.toTrackRequest(item)]));
  }

  playAll(): void {
    const first = this.orderedItems()[0];
    if (!first) return;
    // The head, watched or not: the queue is what is left to see.
    if (this.isQueue()) return void this.mediaStart.playRow(first);
    if (first.track) return this.playTracks(0, false);
    const list = this.videoItems();
    const firstUnwatched = list.findIndex((i) => !i.watched);
    void this.launchQueue(firstUnwatched >= 0 ? firstUnwatched : 0);
  }

  shuffleAll(): void {
    this.playTracks(0, true);
  }

  private playTracks(startIndex: number, shuffle: boolean): void {
    void this.audio.playTracks(this.trackItems().map((i) => this.toTrackRequest(i)), startIndex, { shuffle });
  }

  /** Play from a specific row, queueing the rest of the playlist after it. */
  playFrom(item: PlaylistItem): void {
    if (this.isQueue()) return void this.mediaStart.playRow(item);
    if (item.track) {
      const index = this.trackItems().findIndex((i) => i.itemId === item.itemId);
      if (index >= 0) this.playTracks(index, false);
      return;
    }
    const index = this.videoItems().findIndex((i) => i.itemId === item.itemId);
    if (index >= 0) void this.launchQueue(index);
  }

  private async launchQueue(startIndex: number): Promise<void> {
    const p = this.playlist();
    if (!p) return;
    const items = this.videoItems().map((i) => ({ media: i.media, queue: this.toQueueItem(i) }));
    const launched = await this.mediaStart.startFromPlaylist(p.id, items, startIndex, p.autoPlay);
    if (!launched) {
      this.toast.error(this.translate.instant('playlists.item_unavailable'));
    }
  }

  private patchItem(itemId: number, patch: Partial<PlaylistItem>): void {
    this.items.update((list) => list.map((i) => (i.itemId === itemId ? { ...i, ...patch } : i)));
  }

  /** Toggle the viewer's watched state for a movie or episode item. */
  async toggleItemWatched(item: PlaylistItem): Promise<void> {
    const nextWatched = !item.watched;
    this.patchItem(item.itemId, {
      watched: nextWatched,
      progressPercent: nextWatched ? 100 : 0,
    });
    try {
      const state = await this.streamingApi.toggleWatched(
        item.media.id,
        undefined,
        item.episode?.id ?? undefined,
      );
      // The server drops a watched row on auto-remove playlists (owner-scoped): mirror it by removing, not flagging.
      if (state.completed && this.playlist()?.autoRemoveWatched && this.isOwner()) {
        this.items.update((list) => list.filter((i) => i.itemId !== item.itemId));
      } else {
        this.patchItem(item.itemId, {
          watched: state.completed,
          progressPercent: state.completed ? 100 : 0,
        });
      }
    } catch {
      // Revert on failure (global interceptor surfaces the error).
      this.patchItem(item.itemId, {
        watched: item.watched,
        progressPercent: item.progressPercent,
      });
    }
  }

  constructor() {
    // The router reuses this component across playlists; reload on id change.
    effect(() => {
      const id = this.playlistId();
      // `load` reads the queue store: tracked, a clear would reload the deleted id.
      if (Number.isFinite(id) && id > 0) untracked(() => void this.load(id));
    });
  }

  private async load(id: number): Promise<void> {
    this.loading.set(true);
    try {
      // The store already holds the known queue's rows: don't read them a second time.
      const [playlist, items] = await Promise.all([this.api.get(id), this.watchQueue.playlist()?.id === id ? null : this.api.items(id)]);
      this.queuePage.set(!!playlist.queue);
      this.playlist.set(playlist);
      if (playlist.queue) await this.watchQueue.refresh();
      else this.items.set(items ?? []);
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.loading.set(false);
    }
  }

  // ── Smart rules and M3U ──
  onRulesSaved(): void {
    void this.load(this.playlistId());
  }

  async exportM3u(): Promise<void> {
    const p = this.playlist();
    if (!p) return;
    try {
      const { blob, filename } = await this.api.exportM3u(p.id);
      await saveFile(blob, filename ?? `${safeFileName(p.name, 'playlist')}.m3u8`);
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }

  // ── Settings ──
  openSettings() {
    const p = this.playlist();
    if (!p) return;
    this.draftAutoRemoveWatched.set(p.autoRemoveWatched);
    this.draftAutoDownload.set(this.autoDownload.isAutoDownload(p.id));
    this.draftAutoPlay.set(p.autoPlay);
    this.draftVisibility.set(p.visibility);
    this.settingsDialog()?.nativeElement.showModal();
  }

  closeSettings() {
    this.settingsDialog()?.nativeElement.close();
  }

  async saveSettings(): Promise<void> {
    const p = this.playlist();
    if (!p) return;
    this.savingSettings.set(true);
    try {
      const updated = await this.api.update(p.id, {
        ...(this.isSmart() ? {} : { autoRemoveWatched: this.draftAutoRemoveWatched() }),
        autoPlay: this.draftAutoPlay(),
        visibility: this.draftVisibility(),
      });
      this.playlist.set(updated);
      // Auto-download is stored on-device only, not on the server.
      this.autoDownload.setAutoDownload(p.id, this.draftAutoDownload());
      this.toast.success(this.translate.instant('playlists.saved'));
      this.closeSettings();
      // Kick the reconciler now so enabling it starts fetching immediately.
      if (this.draftAutoDownload()) void this.autoDownload.reconcile('settings');
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.savingSettings.set(false);
    }
  }

  // ── Members (collaboration) ──
  async openMembers(): Promise<void> {
    const p = this.playlist();
    if (!p) return;
    this.memberQuery.set('');
    this.memberResults.set([]);
    this.membersDialog()?.nativeElement.showModal();
    try {
      this.members.set(await this.api.members(p.id));
    } catch {
      // Errors surfaced by the global interceptor.
    }
    // Propose connectable members right away, before the user types.
    void this.onMemberQuery('');
  }

  /** Search connectable members; an empty query returns default suggestions,
   *  so results appear as soon as the field is focused. */
  async onMemberQuery(q: string): Promise<void> {
    this.memberQuery.set(q);
    const query = q.trim();
    try {
      const found = await this.social.searchConnectable(query);
      if (this.memberQuery().trim() !== query) return; // stale response
      const memberIds = new Set(this.members().map((m) => m.userId));
      this.memberResults.set(found.filter((u) => !memberIds.has(u.id)));
    } catch {
      this.memberResults.set([]);
    }
  }

  async addMember(user: SocialUser, role: PlaylistShareRole = 'editor'): Promise<void> {
    const p = this.playlist();
    if (!p || this.memberBusy()) return;
    this.memberBusy.set(true);
    try {
      this.members.set(await this.api.addMember(p.id, user.id, role));
      this.memberResults.update((r) => r.filter((u) => u.id !== user.id));
    } finally {
      this.memberBusy.set(false);
    }
  }

  async changeMemberRole(userId: number, role: PlaylistShareRole): Promise<void> {
    const p = this.playlist();
    if (!p || this.memberBusy()) return;
    this.memberBusy.set(true);
    try {
      this.members.set(await this.api.addMember(p.id, userId, role));
    } finally {
      this.memberBusy.set(false);
    }
  }

  async removeMember(userId: number): Promise<void> {
    const p = this.playlist();
    if (!p || this.memberBusy()) return;
    this.memberBusy.set(true);
    try {
      this.members.set(await this.api.removeMember(p.id, userId));
    } finally {
      this.memberBusy.set(false);
    }
  }

  // ── Save (bookmark someone else's playlist) ──
  async toggleSave(): Promise<void> {
    const p = this.playlist();
    if (!p || this.savingBookmark()) return;
    const next = !p.saved;
    this.savingBookmark.set(true);
    // Optimistic flip.
    this.playlist.set({ ...p, saved: next });
    try {
      if (next) await this.api.save(p.id);
      else await this.api.unsave(p.id);
      this.toast.success(
        this.translate.instant(next ? 'playlists.saved_added' : 'playlists.saved_removed'),
      );
    } catch {
      this.playlist.set({ ...p, saved: p.saved }); // revert
    } finally {
      this.savingBookmark.set(false);
    }
  }

  // ── Rename ──
  openRename() {
    const p = this.playlist();
    if (!p) return;
    this.renameValue.set(p.name);
    this.renameDialog()?.nativeElement.showModal();
  }

  closeRename() {
    this.renameDialog()?.nativeElement.close();
  }

  async confirmRename(): Promise<void> {
    const p = this.playlist();
    const name = this.renameValue().trim();
    if (!p || !name) return;
    this.renaming.set(true);
    try {
      const updated = await this.api.update(p.id, { name });
      this.playlist.set(updated);
      this.closeRename();
      this.toast.success(this.translate.instant('playlists.saved'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.renaming.set(false);
    }
  }

  // ── Delete ──
  async deletePlaylist(): Promise<void> {
    const p = this.playlist();
    if (!p) return;
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('playlists.delete_title'),
      message: this.translate.instant('playlists.delete_confirm', {
        name: p.name,
      }),
      confirmLabel: this.translate.instant('common.delete'),
      variant: 'danger',
    });
    if (!confirmed) return;
    try {
      await this.api.remove(p.id);
      this.toast.success(this.translate.instant('playlists.deleted_toast'));
      void this.router.navigate(['/playlists']);
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    }
  }

  async clearQueue(): Promise<void> {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('queue.clear'),
      message: this.translate.instant('queue.clear_confirm'),
      confirmLabel: this.translate.instant('queue.clear'),
      variant: 'danger',
    });
    if (!confirmed) return;
    await this.watchQueue.clear();
    if (!this.watchQueue.playlist()) void this.router.navigate(['/playlists']);
  }

  // ── Reorder (persists itemId order) ──
  private persistOrder(): void {
    const id = this.playlist()?.id;
    if (id == null) return;
    const ids = this.items().map((i) => i.itemId);
    if (this.isQueue()) return void this.watchQueue.reorder(ids);
    this.api
      .reorder(id, ids)
      .catch(() => {
        // Reload so the shown order is the stored one when the save fails.
        void this.load(id);
      });
  }

  // ── Grouped reorder: reorders the root media (movies + series blocks);
  //    episodes stay in series order inside their block. ──
  private applyGroupedOrder(entries: PlaylistGroupedEntry[]): void {
    const ids: number[] = [];
    for (const e of entries) {
      if (e.kind === 'movie') ids.push(e.item.itemId);
      else for (const ep of e.group.episodes) ids.push(ep.itemId);
    }
    const byId = new Map(this.items().map((i) => [i.itemId, i]));
    this.items.set(ids.map((id) => byId.get(id)).filter((x): x is PlaylistItem => !!x));
    this.persistOrder();
  }

  dropGroup(event: CdkDragDrop<PlaylistGroupedEntry[]>): void {
    const entries = [...this.groupedEntries()];
    moveItemInArray(entries, event.previousIndex, event.currentIndex);
    this.applyGroupedOrder(entries);
  }

  moveGroup(index: number, delta: number): void {
    const entries = [...this.groupedEntries()];
    const target = index + delta;
    if (target < 0 || target >= entries.length) return;
    [entries[index], entries[target]] = [entries[target], entries[index]];
    this.applyGroupedOrder(entries);
  }

  // ── Remove item ──
  async removeItem(item: PlaylistItem): Promise<void> {
    const id = this.playlist()?.id;
    if (id == null) return;
    const title = item.track?.title ?? (item.episode ? this.episodeLabel(item.episode) : item.media.title);
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('playlists.remove_item_title'),
      message: this.translate.instant('playlists.remove_item_confirm', {
        title,
      }),
      confirmLabel: this.translate.instant('playlists.remove_item_action'),
      variant: 'danger',
    });
    if (!confirmed) return;
    this.items.update((list) => list.filter((i) => i.itemId !== item.itemId));
    try {
      await (this.isQueue() ? this.watchQueue.remove(item) : this.api.removeItem(id, item.itemId));
    } catch {
      void this.load(id);
    }
  }

  /** Remove every episode of a series from the playlist (grouped view). */
  async removeSeries(group: PlaylistSeriesGroup): Promise<void> {
    const id = this.playlist()?.id;
    if (id == null) return;
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('playlists.remove_series_title'),
      message: this.translate.instant('playlists.remove_series_confirm', {
        title: group.media.title,
        count: group.episodes.length,
      }),
      confirmLabel: this.translate.instant('playlists.remove_item_action'),
      variant: 'danger',
    });
    if (!confirmed) return;
    const ids = new Set(group.episodes.map((e) => e.itemId));
    this.items.update((list) => list.filter((i) => !ids.has(i.itemId)));
    try {
      await this.api.removeItemsByMedia(id, group.seriesId);
    } catch {
      void this.load(id);
    }
  }
}
