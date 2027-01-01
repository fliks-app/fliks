import {
  Component,
  ElementRef,
  Injector,
  type OnDestroy,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  untracked,
  signal,
} from '@angular/core';
import { DatePipe } from '@angular/common';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import {
  ANNOTATION_COLOURS,
  type Annotation,
  type AnnotationColour,
} from './annotations-api.service';
import { ReaderSession } from './reader-session';
import { ReaderSettingsService } from './reader-settings.service';
import { COLOUR_HEX, groupByChapter } from './reader-annotations';
import type { SearchHit } from './reader-search';

export type SidebarTab = 'contents' | 'bookmarks' | 'notes' | 'search';

export interface TocEntry {
  title: string;
  depth: number;
  /** Where the chapter starts and ends in the book, 0..1. */
  start: number;
  end: number;
}

/** The side panel: contents with read marks, bookmarks, highlights and notes grouped by chapter, and the search results. */
@Component({
  selector: 'app-reader-sidebar',
  imports: [
    DatePipe,
    TranslatePipe, LucideDynamicIcon],
  templateUrl: './reader-sidebar.html',
  styleUrl: './reader-panel.css',
})
export class ReaderSidebarComponent implements OnDestroy {
  protected readonly icons = icons;

  readonly tab = model.required<SidebarTab>();
  readonly toc = input.required<TocEntry[]>();
  readonly currentRow = input.required<number>();
  readonly progression = input.required<number>();
  readonly annotations = input.required<Annotation[]>();
  readonly tocRows = input.required<{ href: string; title: string }[]>();
  readonly hits = input.required<SearchHit[]>();
  readonly searching = input.required<boolean>();
  readonly searched = input.required<boolean>();
  readonly focusId = input<number | null>(null);
  readonly searchText = input('');

  readonly closed = output<void>();
  readonly goToc = output<number>();
  readonly goAnnotation = output<Annotation>();
  readonly removeAnnotation = output<Annotation>();
  readonly saveNote = output<{ annotation: Annotation; note: string }>();
  readonly exportMarkdown = output<void>();
  readonly query = output<string>();
  readonly goHit = output<SearchHit>();

  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);
  private readonly session = inject(ReaderSession, { optional: true });

  protected readonly tabs = computed<SidebarTab[]>(() => {
    const f = this.session?.features?.();
    if (f?.bookmarks === false) return ['contents'];
    return f?.contents === false ? ['bookmarks', 'notes'] : ['contents', 'bookmarks', 'notes'];
  });
  protected readonly colours = ANNOTATION_COLOURS;
  protected readonly hex = COLOUR_HEX;
  private readonly store = inject(ReaderSettingsService);
  protected readonly filter = signal<AnnotationColour | null>(this.store.panel().notesFilter);
  protected readonly editing = signal<number | null>(null);

  protected readonly bookmarks = computed(() =>
    this.annotations().filter((a) => a.kind === 'bookmark'),
  );
  protected readonly highlights = computed(() =>
    this.annotations().filter((a) => a.kind === 'highlight'),
  );
  /** A colour whose last highlight is gone stops filtering. */
  protected readonly activeFilter = computed(() => {
    const f = this.filter();
    return f && this.count(f) ? f : null;
  });
  protected readonly notes = computed(() => {
    const f = this.activeFilter();
    return groupByChapter(
      this.highlights().filter((a) => !f || a.colour === f),
      this.tocRows(),
    );
  });
  protected readonly bookmarkGroups = computed(() =>
    groupByChapter(this.bookmarks(), this.tocRows()),
  );

  /** The note handed over for saving. */
  private sent: { id: number; note: string } | null = null;

  constructor() {
    // The field closes once the list shows the note: one not saved stays typed.
    effect(() => {
      const list = this.annotations();
      const sent = this.sent;
      if (!sent || !list.some((a) => a.id === sent.id && a.note === sent.note)) return;
      this.sent = null;
      if (untracked(this.editing) === sent.id) this.editing.set(null);
    });
    // The panel opens with a control focused: the search field on its tab, else the selected tab.
    effect(() => {
      const search = this.tab() === 'search';
      afterNextRender(
        () =>
          this.host.nativeElement
            .querySelector<HTMLElement>(search ? 'input[type=search]' : '[role=tab][aria-selected=true]')
            ?.focus(),
        { injector: this.injector },
      );
    });
  }

  /** A chapter is read once the reader is past its end; the current one shows how far in it is. */
  protected isRead(e: TocEntry, i: number): boolean {
    return i !== this.currentRow() && e.end <= this.progression() + 1e-6;
  }

  protected chapterPercent(e: TocEntry): number {
    const span = e.end - e.start;
    return span > 0
      ? Math.round(Math.min(1, Math.max(0, (this.progression() - e.start) / span)) * 100)
      : 0;
  }

  protected count(colour: AnnotationColour): number {
    return this.highlights().filter((a) => a.colour === colour).length;
  }

  /** Saved on a click only: a book without that colour shows all its notes and keeps the choice for the next. */
  protected pickFilter(colour: AnnotationColour | null): void {
    this.filter.set(colour === this.activeFilter() ? null : colour);
    this.store.savePanel({ notesFilter: this.filter() });
  }

  protected startEdit(id: number): void {
    this.editing.set(id);
    afterNextRender(() => this.host.nativeElement.querySelector('textarea')?.focus(), {
      injector: this.injector,
    });
  }

  protected commit(a: Annotation, value: string): void {
    const note = value.trim();
    if (note === a.note) return this.editing.set(null);
    this.sent = { id: a.id, note };
    this.saveNote.emit({ annotation: a, note });
  }

  /** Saves a note still being typed; the owner calls it before the panel goes, as no blur follows a removal. */
  flushNote(): void {
    const id = this.editing();
    const field = this.host.nativeElement.querySelector('textarea');
    const a = this.annotations().find((x) => x.id === id);
    if (a && field) this.commit(a, field.value);
  }

  /** A note typed when the reader goes away without a blur: the output is dead by now, so it saves through the engine. */
  ngOnDestroy(): void {
    const a = this.annotations().find((x) => x.id === this.editing());
    const field = this.host.nativeElement.querySelector('textarea');
    const note = field?.value.trim();
    if (a && note != null && note !== a.note && !(this.sent?.id === a.id && this.sent.note === note)) {
      this.editing.set(null);
      void this.session?.engine()?.notes?.save({ annotation: a, note });
    }
  }

  protected text(e: Event): string {
    return (e.target as HTMLInputElement).value;
  }
}
