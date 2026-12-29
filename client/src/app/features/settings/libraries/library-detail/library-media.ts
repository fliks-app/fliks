import {
  Component,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
  OnInit,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { PaginationComponent } from '../../../../shared/components/pagination/pagination';
import { ResolveUrlPipe } from '../../../../core/pipes/resolve-url.pipe';
import { MediaService, Media } from '../../../../core/services/api/media.service';
import { SseService } from '../../../../core/services/sse.service';
import { LibraryDetailState } from './library-detail.state';
import { LibraryFoldersComponent } from './library-folders/library-folders';
import { OrphanScanModalComponent } from './orphan-scan-modal/orphan-scan-modal';
import { mediaDetailLink } from '../../../../core/media-kinds';
import type { MediaType } from '../../../../core/enums/media-type.enum';
import type { BookListInfo } from '../../../../core/services/api/books.models';
import { formatBytes } from '../../../../core/utils/format-bytes';

type Row = Media & { book?: BookListInfo };

const PAGE_SIZE = 30;

@Component({
  selector: 'app-library-media',
  imports: [
    FormsModule,
    TranslatePipe, TranslatePluralPipe,
    RouterLink,
    ResolveUrlPipe,
    PaginationComponent,
    OrphanScanModalComponent,
    LibraryFoldersComponent, LucideDynamicIcon,
  ],
  templateUrl: './library-media.html',
})
export class LibraryMediaComponent implements OnInit {
  protected readonly icons = icons;

  protected readonly typeLabelKeys: Record<MediaType, string> = {
    movie: 'settings.libraries.media_type_movie',
    series: 'settings.libraries.media_type_series',
    book: 'kinds.book',
    comic: 'kinds.comic',
    album: 'kinds.album',
    podcast: 'kinds.podcast',
  };
  private readonly mediaService = inject(MediaService);
  private readonly sse = inject(SseService);
  readonly state = inject(LibraryDetailState);

  private readonly scanModal = viewChild<OrphanScanModalComponent>('scanModal');

  readonly items = signal<Row[]>([]);
  readonly total = signal(0);
  readonly page = signal(1);
  readonly search = signal('');
  readonly loading = signal(true);
  readonly loadError = signal(false);
  readonly unidentifiedOnly = signal(false);
  readonly unidentifiedCount = signal(0);

  private searchTimer: ReturnType<typeof setTimeout> | null = null;

  readonly pageCount = computed(() => Math.max(1, Math.ceil(this.total() / PAGE_SIZE)));

  private readonly importStep = computed(
    () => this.sse.activeProgress().get('OrphanImport')?.current ?? -1,
  );

  constructor() {
    // Rows land while the wizard's background import runs: refresh on each group.
    let last = this.importStep();
    effect(() => {
      const step = this.importStep();
      if (step !== last) untracked(() => void this.load(true));
      last = step;
    });
  }

  ngOnInit() {
    void this.load();
  }

  async load(silent = false) {
    const libraryId = this.state.libraryId();
    if (!libraryId) return;
    if (!silent) this.loading.set(true);
    this.loadError.set(false);
    const q = this.search().trim() || undefined;
    try {
      const [res, unidentified] = await Promise.all([
        this.mediaService.getAll({
          libraryId,
          q,
          page: this.page(),
          limit: PAGE_SIZE,
          // The server ranks a search that names no sort.
          sortBy: q ? undefined : 'title',
          unidentified: this.unidentifiedOnly() || undefined,
        }, { force: true }),
        // Background imports add rows with no client mutation to invalidate the cache.
        this.mediaService.getAll({ libraryId, unidentified: true, limit: 1 }, { force: true }),
      ]);
      this.items.set(res.data);
      this.total.set(res.total);
      this.unidentifiedCount.set(unidentified.total);
    } catch {
      this.loadError.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  /** A book's authors and series, a video's original title when it differs. */
  details(m: Row): string {
    if (m.book) {
      const s = m.book.series;
      const series = s && [s.name, s.position != null ? `#${s.position}` : s.positionLabel].filter(Boolean).join(' ');
      return [m.book.authors.map((a) => a.name).join(', '), series].filter(Boolean).join(' · ');
    }
    return m.originalTitle && m.originalTitle !== m.title ? m.originalTitle : '';
  }

  /** The files' formats (a book's extensions, a video's qualities) and their size on disk. */
  fileSummary(m: Row): { count: number; text: string } | null {
    const files = m.files ?? [];
    if (!files.length) return null;
    const formats = [...new Set(files.map((f) => (m.book ? f.quality.toUpperCase() : f.quality)).filter(Boolean))];
    const size = m.sizeOnDisk ?? files.reduce((n, f) => n + f.size, 0);
    return { count: files.length, text: [...formats, formatBytes(size)].join(' · ') };
  }

  toggleUnidentified() {
    this.unidentifiedOnly.update((v) => !v);
    this.page.set(1);
    void this.load();
  }

  onSearch(value: string) {
    this.search.set(value);
    this.page.set(1);
    if (this.searchTimer) clearTimeout(this.searchTimer);
    this.searchTimer = setTimeout(() => void this.load(), 300);
  }

  goToPage(page: number) {
    if (page < 1 || page > this.pageCount() || page === this.page()) return;
    this.page.set(page);
    void this.load();
  }

  openScan() {
    this.scanModal()?.open(this.state.libraryId());
  }

  mediaLink(m: Media): string[] {
    return mediaDetailLink(m.type, m.id);
  }
}
