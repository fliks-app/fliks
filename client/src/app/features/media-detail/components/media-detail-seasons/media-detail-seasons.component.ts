import type { CardAction } from '../../../../core/services/card-actions.service';
import {
  Component,
  ElementRef,
  computed,
  linkedSignal,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { NgTemplateOutlet, UpperCasePipe } from '@angular/common';
import { RouterLink } from '@angular/router';
import { DownloadManagerService } from '../../../../core/services/download-manager.service';
import { isActive } from '../../../../core/services/download-status';
import { DownloadActionsService } from '../../../../core/services/download-actions.service';
import { DownloadStatusComponent } from '../../../../shared/components/download-status/download-status';
import type { DownloadTask } from '../../../../core/services/download-cache.service';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { contributionIcon, icons } from '../../../../shared/icons';
import { HorizontalScrollerComponent } from '../../../../shared/components/horizontal-scroller';
import { centerRailOnCard } from '../../../../shared/utils/center-rail';
import { MediaCardComponent } from '../../../../shared/components/media-card/media-card';
import { DropdownMenuComponent } from '../../../../shared/components/dropdown-menu';
import { PopoverMenuComponent } from '../../../../shared/components/popover-menu';
import { DropdownOptionComponent } from '../../../../shared/components/dropdown-option/dropdown-option';
import { TvRowDirective } from '../../../../shared/directives/tv-row.directive';
import { SynopsisComponent } from '../../../../shared/components/synopsis/synopsis';
import { DetailSectionComponent } from '../../../../shared/components/detail-section/detail-section';
import {
  Episode,
  Media,
  Season,
} from '../../../../core/services/api/media.service';
import {
  episodeBadgeLabel,
  episodeUnreleased,
  filesForEpisode,
  filterSeasonEpisodesOnDisk,
  onDiskEpisodeNumbers,
  seasonsVisibleWithDiskFilter,
} from '../../media-detail.utils';
import { PlayableMediaService } from '../../../../core/services/playable-media.service';
import { AddToPlaylistService } from '../../../../core/services/add-to-playlist.service';
import { WatchQueueService } from '../../../../core/services/watch-queue.service';
import { TvService } from '../../../../core/services/tv.service';
import { ShareRequest, ShareService, titleShare } from '../../../../core/services/share.service';
import { SpoilerService } from '../../../../core/services/spoiler.service';
import { DeviceService } from '../../../../core/services/device.service';
import { DisplaySettingsService } from '../../../../core/services/display-settings.service';
import { LocaleDatePipe } from '../../../../core/pipes/locale-date.pipe';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { MediaLinkPipe } from '../../../../core/pipes/media-link.pipe';
import { mediaQuerySignal } from '../../../../core/utils/viewport';
import { SeasonLabelPipe } from '../../../../core/pipes/season-label.pipe';
import { ResolveUrlPipe } from '../../../../core/pipes/resolve-url.pipe';
import { CachedSrcDirective } from '../../../../shared/directives/cached-src.directive';
import { MetadataEditorService } from '../../../../core/services/metadata-editor.service';
import { MediaActionsController } from '../../../../shared/utils/media-actions-controller';
import { AcquisitionViewService, renderAcquisitionText } from '../../../../core/acquisition/acquisition-view';
import { translatePlural } from '../../../../core/pipes/translate-plural.pipe';
import { AcquisitionLineComponent } from '../../../../shared/components/acquisition-line/acquisition-line';
import { acquisitionGlyph, needsAttention, packActive, packWorth, type AcquisitionView } from '../../../../shared/utils/acquisition-status';
import type { SeriesAcquisition } from '../../series-acquisition';
import { NO_DOWNLOADS, splitDownloads, type TitleDownloads } from '../../../../core/utils/player.utils';

const LS_EPISODE_VIEW = 'fliks.mediaDetail.episodeView';

type EpisodeView = 'grid' | 'list';

/** What a season shows beside its name: its pack's progress, else a dot when something in it needs a look. */
type SeasonMarker = { kind: 'pack'; percent: number | null; title: string } | { kind: 'attention'; title: string };

function readEpisodeViewFromStorage(): EpisodeView {
  if (typeof localStorage === 'undefined') return 'grid';
  try {
    return localStorage.getItem(LS_EPISODE_VIEW) === 'list' ? 'list' : 'grid';
  } catch {
    return 'grid';
  }
}

@Component({
  selector: 'app-media-detail-seasons',
  imports: [MediaLinkPipe, TranslatePluralPipe, TranslatePipe, UpperCasePipe, SeasonLabelPipe, NgTemplateOutlet, RouterLink, LocaleDatePipe, HorizontalScrollerComponent, DetailSectionComponent, MediaCardComponent, DropdownMenuComponent, PopoverMenuComponent, DropdownOptionComponent, TvRowDirective, SynopsisComponent, LucideDynamicIcon, ResolveUrlPipe, CachedSrcDirective, AcquisitionLineComponent, DownloadStatusComponent],
  templateUrl: './media-detail-seasons.component.html',
})
export class MediaDetailSeasonsComponent {
  protected readonly icons = icons;

  /** A title link stacks the episode page the same way its card does. */
  private readonly playableMedia = inject(PlayableMediaService);
  private readonly addToPlaylist = inject(AddToPlaylistService);
  protected readonly watchQueue = inject(WatchQueueService);
  private readonly translate = inject(TranslateService);
  readonly tv = inject(TvService);
  /** Tailwind `lg`, where the season column stands beside the episodes. */
  protected readonly wide = mediaQuerySignal('(min-width: 1024px)');
  protected readonly editor = inject(MetadataEditorService);
  readonly shares = inject(ShareService);
  private readonly spoilers = inject(SpoilerService);
  private readonly device = inject(DeviceService);
  private readonly displaySettings = inject(DisplaySettingsService);
  private readonly downloads = inject(DownloadManagerService);
  private readonly downloadActions = inject(DownloadActionsService);
  private readonly acquisitionViews = inject(AcquisitionViewService);
  readonly media = input.required<Media>();
  /** The acquisition facts of each season and episode, built by the page. */
  readonly acquisition = input<SeriesAcquisition | null>(null);
  readonly selectedSeason = input<Season | null>(null);
  readonly activeSeasonId = input.required<number | null>();
  readonly episodesHasFileOnly = input(false);

  /** Onglets saisons : masque les saisons vides quand « épisodes sur disque uniquement ». */
  readonly displaySeasons = computed(() =>
    seasonsVisibleWithDiskFilter(this.media(), this.episodesHasFileOnly()),
  );
  readonly filteredEpisodes = input.required<Episode[]>();
  readonly seasonBusyId = input<number | null>(null);
  readonly watchedEpisodeIds = input<Set<number>>(new Set());
  readonly episodeProgress = input<Record<number, number>>({});
  readonly isAdmin = input(false);
  /** Viewer can submit a request (regular requester). Surfaces the
   *  Demander entry for any season that still has missing episodes. */
  readonly canRequest = input(false);
  /** Season numbers already covered by an active request from the
   *  viewer — those rows skip the Demander entry. */
  readonly userRequestedSeasonNumbers = input<number[]>([]);
  /** Hide the action bar (season select, bulk actions). Used by the
   *  "More from season X" block on episode detail pages. */
  readonly hideControls = input(false);
  /** Optional override for the horizontal-scroller title. Defaults to
   *  the generic "Episodes" string when null. */
  readonly sectionTitle = input<string | null>(null);
  /** Episode the page is already showing — its card is framed instead of hidden. */
  readonly activeEpisodeId = input<number | null>(null);
  /** Off for siblings of the on-screen episode (same still, same place, so the morph would read as a jump); on from the series page. */
  protected readonly episodeMorph = computed(() => this.activeEpisodeId() == null);

  /** Season ids the viewer has liked — drives the season heart entry. */
  readonly likedSeasonIds = input<number[]>([]);
  readonly likedEpisodeIds = input<number[]>([]);

  /** Card the rail lands on: the shown episode, else the resume one; centred here since the rail only exists once this component rendered. */
  private readonly centerTarget = computed(() => {
    const active = this.activeEpisodeId();
    if (active != null) return active;
    const watched = this.watchedEpisodeIds();
    return (
      this.filteredEpisodes().find((e) => e.hasFile && !watched.has(e.id))?.id ?? null
    );
  });

  /** Keeps the card the rail centres on built from the first pass. */
  protected readonly centerIndex = computed(() => {
    const id = this.centerTarget();
    return id == null ? null : this.filteredEpisodes().findIndex((e) => e.id === id);
  });
  protected readonly episodeKey = (ep: Episode) => ep.id;

  readonly selectSeason = output<number>();
  readonly episodesHasFileOnlyChange = output<boolean>();
  readonly toggleSeasonMonitored = output<Season>();
  readonly toggleSeasonWatched = output<{ season: Season; watched: boolean }>();
  readonly toggleEpisodeWatched = output<{ episode: Episode; watched: boolean }>();
  /** Viewer (regular requester) asks to (re-)request this season. */
  readonly requestSeason = output<Season>();
  /** Toggle the viewer's like on this season (emits the season id). */
  readonly downloadSeason = output<Season>();
  readonly optimizeSeason = output<Season>();
  readonly downloadEpisode = output<{ season: Season; episode: Episode }>();
  /** Selected episodes, regrouped by season. */
  readonly downloadSelected = output<Season[]>();
  readonly toggleSeasonLike = output<number>();
  readonly toggleEpisodeLike = output<number>();
  readonly seasonWatchedBusyId = input<number | null>(null);

  /** The season dropdown's plugin rows (`media.group.actions`); empty without plugins. */
  private readonly seasonActions = new MediaActionsController({
    base: () => ({ mediaId: this.media().id, kind: 'series', level: 'group', groupId: this.selectedSeason()?.id }),
    facts: () => ({
      isAdmin: this.isAdmin(),
      hasFiles: onDiskEpisodeNumbers(this.selectedSeason()?.episodes ?? []).size > 0,
      isMonitored: this.selectedSeason()?.monitored ?? false,
      identified: true,
    }),
    trackingScope: () => {
      const season = this.selectedSeason();
      return season ? { kind: 'season', seasonNumber: season.seasonNumber } : null;
    },
  });

  readonly seasonActionItems = this.seasonActions.rows;
  protected readonly iconOf = contributionIcon;
  readonly seasonMenuOpen = signal(false);
  /** Stays true once opened, so the rows last through the closing animation. */
  readonly seasonMenuBuilt = linkedSignal<boolean, boolean>({ source: this.seasonMenuOpen, computation: (open, prev) => open || !!prev?.value });
  readonly seasonSubOpen = signal<string | null>(null);
  readonly seasonSubAnchor = signal<HTMLElement | null>(null);
  /** Touch and TV menus are a sheet, where a submenu replaces the list instead of flying out beside it. */
  readonly menuSheet = computed(() => this.tv.isTv() || this.device.isTouch());
  readonly sheetSeasonSub = computed(() => {
    const open = this.seasonSubOpen();
    return this.menuSheet() && open ? this.seasonActionItems().find((i) => i.id === open && i.children?.length) : undefined;
  });

  toggleSeasonSub(id: string, anchor: HTMLElement): void {
    if (this.seasonSubOpen() === id) return this.closeSeasonSub();
    this.seasonSubAnchor.set(anchor);
    this.seasonSubOpen.set(id);
  }

  closeSeasonSub(): void {
    this.seasonSubOpen.set(null);
    this.seasonSubAnchor.set(null);
  }

  closeSeasonMenu(): void {
    this.closeSeasonSub();
    this.seasonMenuOpen.set(false);
  }

  /** A picked row closes the menu; the toggle row and padding clicks leave it open. */
  closeSeasonMenuOnItem(event: Event): void {
    if ((event.target as HTMLElement | null)?.closest('a, button')) this.closeSeasonMenu();
  }
  readonly seasonActionPending = (actionId: string | undefined) =>
    this.seasonActions.isBusy(actionId) || this.seasonActions.isDisabled(actionId);

  private describe(id: number, kind: 'seasons' | 'episodes'): AcquisitionView | null {
    const facts = this.acquisition()?.[kind].get(id);
    return facts ? this.acquisitionViews.describe(facts) : null;
  }

  /** The view of each missing episode on screen, for its progress bar. */
  private readonly episodeViews = computed(() => {
    const map = new Map<number, AcquisitionView>();
    for (const e of this.filteredEpisodes()) {
      const v = e.hasFile ? null : this.describe(e.id, 'episodes');
      if (v) map.set(e.id, v);
    }
    return map;
  });

  /** Percent of the transfer bringing the episode, its own or its season's pack; null when none. */
  episodeTransferPercent(ep: Episode): number | null {
    return this.episodeViews().get(ep.id)?.percent ?? null;
  }

  episodeFacts(ep: Episode) {
    return this.acquisition()?.episodes.get(ep.id) ?? null;
  }

  protected readonly seasonMarkers = computed(() => {
    this.translate.currentLang();
    const markers = new Map<number, SeasonMarker>();
    for (const s of this.media().seasons ?? []) {
      const pack = this.describe(s.id, 'seasons');
      if (pack && packActive(pack)) {
        markers.set(s.id, { kind: 'pack', percent: acquisitionGlyph(pack)?.percent ?? null, title: pack.line ? renderAcquisitionText(this.translate, pack.line) : '' });
        continue;
      }
      let count = pack && packWorth(pack) ? 1 : 0;
      for (const e of s.episodes) {
        const v = e.hasFile ? null : this.describe(e.id, 'episodes');
        if (v && needsAttention(v) && !v.viaPack) count++;
      }
      if (count) markers.set(s.id, { kind: 'attention', title: translatePlural(this.translate, 'acquisition.marker.attention', count) });
    }
    return markers;
  });

  /** Every episode with a file in the season is in the watched set. */
  seasonFullyWatched(season: Season | null): boolean {
    if (!season) return false;
    const watched = this.watchedEpisodeIds();
    let total = 0;
    for (const ep of season.episodes ?? []) {
      if (!ep.hasFile) continue;
      total++;
      if (!watched.has(ep.id)) return false;
    }
    return total > 0;
  }

  tabEpisodeCount(season: Season): number {
    return filterSeasonEpisodesOnDisk(season, this.episodesHasFileOnly()).length;
  }

  /** TVDB reports a bare year, which date formatting would widen into a day. */
  seasonAirDateIsYearOnly(season: Season): boolean {
    return /^\d{4}$/.test(season.airDate ?? '');
  }

  hasFiles(season: Season): boolean {
    return season.episodes.some((e) => e.hasFile);
  }

  /** A season with every file on disk has nothing left to grab, so its eye-off icon is noise. */
  showUnmonitored(season: Season): boolean {
    return !season.monitored && !(season.episodes.length > 0 && season.episodes.every((e) => e.hasFile));
  }

  seasonWatchedCount(season: Season): number {
    const watched = this.watchedEpisodeIds();
    return (season.episodes ?? []).filter((ep) => watched.has(ep.id)).length;
  }

  /** Card row or detail list, kept local since nothing outside reacts to it; TV gets the choice too (each list row is an `appTvRow`). */
  readonly episodeView = signal<EpisodeView>(readEpisodeViewFromStorage());
  readonly canSwitchEpisodeView = computed(() => !this.hideControls());
  readonly showEpisodeList = computed(
    () => this.canSwitchEpisodeView() && (this.selectMode() || this.episodeView() === 'list'),
  );

  readonly selectMode = signal(false);
  readonly selectedEpisodeIds = signal<ReadonlySet<number>>(new Set());
  protected readonly emptySelection: ReadonlySet<number> = new Set();
  protected seasonShare(seasonId: number, label: string): ShareRequest {
    return titleShare(this.media().id, `${this.media().title} · ${label}`, { seasonId });
  }

  /** The selected episodes as a share request, when sharing them is offered. */
  readonly selectedShare = computed<ShareRequest | null>(() => {
    const ids = [...this.selectedEpisodeIds()];
    if (!ids.length) return null;
    const mediaId = this.media().id;
    const name = this.media().title;
    const one = ids.length === 1 ? this.media().seasons?.flatMap((s) => s.episodes ?? []).find((e) => e.id === ids[0]) : undefined;
    const request: ShareRequest =
      ids.length === 1
        ? titleShare(mediaId, name, { episodeId: ids[0], nothingToPlay: one?.hasFile === false })
        : { name, targets: ids.map((itemId) => ({ mediaId, itemId })) };
    return this.shares.offers(request) ? request : null;
  });

  readonly canSelect = computed(() => !this.hideControls() && !this.tv.isTv());

  toggleSelectMode() {
    this.selectMode.update((v) => !v);
    this.selectedEpisodeIds.set(new Set());
  }

  /** Downloads of each episode of this series; empty on TV, which has no offline downloads. */
  private readonly episodeDownloads = computed(() => {
    const mine = new Map<number, DownloadTask[]>();
    if (!this.tv.isTv()) {
      const mediaId = this.media().id;
      for (const t of this.downloads.tasks()) {
        if (t.mediaId === mediaId && t.episodeId != null) mine.set(t.episodeId, [...(mine.get(t.episodeId) ?? []), t]);
      }
    }
    return new Map([...mine].map(([id, tasks]) => [id, splitDownloads(tasks)]));
  });

  /** The selected season's downloads while one of them is unfinished. */
  readonly seasonDownloads = computed(() => {
    const tasks = (this.selectedSeason()?.episodes ?? []).flatMap((e) => {
      const { copy, pending } = this.downloadOf(e);
      return pending ?? copy ?? [];
    });
    return tasks.some((t) => t.status !== 'ready') ? tasks : [];
  });

  downloadOf(ep: Episode): TitleDownloads {
    return this.episodeDownloads().get(ep.id) ?? NO_DOWNLOADS;
  }

  /** One stable list per episode: a new one on each pass would re-render its card. */
  readonly episodeActions = computed(() => {
    const season = this.selectedSeason();
    return new Map(season ? this.filteredEpisodes().map((ep) => [ep.id, this.actionsOf(season, ep)]) : []);
  });

  private actionsOf(season: Season, ep: Episode): CardAction[] {
    const edit: CardAction[] = this.editor.canEdit()
      ? [{ labelKey: 'media_detail.edit_details', icon: 'pencil', run: () => this.editor.open({ kind: 'episode', media: this.media(), season, episode: ep }) }]
      : [];
    if (this.tv.isTv() || !ep.hasFile) return edit;
    const { copy, pending } = this.downloadOf(ep);
    const mine = [copy, pending].filter((t) => t !== null);
    if (!mine.length) return [...edit, { labelKey: 'downloads.download', icon: 'download', run: () => this.downloadEpisode.emit({ season, episode: ep }) }];
    if (!copy && isActive(pending!.status)) return edit;
    const remove: CardAction = { labelKey: 'downloads.delete_download', icon: 'trash-2', tone: 'danger', run: () => void this.downloadActions.remove(mine) };
    if (pending?.status !== 'failed') return [...edit, remove];
    return [...edit, { labelKey: 'downloads.retry', icon: 'rotate-ccw', run: () => void this.downloadActions.run('retry', [pending]) }, remove];
  }

  editSeason(season: Season): void {
    this.editor.open({ kind: 'season', media: this.media(), season });
  }

  toggleSelected(ep: Episode) {
    if (!ep.hasFile) return;
    this.selectedEpisodeIds.update((set) => {
      const next = new Set(set);
      if (!next.delete(ep.id)) next.add(ep.id);
      return next;
    });
  }

  readonly allEpisodesSelected = computed(() => {
    const ids = this.selectedEpisodeIds();
    const selectable = this.filteredEpisodes().filter((e) => e.hasFile);
    return selectable.length > 0 && selectable.every((e) => ids.has(e.id));
  });

  selectAllEpisodes() {
    this.selectedEpisodeIds.set(new Set(this.filteredEpisodes().filter((e) => e.hasFile).map((e) => e.id)));
  }

  downloadSelectedEpisodes() {
    const ids = this.selectedEpisodeIds();
    const seasons = (this.media().seasons ?? [])
      .map((s) => ({ ...s, episodes: s.episodes.filter((e) => ids.has(e.id)) }))
      .filter((s) => s.episodes.length);
    this.downloadSelected.emit(seasons);
  }

  setEpisodeView(view: EpisodeView) {
    this.episodeView.set(view);
    try {
      localStorage.setItem(LS_EPISODE_VIEW, view);
    } catch {
      /* private mode / quota */
    }
  }

  /** `05/08/2026 · 34 min`; takes the date pre-formatted so the impure locale pipe stays in the template and re-runs on language switch. */
  episodeCardSubtitle(formattedDate: string, runtime?: number | null): string {
    const parts = formattedDate ? [formattedDate] : [];
    if (runtime) parts.push(`${runtime} ${this.translate.instant('common.min')}`);
    return parts.join(' · ');
  }

  /** True when at least one episode isn't on disk, the prerequisite for a Demander entry; uses coverage so multi-episode files aren't flagged missing. */
  seasonHasMissingEpisodes(season: Season | null): boolean {
    if (!season) return false;
    const onDisk = onDiskEpisodeNumbers(season.episodes ?? []);
    return (season.episodes ?? []).some(
      (ep) => !onDisk.has(ep.episodeNumber),
    );
  }

  /** True when the viewer already has an active request covering this
   *  season — Demander is hidden in that case. */
  seasonAlreadyRequested(season: Season | null): boolean {
    if (!season) return false;
    return this.userRequestedSeasonNumbers().includes(season.seasonNumber);
  }

  /** Évite d'afficher le panneau d'une saison masquée par le filtre disque. */
  isSeasonTabVisible(season: Season | null): boolean {
    if (!season) return false;
    return this.displaySeasons().some((s) => s.id === season.id);
  }

  trackedFilesForEpisode(episodeId: number) {
    return filesForEpisode(this.media().files, episodeId);
  }

  episodeBadgeLabel = episodeBadgeLabel;
  /** Grey still for an episode that hasn't aired, unless the viewer turned it off. */
  episodeStillSpoiler(ep: Episode): boolean {
    return this.spoilers.still(this.watchedEpisodeIds().has(ep.id));
  }

  /** A season's synopsis gives away episodes the viewer hasn't reached yet. */
  seasonOverviewSpoiler(season: Season): boolean {
    return this.spoilers.overview(this.seasonFullyWatched(season));
  }

  episodeOverviewSpoiler(ep: Episode): boolean {
    return this.spoilers.overview(this.watchedEpisodeIds().has(ep.id));
  }

  episodeTitle(ep: Episode): string {
    return this.spoilers.title(
      this.watchedEpisodeIds().has(ep.id),
      episodeBadgeLabel(ep),
      ep.title,
    );
  }

  /** Dimming marks the exception. With the season unmonitored every episode is, so dimming all
   *  of them says nothing and just makes the list harder to read. */
  episodeDimmed(ep: Episode): boolean {
    return !!this.selectedSeason()?.monitored && !ep.monitored;
  }

  episodeGrayscale(ep: Episode): boolean {
    // The file settles it: an air date in the future is the source's view, and
    // the video can land before it.
    return (
      this.displaySettings.settings().grayUnreleased &&
      episodeUnreleased(ep) &&
      !ep.hasFile
    );
  }

  private readonly seasonNav = viewChild<ElementRef<HTMLElement>>('seasonNav');

  constructor() {
    effect(() => {
      const nav = this.seasonNav()?.nativeElement;
      if (!nav || this.activeSeasonId() == null) return;
      requestAnimationFrame(() => {
        const row = nav.querySelector<HTMLElement>('[aria-current="true"]');
        if (!row) return;
        const top = row.offsetTop;
        if (top < nav.scrollTop || top + row.offsetHeight > nav.scrollTop + nav.clientHeight) {
          nav.scrollTop = top - (nav.clientHeight - row.offsetHeight) / 2;
        }
      });
    });
    effect(() => {
      const id = this.centerTarget();
      if (id == null) return;
      // Next frame: the cards this reads are rendered by the pass that ran
      // this effect, and the rail needs its final width to be centred.
      const season = this.selectedSeason()?.id;
      requestAnimationFrame(() =>
        centerRailOnCard(
          `episode-${id}`,
          season != null ? `season-${season}` : undefined,
        ),
      );
    });
  }

  addSeasonToPlaylist(season: Season) {
    this.addToPlaylist.open({ seasonId: season.id });
  }

  addSeasonToQueue(season: Season) {
    void this.watchQueue.add({ seasonId: season.id });
  }

  isSeasonLiked(seasonId: number): boolean {
    return this.likedSeasonIds().includes(seasonId);
  }

  playEpisode(ep: Episode) {
    const files = this.trackedFilesForEpisode(ep.id);
    if (!files.length) return;
    const m = this.media();
    void this.playableMedia.play({
      fileId: files[0].id,
      mediaId: m.id,
      episodeId: ep.id,
      media: m,
      backdropUrl: ep.stillUrl ?? m.fanartUrl ?? null,
      streamInfo: (files[0] as any).streamInfo,
    }, false);
  }
}
