import {
  Component,
  ElementRef,
  computed,
  inject,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ResolveUrlPipe } from '../../../../core/pipes/resolve-url.pipe';
import {
  MetadataService,
  SearchHit,
  hitCredits,
  searchAuthor,
  searchResultIds,
  searchResultKey,
} from '../../../../core/services/api/metadata.service';
import { MediaService } from '../../../../core/services/api/media.service';
import { ToastService } from '../../../../core/services/toast.service';
import type { MediaType } from '../../../../core/enums/media-type.enum';
import { SearchUnavailableComponent } from '../../../../shared/components/search-unavailable/search-unavailable';
import { ModalHeaderComponent } from '../../../../shared/components/modal-header';
import { ModalComponent } from '../../../../shared/components/modal';
import { TvSelectDirective } from '../../../../shared/directives/tv-select.directive';

/** What the caller knows about the media, used to prefill the criteria. */
export interface IdentifyModalConfig {
  mediaId: number;
  mediaType: MediaType;
  title: string;
  year: number | null;
  path: string | null;
  tmdbId: number | null;
  tvdbId: number | null;
  imdbId: string | null;
  /** An album's first artist, to narrow the search. */
  artist?: string;
}

/** A result identifies by its provider and external id; a video also sends the ids it carries. */
function identifyTarget(r: SearchHit) {
  return { ...searchResultIds(r), provider: r.provider, externalId: r.externalId };
}

const IDS_KINDS: MediaType[] = ['movie', 'series'];

@Component({
  selector: 'app-media-detail-identify-modal',
  imports: [TvSelectDirective, 
    ModalComponent,
    ModalHeaderComponent,
    TranslatePipe,
    FormsModule,
    ResolveUrlPipe,
    SearchUnavailableComponent,
  ],
  templateUrl: './media-detail-identify-modal.component.html',
})
export class MediaDetailIdentifyModalComponent {
  private readonly metadata = inject(MetadataService);
  private readonly media = inject(MediaService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  /** Emitted after a successful re-identification so the page can reload. */
  readonly identified = output<void>();

  private readonly dialogEl = viewChild<string, ElementRef<HTMLDialogElement>>('dialog', { read: ElementRef });

  readonly config = signal<IdentifyModalConfig | null>(null);
  readonly formTitle = signal('');
  readonly formYear = signal<number | null>(null);
  readonly formArtist = signal('');
  readonly formImdbId = signal('');
  readonly formTmdbId = signal<number | null>(null);
  readonly formTvdbId = signal<number | null>(null);
  /** Providers serving the media's kind; '' searches the first one. */
  readonly providers = signal<{ provider: string; label: string }[]>([]);
  readonly formProvider = signal('');

  readonly searching = signal(false);
  readonly searched = signal(false);
  /** A provider failed before the answer: an empty one is not a "no result". */
  readonly degraded = signal(false);
  readonly results = signal<SearchHit[]>([]);
  /** Key of the result being applied, or 'ids' for the typed-ids button. */
  readonly applyingKey = signal<string | null>(null);

  readonly key = searchResultKey;
  readonly credits = hitCredits;
  /** Only an album is narrowed by its artist. */
  readonly takesArtist = computed(() => this.config()?.mediaType === 'album');

  /** The typed TMDB, TVDB and IMDb ids only name a movie or a series. */
  readonly takesIds = computed(() => IDS_KINDS.includes(this.config()?.mediaType as MediaType));

  open(config: IdentifyModalConfig) {
    this.config.set(config);
    this.formTitle.set(config.title);
    this.formYear.set(config.year);
    this.formArtist.set(config.artist ?? '');
    this.formImdbId.set(config.imdbId ?? '');
    this.formTmdbId.set(config.tmdbId);
    this.formTvdbId.set(config.tvdbId);
    this.results.set([]);
    this.searched.set(false);
    this.degraded.set(false);
    this.formProvider.set('');
    this.providers.set([]);
    void this.metadata
      .providersServing(config.mediaType)
      .then((p) => this.providers.set(p))
      .catch(() => undefined);
    this.dialogEl()?.nativeElement.showModal();
  }

  close() {
    this.dialogEl()?.nativeElement.close();
  }

  /** An id criterion identifies outright — no search needed, so applying it
   *  directly is both faster and exact. Otherwise search by title + year. */
  async search() {
    const cfg = this.config();
    if (!cfg) return;
    this.searching.set(true);
    try {
      const title = this.formTitle().trim();
      const year = this.formYear();
      const answer = title
        ? await this.metadata.searchAnswer(cfg.mediaType, title, {
            year: year ?? undefined,
            provider: this.formProvider() || undefined,
            mediaId: cfg.mediaId,
            author: searchAuthor(cfg.mediaType, this.formArtist()),
          })
        : { hits: [], degraded: false };
      this.results.set(answer.hits);
      this.degraded.set(answer.degraded);
      this.searched.set(true);
    } finally {
      this.searching.set(false);
    }
  }

  /** True when a candidate is already another title in the library — applying it
   *  would collide on the unique (type, tmdbId), so the backend refuses. */
  isTaken(result: SearchHit): boolean {
    const cfg = this.config();
    return result.existingMediaId != null && result.existingMediaId !== cfg?.mediaId;
  }

  /** `publisher · year · N p.` of a book hit, the facts that tell its editions apart. */
  bookFacts(r: SearchHit): string {
    const pages = r.pageCount
      ? this.translate.instant('media_detail.identify_pages', { count: r.pageCount })
      : null;
    return [r.publisher, r.year, pages].filter(Boolean).join(' · ');
  }

  async apply(result: SearchHit) {
    const cfg = this.config();
    if (!cfg || this.isTaken(result)) return;
    this.applyingKey.set(searchResultKey(result));
    try {
      await this.media.identify(cfg.mediaId, identifyTarget(result));
      this.toast.success(this.translate.instant('media_detail.identify_success'));
      this.close();
      this.identified.emit();
    } catch {
      // the global interceptor surfaces the 409 / provider error
    } finally {
      this.applyingKey.set(null);
    }
  }

  /** Applies the ids typed by hand, bypassing the results grid. */
  async applyIds() {
    const cfg = this.config();
    if (!cfg) return;
    const target = {
      ...((this.formTmdbId() ?? 0) > 0 ? { tmdbId: this.formTmdbId()! } : {}),
      ...(this.formTvdbId() != null ? { tvdbId: this.formTvdbId()! } : {}),
      ...(this.formImdbId().trim() ? { imdbId: this.formImdbId().trim() } : {}),
    };
    if (!Object.keys(target).length) return;
    this.applyingKey.set('ids');
    try {
      await this.media.identify(cfg.mediaId, target);
      this.toast.success(this.translate.instant('media_detail.identify_success'));
      this.close();
      this.identified.emit();
    } catch {
      // handled by the global interceptor
    } finally {
      this.applyingKey.set(null);
    }
  }
}
