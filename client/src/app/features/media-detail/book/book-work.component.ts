import { Component, ElementRef, computed, effect, inject, input, signal, untracked, viewChild } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AuthService } from '../../../core/services/auth.service';
import { MediaStartService, leadFamily, readEdition, readRoute } from '../../../core/services/media-start.service';
import { BooksApiService } from '../../../core/services/api/books-api.service';
import type { BookFormatFamily, CollectionDetail } from '../../../core/services/api/books.models';
import { pendingRequest } from '../../../core/services/api/requests.service';
import { mediaDetailLink } from '../../../core/media-kinds';
import type { Media } from '../../../core/services/api/media.service';
import { remainingLabel } from '../../../core/utils/player.utils';
import { MediaService } from '../../../core/services/api/media.service';
import type { MediaActionHandlers } from '../../../core/plugin-ui/media-action-registry';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ProviderAttributionComponent } from '../../../shared/components/provider-attribution/provider-attribution';
import { DetailHeroComponent } from '../../../shared/components/detail-hero/detail-hero';
import { LikesApiService } from '../../../core/services/api/likes-api.service';
import { LikeController } from '../../../shared/utils/like-controller';
import { BookChaptersComponent } from './book-chapters.component';
import { BookEditionsComponent } from './book-editions.component';
import { asBookMedia } from '../../../core/services/api/book-media';
import { BookSourcesComponent } from './book-sources.component';
import { BookSeriesFormComponent } from './book-series-form.component';
import { MediaWantsComponent } from '../../../shared/components/media-wants/media-wants';
import { BookWorksRowComponent, type WorkItem } from './book-works-row.component';
import { AcquisitionStatusComponent } from '../../../shared/components/acquisition-status/acquisition-status';
import { AcquisitionLineComponent } from '../../../shared/components/acquisition-line/acquisition-line';
import { AcquisitionViewService, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import { localizeLanguage } from '../../../core/utils/language.utils';
import type { AcquisitionActionId, AcquisitionState } from '../../../shared/utils/acquisition-status';
import { heroAcquisitionChip } from '../acquisition-hero';
import { MEDIA_DETAIL_HOST } from '../media-detail-host';
import { heroDesktopLayout } from '../../../shared/components/hero-base/hero-base';
import { ModalComponent } from '../../../shared/components/modal';


function toItem(e: CollectionDetail['entries'][number]): WorkItem {
  return {
    id: e.media.id,
    title: e.media.title,
    posterUrl: e.media.posterUrl,
    label: e.positionLabel ?? (e.position != null ? String(e.position) : null),
    progressPercent: e.media.progressPercent,
  };
}

/** The want that most needs the viewer's eye comes first. */
const ATTENTION: AcquisitionState[] = [
  'failed', 'import_failed', 'stalled', 'none_matched', 'found_none', 'never', 'searching', 'queued', 'downloading', 'importing', 'requested', 'upcoming', 'unmonitored',
];

/** The page of a book work, rendered by the media detail page for the `book` kind. */
@Component({
  selector: 'app-book-work',
  imports: [
    AcquisitionStatusComponent,
    AcquisitionLineComponent,
    ModalComponent,
    ProviderAttributionComponent,
    RouterLink,
    TranslatePipe,
    DetailHeroComponent,
    BookEditionsComponent,
    BookChaptersComponent,
    BookWorksRowComponent,
    BookSourcesComponent,
    BookSeriesFormComponent,
    MediaWantsComponent,
    ModalHeaderComponent,
  ],
  templateUrl: './book-work.component.html',
  host: { class: 'block' },
})
export class BookWorkComponent {
  /** The card handoff (list shape) until the full book lands. */
  readonly media = input.required<Media>();
  protected readonly desktop = heroDesktopLayout();
  private readonly host = inject(MEDIA_DETAIL_HOST);
  private readonly acquisitionViews = inject(AcquisitionViewService);

  private readonly api = inject(BooksApiService);
  protected readonly like = new LikeController(
    { media: () => this.media(), episodeMode: () => false, focusedEpisode: () => null },
    inject(LikesApiService),
  );
  private readonly mediaApi = inject(MediaService);
  private readonly auth = inject(AuthService);
  private readonly start = inject(MediaStartService);
  private readonly translate = inject(TranslateService);

  /** The media read again after an edit, until the page hands over a newer one. */
  private readonly latest = signal<Media | null>(null);
  protected readonly current = computed(() => this.latest() ?? this.media());
  protected readonly book = computed(() => asBookMedia(this.current())?.book ?? null);
  protected readonly seriesLocked = computed(() => this.current().fieldSources?.['series'] === null);
  protected readonly canEdit = computed(() => this.auth.hasPermission('media.edit'));
  protected readonly link = (id: number) => mediaDetailLink('book', id);

  /** The family last read or listened to, else the first edition that has a file. */
  protected readonly families = computed<BookFormatFamily[]>(() => {
    const lead = leadFamily(this.book());
    const all = [...new Set((this.book()?.editions ?? []).map((e) => e.family))];
    return lead ? [lead, ...all.filter((f) => f !== lead)] : [];
  });

  protected readonly readLink = computed(() => {
    const e = readEdition(this.book());
    return e ? readRoute(this.media().id, e.itemId!) : null;
  });

  protected readonly narrators = computed(() => [
    ...new Map((this.book()?.editions ?? []).flatMap((e) => e.narrators).map((n) => [n.id, n])).values(),
  ]);

  protected readonly percent = computed(() => {
    const p = this.book()?.progress;
    return p ? Math.round(p.progression * 100) : null;
  });

  /** Time left for an audio edition, the percentage for a text one. */
  protected readonly progressLabel = computed(() => {
    const b = this.book();
    const p = b?.progress;
    if (!p) return null;
    const edition = b.editions.find((e) => e.id === p.editionId);
    if (edition?.family === 'audio' && edition.durationSeconds) {
      return remainingLabel(edition.durationSeconds * (1 - p.progression), this.translate);
    }
    return this.translate.instant('books_work.progress', { percent: this.percent() });
  });

  /** Whether the viewer is mid-way through this family's edition. */
  protected continues(family: BookFormatFamily): boolean {
    const p = this.book()?.progress;
    return !!p && p.progression > 0 && this.book()!.editions.find((e) => e.id === p.editionId)?.family === family;
  }

  /** The wants that still lack their file, each with the facts its status reads. */
  protected readonly pendingWants = computed(() => {
    const m = this.current();
    return (this.book()?.wants ?? [])
      .filter((w) => !w.hasFile)
      .map((w) => ({
        label: `${this.translate.instant('families.' + w.family)}, ${w.language ? localizeLanguage(w.language, this.translate) : this.translate.instant('wants.any_language')}`,
        facts: { scope: 'want', mediaId: m.id, mediaType: 'book', hasFile: false, monitored: m.monitored, unit: w } satisfies AcquisitionFacts,
      }));
  });

  /** The hero reads the want that most needs attention; once every want has its file, the title. */
  protected readonly titleFacts = computed<AcquisitionFacts>(() => {
    const m = this.current();
    const state = this.host.requestFlow.titleState();
    const rank = (f: AcquisitionFacts) => ATTENTION.indexOf(this.acquisitionViews.describe(f).state);
    const worst = this.pendingWants()
      .map((w) => w.facts)
      .sort((a, b) => rank(a) - rank(b))[0];
    return {
      scope: 'title',
      mediaId: m.id,
      mediaType: 'book',
      hasFile: !worst && !!this.book()?.editions.some((e) => e.hasFile),
      monitored: m.monitored,
      unit: worst?.unit ?? m.acquisition,
      request: pendingRequest(state),
      canRequest: this.host.requestFlow.canRequest(),
      canApprove: this.host.requestFlow.canApprove(),
      watching: state?.watching ?? false,
    };
  });
  private readonly chip = heroAcquisitionChip(() => this.titleFacts());
  protected readonly headerBadge = this.chip.badge;
  protected readonly openDownloadDetail = this.chip.open;

  protected onAcquisitionAct(id: AcquisitionActionId): void {
    const flow = this.host.requestFlow;
    if (id === 'monitor') void this.host.toggleMonitored();
    else if (id === 'edit_profile') this.openDialog(this.wantsOpen, this.wantsDialog());
    else if (id === 'request') flow.openForMedia();
    else if (id === 'notify') void flow.notifyMe();
    else if (id === 'approve') void flow.approve();
  }

  protected readonly wantsOpen = signal(false);
  protected readonly sourcesOpen = signal(false);
  protected readonly seriesOpen = signal(false);
  private readonly wantsDialog = viewChild<string, ElementRef<HTMLDialogElement>>('wantsDialog', { read: ElementRef });
  private readonly sourcesDialog = viewChild<string, ElementRef<HTMLDialogElement>>('sourcesDialog', { read: ElementRef });
  private readonly seriesDialog = viewChild<string, ElementRef<HTMLDialogElement>>('seriesDialog', { read: ElementRef });

  /** Profiles are the wants dialog for a book; both dialogs are offered once rendered. */
  protected readonly actions = computed<MediaActionHandlers>(() =>
    this.canEdit() && this.book()
      ? {
          'media.edit-profiles': () => this.openDialog(this.wantsOpen, this.wantsDialog()),
          'media.edit-series': () => this.openDialog(this.seriesOpen, this.seriesDialog()),
          ...(this.book()!.editions.length && {
            'media.edit-sources': () => this.openDialog(this.sourcesOpen, this.sourcesDialog()),
          }),
        }
      : {},
  );

  protected readonly seriesItems = signal<WorkItem[]>([]);
  protected readonly similarItems = signal<WorkItem[]>([]);
  protected readonly authorItems = signal<WorkItem[]>([]);

  private readonly id = computed(() => this.media().id);
  private readonly seriesId = computed(() => this.book()?.series[0]?.id ?? null);
  protected readonly authorIds = computed(() => this.book()?.authors.map((a) => a.id) ?? []);
  private readonly authorId = computed(() => this.book()?.authors[0]?.id ?? null);

  constructor() {
    effect(() => {
      this.media();
      untracked(() => this.latest.set(null));
    });
    effect(() => {
      const id = this.id();
      const seriesId = this.seriesId();
      const authorId = this.authorId();
      untracked(() => {
        this.seriesItems.set([]);
        this.authorItems.set([]);
        this.similarItems.set([]);
        void this.loadSimilar(id);
        void this.loadSeries(id, seriesId);
        void this.loadAuthor(id, authorId);
      });
    });
  }

  protected listen(): void {
    const m = asBookMedia(this.current());
    if (m) void this.start.listen(m, this.seriesItems());
  }

  protected async reload(): Promise<void> {
    const id = this.id();
    const fresh = await this.mediaApi.getOne(id, { force: true }).catch(() => null);
    if (fresh && this.id() === id) this.latest.set(fresh);
  }

  protected closeSeries(): void {
    this.seriesDialog()?.nativeElement.close();
  }

  protected openDialog(open: { set(v: boolean): void }, dialog: ElementRef<HTMLDialogElement> | undefined): void {
    open.set(true);
    dialog?.nativeElement.showModal();
  }

  private async loadSimilar(id: number): Promise<void> {
    const items = await this.mediaApi.getSimilar(id).then(
      (r) => r.map((m): WorkItem => ({ id: m.id, title: m.title, posterUrl: m.posterUrl ?? null, label: null, progressPercent: 0 })),
      () => [],
    );
    if (this.id() === id) this.similarItems.set(items);
  }

  private async loadSeries(id: number, seriesId: number | null): Promise<void> {
    const items = seriesId == null ? [] : await this.api.collection(seriesId).then((c) => c.entries.map(toItem), () => []);
    if (this.id() === id) this.seriesItems.set(items);
  }

  private async loadAuthor(id: number, authorId: number | null): Promise<void> {
    const items =
      authorId == null
        ? []
        : await this.api.personWorks(authorId, 'author').then(
            (w) => {
              const entries = [...w.series.flatMap((s) => s.works.map(toItem)), ...w.standalone.map((m) => toItem({ position: null, positionEnd: null, positionLabel: null, media: m }))];
              return entries.filter((it, i) => it.id !== id && entries.findIndex((o) => o.id === it.id) === i);
            },
            () => [],
          );
    if (this.id() === id) this.authorItems.set(items);
  }
}
