import { Component, afterNextRender, booleanAttribute, DestroyRef, ElementRef, InjectionToken, Injector, input, output, computed, inject, linkedSignal, viewChild, effect, type EffectRef } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { NgClass, DecimalPipe } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon, type LucideIconData } from '@lucide/angular';
import { icons } from '../../icons';
import { ResolveUrlPipe, ImageUrls } from '../../../core/pipes/resolve-url.pipe';
import { MediaType } from '../../../core/enums/media-type.enum';
import { Media } from '../../../core/services/api/media.service';
import type { BookListInfo } from '../../../core/services/api/books.models';
import { mediaAcquisitionFacts, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { AcquisitionLineComponent } from '../acquisition-line/acquisition-line';
import { MediaService } from '../../../core/services/api/media.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { ToastService } from '../../../core/services/toast.service';
import { IdentifyModalService } from '../../../core/services/identify-modal.service';
import { TrackingModalService } from '../../../core/services/tracking-modal.service';
import { CardActionsDirective } from '../../directives/card-actions.directive';
import { SpoilerDirective } from '../../directives/spoiler.directive';
import { adoptPosterStamp, clearPosterStamps, previewPosterName, releasePosterStamp, stampPoster, stampPosterNamed } from '../../utils/view-transition';
import { historyCopy } from '../../utils/media-handover';
import { armPageSlide } from '../../utils/page-slide';
import { PosterMosaicComponent } from '../poster-mosaic/poster-mosaic';
import { imageUrlWithSize } from '../../../core/pipes/resolve-url.pipe';
import { CardAction, CardActionsService } from '../../../core/services/card-actions.service';
import { AddToPlaylistService } from '../../../core/services/add-to-playlist.service';
import { WatchQueueService } from '../../../core/services/watch-queue.service';
import { ShareService, titleShare } from '../../../core/services/share.service';
import { TvService } from '../../../core/services/tv.service';
import { ServerVersionService } from '../../../core/services/server-version.service';
import { AuthService } from '../../../core/services/auth.service';
import { DeviceService } from '../../../core/services/device.service';
import { MediaStartService } from '../../../core/services/media-start.service';
import { NavbarService } from '../../../core/services/navbar.service';
import { PluginUiRegistryService } from '../../../core/plugin-ui/plugin-ui-registry.service';
import { evaluateWhen, type WhenContext } from '../../../core/plugin-ui/when-evaluator';
import { hasProviderId } from '../../../core/utils/media-identity';
import type { UiContribution } from '@fliks/plugin-ui';
import { CORE_MEDIA_ACTIONS, sectionOf } from '../detail-hero/core-media-actions';
import { CORE_ACQUISITION_ACTIONS } from '../../../core/plugin-ui/acquisition-contributions';
import { LocaleDatePipe } from '../../../core/pipes/locale-date.pipe';
import { resolveMenuContributions } from '../../../core/plugin-ui/resolve-menu-contributions';
import { resolveMediaAction, type MediaActionHandlers } from '../../../core/plugin-ui/media-action-registry';
import type { AlbumListInfo } from '../../../core/services/api/music.models';
import { albumSubtitle } from '../../../features/music/music-utils';
import { CachedSrcDirective } from '../../directives/cached-src.directive';
import type { TitleDownloads } from '../../../core/utils/player.utils';
import { DownloadGlyphComponent } from '../download-glyph/download-glyph';
import { DisplaySettingsService } from '../../../core/services/display-settings.service';
import { PROVIDER_SEGMENTS_PATTERN, kindFromSegment, kindOf, mediaDetailLink } from '../../../core/media-kinds';

/** Provided by the search page so its cards keep the type badge under the 'search' setting. */
export const SEARCH_CARD_CONTEXT = new InjectionToken<boolean>('SEARCH_CARD_CONTEXT');

/** Posters shown since the app started. */
const shownImages = new Set<string>();

/** Long enough that a D-pad run through a row warms only the card it stops on. */
const FOCUS_WARM_MS = 400;

/** Longer than a scroll takes to claim the touch, shorter than a tap. */
const TOUCH_WARM_MS = 40;

/** An icon as a mask: one element where its svg takes ten, which every card of a scrolling grid would build and drop. */
function iconMask({ node }: LucideIconData): string {
  const shapes = node.map(([tag, attrs]) => `<${tag} ${Object.entries(attrs).map(([k, v]) => `${k}="${v}"`).join(' ')}/>`).join('');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">${shapes}</svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

const FILM_MASK = iconMask(icons.Film);
const KIND_MASKS: Partial<Record<string, string>> = {
  book: iconMask(icons.Book),
  comic: iconMask(icons.BookOpen),
  album: iconMask(icons.Music),
  podcast: iconMask(icons.Mic),
};

export type MediaCardAspect = 'portrait' | 'landscape';

/** `library` owned, `wanted` and `missing` held without a file (chips), `pending` and `declined` a request, `added` just added. */
export type CardBadge = 'library' | 'wanted' | 'missing' | 'absent' | 'pending' | 'declined' | 'added' | null;
export type CardStatus = 'watched' | null;

@Component({
  selector: 'app-media-card',
  imports: [
    CachedSrcDirective, PosterMosaicComponent,RouterLink, NgClass, DecimalPipe, ResolveUrlPipe, TranslatePipe,
    CardActionsDirective, SpoilerDirective, LucideDynamicIcon, AcquisitionLineComponent, DownloadGlyphComponent],
  templateUrl: './media-card.html',
  // Stable card identity for focus memory (`focusIdAttr`); the focused figure wraps the link, so `href` can't serve.
  host: {
    '[attr.data-card-link]': '_link()?.toString()',
    '(focusin)': 'warmOnFocus()',
    '(focusout)': 'cancelFocusWarm()',
  },
})
export class MediaCardComponent {
  protected readonly icons = icons;

  constructor() {
    afterNextRender({
      write: () => {
        const named = this.posterName();
        const img = this.imgRef()?.nativeElement;
        if (named && img) adoptPosterStamp(img, named, this.overlayRef()?.nativeElement);
      },
    });
  }

  private readonly translate = inject(TranslateService);
  private readonly localeDate = new LocaleDatePipe();
  private readonly router = inject(Router);
  private readonly tv = inject(TvService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly cardActionsService = inject(CardActionsService);
  private readonly addToPlaylist = inject(AddToPlaylistService);
  private readonly watchQueue = inject(WatchQueueService);
  private readonly mediaApi = inject(MediaService);
  private readonly injector = inject(Injector);
  private readonly toast = inject(ToastService);
  private readonly identifyModal = inject(IdentifyModalService);
  private readonly trackingModal = inject(TrackingModalService);
  private readonly shares = inject(ShareService);
  private readonly auth = inject(AuthService);
  private readonly mediaStart = inject(MediaStartService);
  private readonly navbar = inject(NavbarService);
  private readonly pluginUi = inject(PluginUiRegistryService);
  protected readonly device = inject(DeviceService);
  private readonly displaySettings = inject(DisplaySettingsService);
  private readonly inSearch = inject(SEARCH_CARD_CONTEXT, { optional: true }) ?? false;
  protected readonly placeholderMask = computed(() => KIND_MASKS[this.media()?.type ?? this.kind() ?? ''] ?? FILM_MASK);
  /** Hover overlay (play button) only makes sense on a real pointer device. */
  protected readonly showHoverOverlay = computed(() => !this.selectOnly() && this.device.input() === 'mouse');
  /** The figure is the single focus target; child links stay clickable but never steal spatial-nav focus. */
  protected readonly innerTabindex = -1;

  // Data source (auto-derives imageUrl, title, rating, link, playable, status badge)
  readonly media = input<Media | null>(null);

  /** A book's list row (`media.book` when the card is fed by `[media]`). */
  readonly book = input<BookListInfo | null>(null);
  protected readonly bookInfo = computed(
    () => this.book() ?? (this.media() as (Media & { book?: BookListInfo }) | null)?.book ?? null,
  );
  /** For a square cover the card can't tell from its media (an album given by `imageUrl` alone). */
  readonly square = input(false);
  /** The kind whose placeholder icon shows on a card without a media (no cover). */
  readonly kind = input<string | null>(null);
  /** An album is a square card: its cover fills the frame. */
  protected readonly albumCover = computed(() => this.square() || (!!this.media() && kindOf(this.media()!.type).squareCover));
  /** An audiobook cover is square: it sits on a blurred fill inside the 2:3 frame. */
  protected readonly squareCover = computed(() => {
    const b = this.bookInfo();
    return this.albumCover() || (!!b && (b.lastFamily ?? (b.formats.length === 1 ? b.formats[0] : 'text')) === 'audio');
  });

  // Layout
  readonly aspect = input<MediaCardAspect>('portrait');
  /** Width classes for a landscape card: the width lives on an inner element, so the host can't size it. */
  readonly widthClass = input<string | null>(null);

  /** Frames the card in the primary colour — marks the card as the one
   *  the current page is already showing. */
  readonly highlighted = input(false);

  /** Desaturates the image — marks content that hasn't aired/released yet. */
  readonly grayscale = input(false);

  // Image (override media.posterUrl)
  readonly imageUrl = input<string | null>(null);
  /** 2 to 4 posters shown as a mosaic instead of `imageUrl`. */
  readonly posters = input<string[]>([]);
  /** Landscape artwork the destination hero shows for a feed-row card; the poster morph lands on it. */
  readonly fanartUrl = input<string | null>(null);
  /** Mask the image behind a blur until the viewer clicks it (anti-spoiler). */
  readonly spoiler = input(false);

  // Text (override media.title / media.rating)
  readonly title = input('');
  readonly subtitle = input<string | undefined>(undefined);
  readonly showRating = input(true);
  readonly rating = input(0);
  /** Series to hand an episode link, for a card that shows episode text and so
   *  can't be given `[media]` without changing what it displays. */
  readonly seedMedia = input<Media | null>(null);

  // Badges
  readonly topLeftBadge = input<string | undefined>(undefined);
  /** Marks a card as a movie or a series, for the mixed provider results where
   *  the poster alone does not say which. */
  readonly mediaTypeBadge = input<MediaType | string | null>(null);
  readonly badge = input<CardBadge>(null);
  readonly status = input<CardStatus>(null);
  /** Bottom-left download glyphs: the copy, and what is on its way. */
  readonly download = input<TitleDownloads | null>(null);

  // Navigation (override media-derived link)
  readonly link = input<string[] | null>(null);
  /** Destination for the title line when it differs from the card's own: an
   *  episode card titled with its series sends the title to the series page. */
  readonly titleLink = input<string[] | null>(null);
  /** Poster of the title's destination, so its hero is there for the morph. */
  readonly titlePosterUrl = input<string | null>(null);
  /** Replace the current history entry instead of pushing, so one back exits the media (sibling seasons/episodes). */
  readonly replaceUrl = input(false);
  readonly playable = input(false);

  // Progress
  readonly progressPercent = input(0);
  /** Percent of a transfer bringing the card's file; shown as the bottom bar while the card has no playback progress. */
  readonly transferPercent = input<number | null>(null);

  /** Suppress the media-derived status badge (top-left of the poster). */
  readonly hideStatusBar = input(false);
  /** The acquisition of a card with no `media`, such as an episode. */
  readonly acquisition = input<AcquisitionFacts | null>(null);
  /** Drop the title / subtitle block, for callers that render the caption
   *  themselves beside the tile rather than under it. */
  readonly hideCaption = input(false);

  // State
  readonly dimmed = input(false);
  readonly dismissable = input(false);
  /** 'open' navigates to detail; 'play' means the parent handles (clicked) and the panel skips its Play action. */
  readonly clickIntent = input<'open' | 'play'>('open');
  /** Makes the top-right check an always-visible toggle; parents must handle {@link watchedToggled} to persist. */
  readonly interactiveWatched = input(false);
  /** Viewer's like on this card; `null` hides the heart. Parents persist via {@link likeToggled}. */
  readonly liked = input<boolean | null>(null);
  /** Caller-owned action the `card.actions` registry can't express; spliced between watched toggle and Remove. */
  readonly extraActions = input<CardAction[]>([]);
  /** The menu holds `extraActions` alone: a card that stands for no media (a plugin). */
  readonly actionsOnly = input(false);
  /** Library media id for "add to playlist" when the card isn't fed by `[media]`; falls back to `media().id`. */
  readonly playlistMediaId = input<number | null>(null);
  /** Episode id for the "add to playlist" action on episode-backed cards
   *  (e.g. continue-watching an episode). Takes precedence over the media id. */
  readonly playlistEpisodeId = input<number | null>(null);

  // Events
  /** A picker's poster: no links, hover overlay or actions panel, just `clicked`. */
  readonly selectOnly = input(false, { transform: booleanAttribute });
  readonly clicked = output<void>();
  readonly played = output<void>();
  readonly dismissed = output<void>();
  /** Emits the desired target state (true = mark watched, false = unmark). */
  readonly watchedToggled = output<boolean>();
  /** Emits the desired target state (true = like, false = unlike). */
  readonly likeToggled = output<boolean>();

  // Resolved template values (explicit input wins over media-derived default)
  protected readonly _img = computed(() => this.imageUrl() ?? this.media()?.posterUrl ?? null);
  /** Already shown this session: it comes back at once, with neither placeholder nor fade. */
  protected readonly imgKnown = computed(() => shownImages.has(this._img() ?? ''));
  /** Both reset by every new image, so a card recycled by @for retries. */
  protected readonly imgLoaded = linkedSignal<string | null, boolean>({
    source: this._img,
    computation: () => this.imgKnown(),
  });
  protected readonly imgFailed = linkedSignal<string | null, boolean>({
    source: this._img,
    computation: () => false,
  });
  protected imgShown(): void {
    this.imgLoaded.set(true);
    shownImages.add(this._img()!);
  }
  protected readonly _title = computed(() => this.title() || this.media()?.title || '');
  protected readonly _rating = computed(() => this.rating() || this.media()?.rating || 0);
  protected readonly _link = computed(() => {
    if (this.selectOnly()) return null;
    if (this.link()) return this.link();
    const m = this.media();
    return m ? mediaDetailLink(m.type, m.id) : null;
  });
  /** Hands a full Media (or stub) to the detail page via router state so it renders without a spinner. */
  readonly navState = computed(() => {
    if (this.linkState()) return this.linkState();
    const preview = this.previewTarget();
    if (preview) {
      return {
        preview: {
          externalId: preview.externalId,
          title: this._title(),
          posterUrl: this._img(),
          fanartUrl: this.fanartUrl(),
        },
      };
    }
    const episodeId = this.episodeIdFromLink();
    if (episodeId != null) {
      // The stub paints the episode until the season tree is there, on a reload as from a card without its series.
      const series = this.media() ?? this.seedMedia();
      return {
        ...(series && { media: historyCopy(series) }),
        episode: {
          id: episodeId,
          stillUrl: this._img(),
          title: this._title(),
          label: this._subtitle() ?? null,
        },
      };
    }
    const m = this.media();
    if (m) return { media: historyCopy(m) };
    const id = this.resolveMediaId();
    const link = this.link();
    if (id == null || !link) return undefined;
    const type = kindFromSegment(link[0].slice(1)) ?? 'movie';
    const stub = {
      id,
      type,
      title: this._title(),
      posterUrl: this.imageUrl() ?? null,
      fanartUrl: this.fanartUrl() ?? null,
    } as unknown as Media;
    return { media: stub };
  });
  /** The whole title for the page opened now; {@link navState} is what the history keeps. */
  readonly navInfo = computed(() => {
    if (this.linkState() || this.previewTarget()) return undefined;
    const media = this.media() ?? (this.episodeIdFromLink() != null ? this.seedMedia() : null);
    return media ? { media } : undefined;
  });
  /** The title's destination seeded like the card's own, so its hero renders
   *  in time to pair with the card's picture. */
  readonly titleNavState = computed(() => {
    const id = this.titleMediaId();
    if (id == null) return undefined;
    const stub = {
      id,
      type: kindFromSegment(this.titleLink()![0].slice(1)) ?? 'movie',
      title: this._title(),
      posterUrl: this.titlePosterUrl(),
      fanartUrl: this.fanartUrl() ?? null,
    } as unknown as Media;
    return { media: stub };
  });

  private titleMediaId(): number | null {
    const id = Number(this.titleLink()?.at(-1));
    return Number.isFinite(id) && id > 0 ? id : null;
  }

  /** Stamped imperatively just before navigating: a declarative name duplicated across cards aborts the transition. */
  private readonly imgRef = viewChild<ElementRef<HTMLImageElement>>('cardImg');
  private readonly overlayRef = viewChild<ElementRef<HTMLElement>>('cardOverlay');

  /** Off when the destination is the page the card sits on: a duplicate name aborts the transition. */
  readonly posterMorph = input(true);
  /** Pairing name of a destination that is not a media page; its hero must carry the same one. */
  readonly posterName = input<string | null>(null);
  /** Router state handed to [link]'s page, replacing the media seed. */
  readonly linkState = input<Record<string, unknown> | undefined>(undefined);

  /** Opens the contextual panel anchored on the figure with placement 'card-top'. */
  protected openActions(event: Event) {
    event.stopPropagation();
    event.preventDefault();
    const button = event.currentTarget as HTMLElement | null;
    if (!button) return;
    this.cardActionsService.register({
      actions: this.cardActions(),
      anchor: button.closest('figure') ?? button,
      title: this._title(),
      imageUrl: this._img(),
      imageAspect: this.albumCover() ? 'square' : this.aspect(),
      subtitle: this.menuSubtitle(),
      placement: 'card-top',
    });
    this.cardActionsService.show();
  }

  /** A `/discover/<movie|tv>/[provider/]<id>` link: a title the library does not hold. */
  private readonly previewTarget = computed(() => {
    const hit = this.link()?.join('/').match(new RegExp(`^/discover/(${PROVIDER_SEGMENTS_PATTERN})/(?:([^/]+)/)?([^/]+)$`));
    return hit ? { type: hit[1], provider: hit[2] ?? 'tmdb', externalId: hit[3] } : null;
  });

  /** Episode id when [link] targets an episode page, null otherwise. */
  private episodeIdFromLink(): number | null {
    const link = this.link();
    const at = link?.indexOf('episode') ?? -1;
    if (at < 0) return null;
    const id = Number(link![at + 1]);
    return Number.isFinite(id) && id > 0 ? id : null;
  }

  /** Resolved id from [media] or the tail of [link]. */
  private resolveMediaId(): number | null {
    const m = this.media();
    if (m) return m.id;
    const link = this.link();
    if (link && link.length >= 2) {
      const last = link[link.length - 1];
      const id = typeof last === 'number' ? last : Number(last);
      if (Number.isFinite(id) && id > 0) return id;
    }
    return null;
  }

  /** Stamps `view-transition-name: media-poster-<id>` before navigating (episode cards use the episode id).
   * The name stays until the next stamp, which wipes others: the back transition needs it, duplicates abort. */
  /** Pointerdown helper for inline `[routerLink]` anchors: prepares the transition and marks back-pop intent for `replaceUrl`. */
  /** The title opens another page (the series behind an episode): the card's
   *  picture morphs into that page's hero, dissolving into its artwork. */
  protected onTitleAnchorPointerdown() {
    const img = this.imgRef()?.nativeElement;
    const id = this.titleMediaId();
    if ('startViewTransition' in document && this.posterMorph() && img && id != null) {
      stampPoster(img, id, null, this.overlayRef()?.nativeElement);
      this.prefetch(this.fanartUrl());
    } else {
      clearPosterStamps();
    }
  }

  /** A link outside the card opening the same page owes the same stamp. */
  onAnchorPointerdown() {
    this.flagPosterForTransition();
  }

  /** The stack intent belongs to the click that navigates: a scroll that merely started on the card must not arm it. */
  onAnchorClick() {
    this.markNavigationIntent();
  }

  /** Whether a way out of the card stacks a page or replaces it; a replaced URL is not pushed on the back stack nor slid out of. */
  private markNavigationIntent(): void {
    if (this.replaceUrl()) this.navbar.markAsBackNavigation();
    else armPageSlide();
  }


  private readonly images = inject(ImageUrls);

  /** Decodes the destination artwork during the click: the transition captures before its images decode and would fly the poster. */
  private prefetchHeroArtwork() {
    // An episode page shows the still this card already carries, not the
    // series fanart the media below would hand over.
    const url =
      this.episodeIdFromLink() != null
        ? this._img()
        : (this.media()?.fanartUrl ?? this.fanartUrl());
    this.prefetch(url);
  }

  private touchWarm: ReturnType<typeof setTimeout> | undefined;

  /** A finger that scrolls lands on a card too: `pointercancel` tells it from a tap within a few ms. */
  protected onPress(event: PointerEvent): void {
    if (event.pointerType !== 'touch') return this.warmDetail();
    clearTimeout(this.touchWarm);
    this.touchWarm = setTimeout(() => this.warmAfterTouch(), TOUCH_WARM_MS);
  }

  protected cancelTouchWarm(): void {
    clearTimeout(this.touchWarm);
    this.touchWarm = undefined;
  }

  private warmAfterTouch(): void {
    if (this.touchWarm === undefined) return;
    this.cancelTouchWarm();
    this.warmDetail();
  }

  /** Starts the detail page's media read on touch, so the page joins it instead of waiting for the click. */
  protected warmDetail(): void {
    const link = this._link();
    const kind = link && kindFromSegment(link[0].slice(1));
    if (!link || this.clickIntent() === 'play' || !kind) return;
    const id = Number(link[1]);
    if (!(id > 0)) return;
    void this.mediaApi.getOne(id).catch(() => undefined);
    if (kind === 'movie' || kind === 'series') this.injector.get(StreamingApiService).warmPlaybackState(id, kind === 'series');
  }

  private focusWarm: ReturnType<typeof setTimeout> | undefined;
  private readonly clearFocusWarm = inject(DestroyRef).onDestroy(() => this.cancelFocusWarm());

  /** A D-pad press has no pointerdown: a card that holds the focus is the one about to open. */
  protected warmOnFocus(): void {
    if (!this.tv.isTv()) return;
    clearTimeout(this.focusWarm);
    this.focusWarm = setTimeout(() => this.warmDetail(), FOCUS_WARM_MS);
  }

  protected cancelFocusWarm(): void {
    clearTimeout(this.focusWarm);
  }

  private prefetch(url: string | null | undefined) {
    if (!url) return;
    const img = new Image();
    img.decoding = 'async';
    img.src = this.images.resolve(url, 'medium');
  }

  private stampedLink: string | undefined;
  private stampGuard: EffectRef | undefined;

  /** A virtual grid hands this card another title: the stamp of the one it opened goes with it. */
  private guardStamp(): void {
    this.stampedLink = this._link()?.toString();
    this.stampGuard ??= effect(() => {
      const img = this.imgRef()?.nativeElement;
      if (img && this._link()?.toString() !== this.stampedLink) releasePosterStamp(img);
    }, { injector: this.injector });
  }

  protected flagPosterForTransition(): void {
    // Pointless where the engine has no View Transitions (Chromium <111, Tizen 5.5
    // WebKit, webOS 5), and it costs a querySelectorAll per click.
    if (!('startViewTransition' in document)) return;
    if (!this.posterMorph()) {
      // A stamp left by an earlier click would pair with this navigation's hero
      // and morph the wrong image.
      clearPosterStamps();
      return;
    }
    this.guardStamp();
    const img = this.imgRef()?.nativeElement;
    const named = this.posterName();
    if (named && img) {
      stampPosterNamed(img, named, this.overlayRef()?.nativeElement);
      return;
    }
    const preview = this.previewTarget();
    if (preview && img) {
      stampPosterNamed(
        img,
        previewPosterName(preview.type, preview.provider, preview.externalId),
        this.overlayRef()?.nativeElement,
      );
      return;
    }
    const id = this.resolveMediaId();
    if (id == null || !img) return;
    stampPoster(img, id, this.episodeIdFromLink(), this.overlayRef()?.nativeElement);
  }
  protected readonly _playable = computed(() => {
    if (this.playable()) return true;
    const m = this.media();
    if (m?.type === 'book' && this.bookInfo()) return !!this.bookInfo()!.formats.length;
    return m ? !!(m.files?.length) : false;
  });
  protected readonly _topLeftBadge = computed(() => {
    const series = this.bookInfo()?.series;
    return this.topLeftBadge() ?? (series ? `#${series.positionLabel ?? series.position ?? ''}` : undefined);
  });
  protected readonly _subtitle = computed(() => {
    if (this.subtitle() !== undefined) return this.subtitle();
    const authors = this.bookInfo()?.authors;
    if (authors?.length) return authors.map((a) => a.name).join(', ');
    const m = this.media();
    if (m?.type === 'album') return albumSubtitle(m.year, (m as Media & { album?: AlbumListInfo }).album?.disambiguation);
    if (m?.year) return '' + m.year;
    return undefined;
  });
  /** The menu header reads the release date, the card's own subtitle when the title has none. */
  private menuSubtitle(): string | undefined {
    const date = this.media()?.releaseDate;
    if (!date) return this._subtitle() ?? undefined;
    return this.localeDate.transform(date, { dateStyle: 'long' }) || (this._subtitle() ?? undefined);
  }

  /** Drawn as the top-left icon, as on the title's own page. */
  protected readonly _acquisition = computed((): AcquisitionFacts | null => {
    if (this.hideStatusBar() || this.bookInfo() || this.badge()) return null;
    const m = this.media();
    return this.acquisition() ?? (m ? mediaAcquisitionFacts(m, (m.files?.length ?? 0) > 0) : null);
  });

  protected onCardClick() {
    if (this.selectOnly()) {
      this.clicked.emit();
      return;
    }
    this.warmAfterTouch();
    this.prefetchHeroArtwork();
    this.flagPosterForTransition();
    // 'play' intent: the parent's (clicked) handler routes to /watch, so don't navigate to detail here.
    if (this.clickIntent() !== 'play') {
      const link = this._link();
      if (link) {
        // A replaced URL must not be pushed onto NavbarService's back stack.
        this.markNavigationIntent();
        void this.router.navigate(link, {
          state: this.navState(),
          info: this.navInfo(),
          replaceUrl: this.replaceUrl(),
        });
      }
    }
    this.clicked.emit();
  }

  /** Navigates to the detail link without emitting `clicked` (the "Ouvrir" action on intercepted cards). */
  protected openDetail() {
    const link = this._link();
    if (!link) return;
    this.flagPosterForTransition();
    if (this.replaceUrl()) this.navbar.markAsBackNavigation();
    void this.router.navigate(link, {
      state: this.navState(),
      info: this.navInfo(),
      replaceUrl: this.replaceUrl(),
    });
  }

  protected onWatchedClick(event: Event) {
    event.stopPropagation();
    this.watchedToggled.emit(this.status() !== 'watched');
  }

  protected onLikeClick(event: Event) {
    event.stopPropagation();
    this.likeToggled.emit(!this.liked());
  }

  protected onPlayClick(event: Event) {
    event.stopPropagation();
    this.played.emit();
    this.clicked.emit();
    const m = this.media();
    if (m && this._playable()) void this.mediaStart.start(m, { backdropUrl: m.fanartUrl ?? this._img() ?? null });
  }

  // ── card.actions: the contextual panel, rendered from the contribution registry ──

  private readonly cardActionsContext = computed<WhenContext>(() => ({
    isAdmin: this.auth.hasPermission('settings.access'),
    hasPermission: (p: string) => this.auth.hasPermission(p),
    mediaType: this.media()?.type ?? ((this.kind() ?? undefined) as WhenContext['mediaType']),
    hasFiles: this._playable(),
    isMonitored: this.media()?.monitored,
    hasQualityProfile: !!this.media()?.qualityProfile,
    isEpisode: this.playlistEpisodeId() != null,
    identified: !this.media() || hasProviderId(this.media()!),
    isTv: this.tv.isTv(),
    isTouch: this.device.isTouch(),
    surface: 'card',
    serverSupports: (v) => this.serverVersion.supports(v),
  }));

  /** Visibility rules the closed `when` vocabulary can't express (no link/playable/dismissable predicate). */
  private readonly extraGuards: Record<string, () => boolean> = {
    'core.play': () => {
      const hasLink = !!this._link();
      return (this.clickIntent() === 'play' && hasLink) || (this.clickIntent() !== 'play' && this._playable());
    },
    'core.open': () => !!this._link(),
    'core.add_to_playlist': () => this.media()?.id != null || this.playlistMediaId() != null || this.playlistEpisodeId() != null,
    'core.add_to_queue': () => (this.media()?.id ?? this.playlistMediaId()) != null && this.watchQueue.offered(),
    'core.add_series_to_queue': () => (this.media()?.id ?? this.playlistMediaId()) != null && this._playable() && this.watchQueue.offered(),
    'core.add_episode_to_queue': () => this.watchQueue.offered(),
    'core.recommend': () => {
      const request = this.shareRequest();
      return !!request && this.shares.offers(request);
    },
    'core.toggle_watched': () => this.interactiveWatched(),
    'core.like': () => this.liked() !== null,
    'core.remove': () => this.dismissable(),
    // Identity and metadata re-read need a library row; search/discovery cards have none.
    'core.identify': () => this.media()?.id != null && !this.bookInfo(),
    'core.refresh_metadata': () => this.media()?.id != null,
  };

  private shareRequest() {
    const mediaId = this.media()?.id ?? this.playlistMediaId();
    if (mediaId == null) return null;
    const name = [this.title(), this.subtitle()].filter(Boolean).join(' · ');
    const episodeId = this.playlistEpisodeId() ?? undefined;
    // A card with ids only still says its kind: by its badge or where it leads.
    const type = (this.media()?.type ?? this.kind() ?? this.mediaTypeBadge() ?? kindFromSegment((this.titleLink() ?? this.link())?.[0].slice(1))) as
      | MediaType
      | undefined;
    const nothingToPlay = (episodeId != null || type === 'movie') && this._acquisition()?.hasFile === false;
    return titleShare(mediaId, name, { episodeId, type, nothingToPlay });
  }

  /** What a list or the queue takes from this card: its episode, else its title. */
  private listTarget() {
    const episodeId = this.playlistEpisodeId();
    return episodeId != null ? { episodeId } : { mediaId: (this.media()?.id ?? this.playlistMediaId())! };
  }

  /** `media.actions` ids a card serves; modal-backed ones navigate to detail with the action armed.
   * A null id resolves to nothing and is dropped (fail-closed). */
  /** Actions a card can perform; absent ids are dropped, which keeps page-state rows (requests, releases) off a card. */
  private readonly actionHandlers = {
    'media.play': () => (this.clickIntent() === 'play' ? this.onCardClick() : this.onPlayClick(new Event('synthetic'))),
    'media.open': () => this.openDetail(),
    'media.toggle-watched': () => this.watchedToggled.emit(this.status() !== 'watched'),
    'media.toggle-like': () => this.likeToggled.emit(!this.liked()),
    'media.toggle-series-watched': () => this.watchedToggled.emit(this.status() !== 'watched'),
    'media.remove': () => this.dismissed.emit(),
    'media.open-tracking': () => {
      const mediaId = this.media()?.id ?? this.playlistMediaId();
      if (mediaId == null) return;
      this.trackingModal.open(mediaId, { kind: this.media()?.type ?? 'movie' });
    },
    'media.identify': () => {
      const m = this.media();
      if (!m) return;
      this.identifyModal.open({
        mediaId: m.id,
        mediaType: m.type,
        title: m.title,
        year: m.year ?? null,
        path: m.path ?? null,
        tmdbId: m.tmdbId ?? null,
        tvdbId: m.tvdbId ?? null,
        imdbId: m.imdbId ?? null,
      });
    },
    'media.refresh-metadata': () => {
      const mediaId = this.media()?.id;
      if (mediaId == null) return;
      void this.mediaApi.refreshMetadata(mediaId).then(
        () => this.toast.success(this.translate.instant('media_detail.refresh_launched')),
        () => undefined, // the interceptor surfaces the failure
      );
    },
    'media.add-to-playlist': () => this.addToPlaylist.open(this.listTarget()),
    'media.add-to-queue': () => void this.watchQueue.add(this.listTarget()),
    'media.recommend': () => this.shares.open(this.shareRequest()!),
  } satisfies MediaActionHandlers;

  /** Core list merged with registry contributions, sorted by weight then id and filtered; unknown ids/kinds drop the row.
   * `extraActions` splices in after the watched toggle, before Remove. */
  protected readonly cardActions = computed((): CardAction[] => {
    if (this.selectOnly()) return [];
    if (this.actionsOnly()) return this.extraActions();
    const ctx = this.cardActionsContext();
    const watched = this.status() === 'watched';
    const rows = resolveMenuContributions({
      contributions: [...CORE_MEDIA_ACTIONS, CORE_ACQUISITION_ACTIONS.work, ...this.pluginUi.contributionsFor('media.actions'),
        // `card.actions` stays read: it is in the plugin contract and installed
        // plugins target it. One list on our side, both slots on theirs.
        ...this.pluginUi.contributionsFor('card.actions'),
      ],
      ctx,
      guards: this.extraGuards,
      resolveAction: (id) => resolveMediaAction(id, this.actionHandlers),
      navigate: (path) => void this.router.navigate([path]),
    });

    const resolved = rows.map((r) => {
      const isToggle = r.actionId === 'media.toggle-watched';
      const isLike = r.actionId === 'media.toggle-like';
      return {
        weight: r.weight,
        action: {
          labelKey: isToggle ? (watched ? 'media_card.mark_unwatched' : 'media_card.mark_watched')
            : isLike ? (this.liked() ? 'likes.unlike' : 'likes.like') : r.labelKey,
          icon: isToggle ? (watched ? 'eye-off' : 'eye') : r.icon,
          tone: r.tone,
          section: sectionOf(r.weight),
          ...(r.route ? { route: r.route } : {}),
          ...(r.children?.length
            ? { children: r.children.map((c) => ({
                labelKey: c.labelKey, icon: c.icon, tone: c.tone, run: c.run!,
              })) }
            : {}),
          run: r.run!,
        } as CardAction,
      };
    });

    const extra = this.extraActions();
    const actions = resolved.map((r) => r.action);
    if (extra.length) {
      const insertAt = resolved.findIndex((r) => r.weight >= 900);
      if (insertAt === -1) actions.push(...extra);
      else actions.splice(insertAt, 0, ...extra);
    }
    return actions;
  });

  /** Status badge shown in the top-left corner of the poster. */
  /** Blue for a movie, pink for a series: `info` and `secondary` are the theme's
   *  blue and pink hues. */
  protected readonly typeBadge = computed((): { text: string; class: string } | null => {
    if (!this.inSearch && this.displaySettings.settings().mediaTypeBadge === 'search') return null;
    switch (this.mediaTypeBadge()) {
      case 'movie':
        return { text: this.translate.instant('media_card.type_movie'), class: 'badge-info' };
      case 'series':
        return {
          text: this.translate.instant('media_card.type_series'),
          class: 'badge-secondary',
        };
      case 'book':
        return { text: this.translate.instant('books_library.type_book'), class: 'badge-accent' };
      case 'comic':
        return { text: this.translate.instant('kinds.comic'), class: 'badge-warning' };
      case 'album':
        return { text: this.translate.instant('kinds.album'), class: 'badge-primary' };
      case 'podcast':
        return { text: this.translate.instant('kinds.podcast'), class: 'badge-primary' };
      default:
        return null;
    }
  });

  /** The text chip of a title the library holds without a file, normal colours. */
  protected readonly stateChip = computed((): { text: string; class: string } | null => {
    switch (this.badge()) {
      case 'wanted':
        return { text: this.translate.instant('media_card.chip_wanted'), class: 'badge-info' };
      case 'missing':
        return { text: this.translate.instant('media_card.chip_missing'), class: 'badge-warning' };
      case 'absent':
        return { text: this.translate.instant('media_card.chip_not_in_library'), class: 'badge-ghost' };
      default:
        return null;
    }
  });
}
