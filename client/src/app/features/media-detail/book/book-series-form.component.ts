import { Component, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { BooksApiService } from '../../../core/services/api/books-api.service';
import { MediaService } from '../../../core/services/api/media.service';
import type { MediaType } from '../../../core/enums/media-type.enum';
import type { SeriesRef } from '../../../core/services/api/books.models';

const NEW = 'new';

/** Wording of the form: a book is in a series, any other title in a collection. */
export const COLLECTION_KEYS = {
  book: { edit: 'books_work.series_edit', name: 'books_work.series_name', new: 'books_work.series_new', reset: 'books_work.series_reset', remove: 'books_work.series_remove' },
  other: { edit: 'collection_edit.edit', name: 'collection_edit.name', new: 'collection_edit.new', reset: 'collection_edit.reset', remove: 'collection_edit.remove' },
};
export const collectionKeys = (kind: MediaType) => (kind === 'book' ? COLLECTION_KEYS.book : COLLECTION_KEYS.other);

/** Puts a title in a collection by hand (a book in a series of its authors), or in a new one, or takes it out. */
@Component({
  selector: 'app-book-series-form',
  imports: [TranslatePipe, SelectFieldComponent],
  templateUrl: './book-series-form.component.html',
  host: { class: 'block' },
})
export class BookSeriesFormComponent {
  readonly mediaId = input.required<number>();
  readonly kind = input<MediaType>('book');
  readonly series = input<SeriesRef | null>(null);
  readonly authorIds = input<number[]>([]);
  /** The series is a hand choice the providers no longer overwrite. */
  readonly locked = input(false);
  readonly done = output<void>();

  private readonly api = inject(BooksApiService);
  private readonly mediaApi = inject(MediaService);
  protected readonly keys = computed(() => collectionKeys(this.kind()));
  protected readonly NEW = NEW;
  protected readonly name = signal('');
  protected readonly choice = signal(NEW);
  protected readonly position = signal('');
  protected readonly busy = signal(false);
  private readonly ofAuthors = signal<{ id: number; name: string }[]>([]);
  private readonly allSeries = signal<{ id: number; name: string }[]>([]);

  private readonly isBook = computed(() => this.kind() === 'book');
  protected readonly options = computed(() => {
    const current = this.series();
    const others = [...this.allSeries()].sort((a, b) => a.name.localeCompare(b.name));
    const all = [...(current ? [{ id: current.id, name: current.name }] : []), ...this.ofAuthors(), ...others];
    return [...new Map(all.map((s) => [s.id, s])).values()];
  });
  protected readonly isNew = computed(() => this.options().length === 0 || this.choice() === NEW);
  protected readonly canSave = computed(() => !this.busy() && (!this.isNew() || !!this.name().trim()));

  constructor() {
    effect(() => {
      const s = this.series();
      untracked(() => {
        this.name.set('');
        this.choice.set(s ? String(s.id) : NEW);
        this.position.set(s?.positionLabel ?? (s?.position != null ? String(s.position) : ''));
      });
    });
    effect(() => {
      const kind = this.kind();
      untracked(() => void this.loadAllSeries(kind));
    });
    effect(() => {
      const ids = this.authorIds();
      untracked(() => void this.loadAuthorSeries(ids));
    });
  }

  protected save(): Promise<void> {
    const position = this.position().trim() || null;
    const target = this.isNew() ? { name: this.name().trim() } : { id: Number(this.choice()) };
    return this.run(() => (this.isBook() ? this.api.putSeries(this.mediaId(), { ...target, position }) : this.mediaApi.putCollection(this.mediaId(), { ...target, position })));
  }

  protected remove(): Promise<void> {
    return this.run(() => (this.isBook() ? this.api.deleteSeries(this.mediaId()) : this.mediaApi.deleteCollection(this.mediaId())));
  }

  protected reset(): Promise<void> {
    return this.run(() => (this.isBook() ? this.api.resetSeries(this.mediaId()) : this.mediaApi.resetCollection(this.mediaId())));
  }

  private async run(call: () => Promise<unknown>): Promise<void> {
    this.busy.set(true);
    try {
      await call();
      this.done.emit();
    } catch {
      /* the global interceptor toasts the failure */
    } finally {
      this.busy.set(false);
    }
  }

  private async loadAllSeries(kind: MediaType): Promise<void> {
    const all = await this.api.collections({ kind }, undefined, true).catch(() => []);
    this.allSeries.set(all.map((c) => ({ id: c.id, name: c.name })));
  }

  private async loadAuthorSeries(ids: number[]): Promise<void> {
    const all = await Promise.all(ids.map((id) => this.api.personWorks(id, 'author', true).then((w) => w.series.map((s) => s.collection), () => [])));
    this.ofAuthors.set(all.flat());
  }
}
