import { Component, computed, effect, inject, input, model, output, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { MediaService, type FacetValue, type HdrFormat, type MediaFacets } from '../../core/services/api/media.service';
import { PersonsApiService, type Person } from '../../core/services/api/persons-api.service';
import { isAbort } from '../../core/utils/abortable';
import { localizeLanguage, localizeRegion } from '../../core/utils/language.utils';
import { resolutionLabel } from '../../core/utils/player.utils';
import { ModalComponent } from '../../shared/components/modal';
import { ModalHeaderComponent } from '../../shared/components/modal-header';
import { ModalFooterComponent } from '../../shared/components/modal-footer';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { icons } from '../../shared/icons';
import { EMPTY_ADVANCED_FILTERS, INT_KEYS, toInt4, type LibraryAdvancedFilters } from './library-advanced-filters.model';

type ListKey = 'countries' | 'originalLanguages' | 'studios' | 'keywords' | 'audioLanguages' | 'subtitleLanguages' | 'resolutions' | 'hdrFormats';
type NumberKey = 'yearMin' | 'yearMax' | 'runtimeMin' | 'runtimeMax' | 'voteMin';

interface Section {
  key: ListKey;
  titleKey: string;
  /** Options matching the section's text filter. */
  options: { value: string | number; label: string; count: number }[];
  /** Long lists get a text filter. */
  searchable: boolean;
}

const SEARCHABLE_FROM = 12;
const PERSON_DEBOUNCE_MS = 250;
const PERSON_RESULTS = 8;
const HDR_LABEL_KEYS: Record<HdrFormat, string> = {
  hdr10: 'library.advanced.hdr_hdr10',
  hdr10plus: 'library.advanced.hdr_hdr10plus',
  hlg: 'library.advanced.hdr_hlg',
  dv: 'library.advanced.hdr_dv',
};

/** Advanced filters of a movie/series library: a dialog whose draft applies only on confirm. */
@Component({
  selector: 'app-library-advanced-filters',
  imports: [FormsModule, TranslatePipe, TvSelectDirective, ModalComponent, ModalHeaderComponent, ModalFooterComponent, LucideDynamicIcon],
  templateUrl: './library-advanced-filters.html',
})
export class LibraryAdvancedFiltersComponent {
  private readonly media = inject(MediaService);
  private readonly persons = inject(PersonsApiService);
  private readonly translate = inject(TranslateService);

  readonly libraryId = input<number | undefined>();
  readonly value = input.required<LibraryAdvancedFilters>();
  readonly open = model(false);
  readonly applied = output<LibraryAdvancedFilters>();

  protected readonly icons = icons;
  protected readonly draft = signal<LibraryAdvancedFilters>(EMPTY_ADVANCED_FILTERS);
  protected readonly textFilter = signal<Partial<Record<ListKey, string>>>({});
  protected readonly personQuery = signal('');
  protected readonly personResults = signal<Person[]>([]);
  private readonly loaded = signal<{ libraryId: number; facets: MediaFacets } | null>(null);
  private readonly current = computed(() => {
    const l = this.loaded();
    return l && l.libraryId === this.libraryId() ? l : null;
  });
  protected readonly facets = computed(() => this.current()?.facets ?? null);
  private personTimer?: ReturnType<typeof setTimeout>;
  private personCtl?: AbortController;

  protected readonly sections = computed<Section[]>(() => {
    const l = this.current();
    if (!l) return [];
    const f = l.facets;
    const lang = (v: string) => localizeLanguage(v, this.translate);
    const list = (key: ListKey, titleKey: string, items: FacetValue<string | number>[], label: (v: never) => string): Section => {
      const q = (this.textFilter()[key] ?? '').trim().toLowerCase();
      const options = items.map((i) => ({ value: i.value, label: label(i.value as never), count: i.count }));
      return { key, titleKey, searchable: options.length >= SEARCHABLE_FROM, options: q ? options.filter((o) => o.label.toLowerCase().includes(q)) : options };
    };
    const raw = (v: string) => v;
    return [
      list('countries', 'library.advanced.countries', f.countries, (v: string) => localizeRegion(v, this.translate)),
      list('originalLanguages', 'library.advanced.original_language', f.originalLanguages, lang),
      list('studios', 'library.advanced.studios', f.studios, raw),
      list('keywords', 'library.advanced.keywords', f.keywords, raw),
      list('resolutions', 'library.advanced.resolution', f.resolutions, (v: number) => resolutionLabel(v)),
      list('hdrFormats', 'library.advanced.hdr', f.hdrFormats, (v: HdrFormat) => this.translate.instant(HDR_LABEL_KEYS[v])),
      list('audioLanguages', 'library.advanced.audio_language', f.audioLanguages, lang),
      list('subtitleLanguages', 'library.advanced.subtitle_language', f.subtitleLanguages, lang),
    ].filter((s) => s.options.length || this.hasTextFilter(s.key));
  });

  constructor() {
    effect(() => {
      if (!this.open()) return;
      const id = this.libraryId();
      untracked(() => {
        this.draft.set(this.value());
        this.textFilter.set({});
        this.personQuery.set('');
        this.personResults.set([]);
        if (id) void this.loadFacets(id);
      });
    });
  }

  private hasTextFilter(key: ListKey): boolean {
    return !!this.textFilter()[key];
  }

  private async loadFacets(libraryId: number): Promise<void> {
    try {
      const facets = await this.media.facets(libraryId);
      if (this.libraryId() === libraryId) this.loaded.set({ libraryId, facets });
    } catch {
      if (this.loaded()?.libraryId === libraryId) this.loaded.set(null);
    }
  }

  protected isOn(key: ListKey, value: string | number): boolean {
    return (this.draft()[key] as (string | number)[]).includes(value);
  }

  protected toggle(key: ListKey, value: string | number): void {
    const cur = this.draft()[key] as (string | number)[];
    this.draft.update((d) => ({ ...d, [key]: cur.includes(value) ? cur.filter((v) => v !== value) : [...cur, value] }));
  }

  protected setNumber(key: NumberKey | 'ageRatingMax', value: number | null): void {
    const v = value != null && INT_KEYS.has(key) ? toInt4(value) : value;
    this.draft.update((d) => ({ ...d, [key]: v ?? null }));
  }

  protected setTextFilter(key: ListKey, q: string): void {
    this.textFilter.update((t) => ({ ...t, [key]: q }));
  }

  protected onPersonInput(q: string): void {
    this.personQuery.set(q);
    clearTimeout(this.personTimer);
    this.personCtl?.abort();
    if (q.trim().length < 2) {
      this.personResults.set([]);
      return;
    }
    this.personTimer = setTimeout(async () => {
      const { signal } = (this.personCtl = new AbortController());
      try {
        this.personResults.set(await this.persons.search(q.trim(), signal, { limit: PERSON_RESULTS }));
      } catch (e) {
        if (!isAbort(e)) this.personResults.set([]);
      }
    }, PERSON_DEBOUNCE_MS);
  }

  protected pickPerson(p: Person | null): void {
    this.draft.update((d) => ({ ...d, person: p && { id: p.id, name: p.name } }));
    this.personQuery.set('');
    this.personResults.set([]);
  }

  protected clear(): void {
    this.draft.set(EMPTY_ADVANCED_FILTERS);
  }

  protected apply(): void {
    this.applied.emit(this.draft());
    this.open.set(false);
  }
}
