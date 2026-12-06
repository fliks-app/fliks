import { Component, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { SUBTITLE_LANGUAGE_CODES } from '../../core/constants/subtitle-languages';
import type { PersonListItem } from '../../core/services/api/books.models';
import { MediaService, type FacetValue, type HdrFormat, type MediaFacets } from '../../core/services/api/media.service';
import { PersonsApiService, type Person } from '../../core/services/api/persons-api.service';
import { isAbort } from '../../core/utils/abortable';
import { localizeLanguage, localizeRegion } from '../../core/utils/language.utils';
import { resolutionLabel } from '../../core/utils/player.utils';
import { DropdownMenuComponent } from '../../shared/components/dropdown-menu';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { icons } from '../../shared/icons';
import { INT_KEYS, toInt4, type LibraryAdvancedFilters } from './library-advanced-filters.model';

type ListKey = 'countries' | 'originalLanguages' | 'studios' | 'keywords' | 'audioLanguages' | 'subtitleLanguages' | 'resolutions' | 'hdrFormats';
type NumberKey = 'yearMin' | 'yearMax' | 'runtimeMin' | 'runtimeMax' | 'voteMin' | 'ageRatingMax';
type RangeKey = 'year' | 'runtime';

/** The simple filters, as keyed by `values` and `valueChange`. */
export interface FilterValueChange {
  key: string;
  value: string;
}

interface Option {
  value: string | number;
  label: string;
  count?: number;
}

type Group = 'library' | 'title' | 'file' | 'books';

interface Field {
  id: string;
  group: Group;
  kind: 'single' | 'multi' | 'person' | 'range' | 'vote';
  label: string;
  active: boolean;
  /** Trigger text of a multi field: the value, the values or a count; null when empty. */
  summary: string | null;
}

interface Section {
  group: Group;
  titleKey: string;
  fields: Field[];
}

interface SingleDef {
  titleKey: string;
  anyKey: string;
  options: Option[];
}

const SEARCHABLE_FROM = 12;
const SUMMARY_MAX_CHARS = 24;
const PERSON_DEBOUNCE_MS = 250;
const PERSON_RESULTS = 8;
const HDR_LABEL_KEYS: Record<HdrFormat, string> = {
  hdr10: 'library.advanced.hdr_hdr10',
  hdr10plus: 'library.advanced.hdr_hdr10plus',
  hlg: 'library.advanced.hdr_hlg',
  dv: 'library.advanced.hdr_dv',
};
const FORMAT_OPTIONS = [
  { value: 'text', labelKey: 'books_library.format_text' },
  { value: 'audio', labelKey: 'books_library.format_audio' },
];

/** Criteria panel of the library page: one labelled field per filter, grouped in sections, and a change applies at once. */
@Component({
  selector: 'app-library-filter-panel',
  imports: [FormsModule, TranslatePipe, DropdownMenuComponent, TvSelectDirective, LucideDynamicIcon],
  templateUrl: './library-filter-panel.html',
})
export class LibraryFilterPanelComponent {
  private readonly media = inject(MediaService);
  private readonly persons = inject(PersonsApiService);
  private readonly translate = inject(TranslateService);

  readonly libraryId = input<number | undefined>();
  readonly bookOnly = input(false);
  readonly canMonitoring = input(false);
  /** The library holds video: only then watched and cutoff filters apply. */
  readonly hasVideo = input(true);
  readonly canAdvanced = input(false);
  /** Current value of each simple filter: monitored, watched, status and the book filters. */
  readonly values = input.required<Record<string, string>>();
  readonly advanced = input.required<LibraryAdvancedFilters>();
  readonly authors = input<PersonListItem[]>([]);
  readonly narrators = input<PersonListItem[]>([]);
  readonly hasActive = input(false);
  readonly valueChange = output<FilterValueChange>();
  readonly advancedChange = output<LibraryAdvancedFilters>();
  readonly cleared = output<void>();

  protected readonly icons = icons;
  protected readonly textFilter = signal<Record<string, string>>({});
  protected readonly personQuery = signal('');
  protected readonly personResults = signal<Person[]>([]);
  private readonly loaded = signal<{ libraryId: number; facets: MediaFacets } | null>(null);
  private readonly facets = computed(() => {
    const l = this.loaded();
    return l && l.libraryId === this.libraryId() && this.canAdvanced() ? l.facets : null;
  });
  private personTimer?: ReturnType<typeof setTimeout>;
  private personCtl?: AbortController;

  private readonly singles = computed<Record<string, SingleDef>>(() => {
    const adv = (key: string, titleKey: string, anyKey: string, options: Option[]) => ({ [key]: { titleKey, anyKey, options } });
    const book = (key: string, titleKey: string, options: Option[]) => adv(key, titleKey, 'books_library.filter_any', options);
    const t = (k: string) => this.translate.instant(k);
    const people = (list: PersonListItem[]) => list.map((p) => ({ value: String(p.id), label: p.name }));
    const watched = [
      { value: 'watched', label: t('library.filter_watched') },
      { value: 'unwatched', label: t('library.filter_unwatched') },
      ...(this.bookOnly() ? [{ value: 'inProgress', label: t('books_library.filter_in_progress') }] : []),
    ];
    return {
      ...adv('watched', 'library.filter_watched_label', 'library.advanced.any', watched),
      ...adv('status', 'library.filter_status_label', 'library.advanced.any', [
        { value: 'downloaded', label: t('library.filter_downloaded') },
        { value: 'missing', label: t('library.filter_missing') },
        ...(this.hasVideo() ? [{ value: 'cutoffUnmet', label: t('library.filter_cutoff_unmet') }] : []),
      ]),
      ...adv('monitored', 'library.filter_monitoring_label', 'library.advanced.any', [
        { value: 'true', label: t('library.filter_monitored') },
        { value: 'false', label: t('library.filter_unmonitored') },
      ]),
      ...adv('ageRatingMax', 'library.advanced.age_rating', 'library.advanced.any',
        (this.facets()?.ageRatings ?? []).map((a) => ({ value: String(a.value), label: this.translate.instant('library.advanced.age_max', { age: a.value }) }))),
      ...book('format', 'books_library.filter_format', FORMAT_OPTIONS.map((o) => ({ value: o.value, label: t(o.labelKey) }))),
      ...book('language', 'books_library.filter_language', SUBTITLE_LANGUAGE_CODES.map((c) => ({ value: c, label: localizeLanguage(c, this.translate) }))),
      ...book('authorId', 'books_library.filter_author', people(this.authors())),
      ...book('narratorId', 'books_library.filter_narrator', people(this.narrators())),
    };
  });

  private readonly lists = computed<Record<string, { titleKey: string; key: ListKey; options: Option[] }>>(() => {
    const f = this.facets();
    if (!f) return {};
    const lang = (v: string) => localizeLanguage(v, this.translate);
    const list = (key: ListKey, titleKey: string, items: FacetValue<string | number>[], label: (v: never) => string) =>
      [key, { key, titleKey, options: items.map((i) => ({ value: i.value, label: label(i.value as never), count: i.count })) }] as const;
    const raw = (v: string) => v;
    return Object.fromEntries([
      list('countries', 'library.advanced.countries', f.countries, (v: string) => localizeRegion(v, this.translate)),
      list('originalLanguages', 'library.advanced.original_language', f.originalLanguages, lang),
      list('studios', 'library.advanced.studios', f.studios, raw),
      list('keywords', 'library.advanced.keywords', f.keywords, raw),
      list('resolutions', 'library.advanced.resolution', f.resolutions, (v: number) => resolutionLabel(v)),
      list('hdrFormats', 'library.advanced.hdr', f.hdrFormats, (v: HdrFormat) => this.translate.instant(HDR_LABEL_KEYS[v])),
      list('audioLanguages', 'library.advanced.audio_language', f.audioLanguages, lang),
      list('subtitleLanguages', 'library.advanced.subtitle_language', f.subtitleLanguages, lang),
    ]);
  });

  protected readonly sections = computed<Section[]>(() => {
    const fields: Field[] = [];
    const vals = this.values();
    const adv = this.advanced();
    const f = this.facets();
    const t = (k: string) => this.translate.instant(k);
    const add = (id: string, group: Group, kind: Field['kind'], labelKey: string, active: boolean, summary: string | null = null) =>
      fields.push({ id, group, kind, label: t(labelKey), active, summary });
    const single = (id: string, group: Group) => add(id, group, 'single', this.singles()[id].titleKey, !!vals[id]);
    const multi = (id: ListKey) => {
      const l = this.lists()[id];
      if (!l.options.length) return;
      const picked = adv[id] as (string | number)[];
      const names = picked.map((v) => l.options.find((o) => o.value === v)?.label ?? String(v));
      const joined = names.join(', ');
      const summary = !names.length ? null : names.length === 1 || (names.length === 2 && joined.length <= SUMMARY_MAX_CHARS) ? joined : this.translate.instant('library.filters.n_selected', { count: names.length });
      add(id, id === 'resolutions' || id === 'hdrFormats' || id === 'audioLanguages' || id === 'subtitleLanguages' ? 'file' : 'title', 'multi', l.titleKey, picked.length > 0, summary);
    };
    if (this.hasVideo() || this.bookOnly()) single('watched', 'library');
    if (!this.bookOnly()) single('status', 'library');
    if (!this.bookOnly() && this.canMonitoring()) single('monitored', 'library');
    if (this.bookOnly()) for (const id of ['format', 'language', 'authorId', 'narratorId']) single(id, 'books');
    if (f) {
      multi('countries');
      multi('originalLanguages');
      multi('studios');
      multi('keywords');
      add('person', 'title', 'person', 'library.advanced.person', !!adv.person);
      if (f.year) add('year', 'title', 'range', 'library.advanced.year', adv.yearMin != null || adv.yearMax != null);
      if (f.runtime) add('runtime', 'title', 'range', 'library.advanced.runtime', adv.runtimeMin != null || adv.runtimeMax != null);
      if (this.singles()['ageRatingMax'].options.length) add('ageRatingMax', 'title', 'single', 'library.advanced.age_rating', adv.ageRatingMax != null);
      add('voteMin', 'title', 'vote', 'search.rating_label', adv.voteMin != null);
      multi('resolutions');
      multi('hdrFormats');
      multi('audioLanguages');
      multi('subtitleLanguages');
    }
    const heads: [Group, string][] = [['library', 'group_library'], ['title', 'group_title'], ['file', 'group_file'], ['books', 'group_books']];
    return heads
      .map(([group, key]) => ({ group, titleKey: `library.filters.${key}`, fields: fields.filter((x) => x.group === group) }))
      .filter((x) => x.fields.length);
  });

  constructor() {
    effect(() => {
      const id = this.libraryId();
      if (!id || !this.canAdvanced()) return;
      untracked(() => void this.loadFacets(id));
    });
  }

  private async loadFacets(libraryId: number): Promise<void> {
    if (this.loaded()?.libraryId === libraryId) return;
    try {
      const facets = await this.media.facets(libraryId);
      if (this.libraryId() === libraryId) this.loaded.set({ libraryId, facets });
    } catch {
      this.loaded.set(null);
    }
  }

  protected single(id: string): { anyKey: string; options: Option[] } {
    return this.singles()[id];
  }

  protected singleValue(id: string): string {
    return id === 'ageRatingMax' ? String(this.advanced().ageRatingMax ?? '') : (this.values()[id] ?? '');
  }

  protected setSingle(id: string, value: string): void {
    if (id === 'ageRatingMax') this.setNumber(id, value === '' ? null : Number(value));
    else this.valueChange.emit({ key: id, value });
  }

  protected list(id: string): { options: Option[]; searchable: boolean } {
    const l = this.lists()[id];
    const q = (this.textFilter()[id] ?? '').trim().toLowerCase();
    return { searchable: l.options.length >= SEARCHABLE_FROM, options: q ? l.options.filter((o) => o.label.toLowerCase().includes(q)) : l.options };
  }

  protected isOn(id: string, value: string | number): boolean {
    return (this.advanced()[id as ListKey] as (string | number)[]).includes(value);
  }

  protected toggle(id: string, value: string | number): void {
    const cur = this.advanced()[id as ListKey] as (string | number)[];
    this.advancedChange.emit({ ...this.advanced(), [id]: cur.includes(value) ? cur.filter((v) => v !== value) : [...cur, value] });
  }

  protected setText(id: string, q: string): void {
    this.textFilter.update((t) => ({ ...t, [id]: q }));
  }

  protected numberOf(key: string): number | null {
    return this.advanced()[key as NumberKey];
  }

  protected rangeBounds(id: string): { min: number; max: number } | null {
    return this.facets()?.[id as RangeKey] ?? null;
  }

  protected onNumber(key: string, input: HTMLInputElement): void {
    this.setNumber(key as NumberKey, input.value === '' ? null : input.valueAsNumber);
  }

  private setNumber(key: NumberKey, value: number | null): void {
    const v = value != null && INT_KEYS.has(key) ? toInt4(value) : value;
    this.advancedChange.emit({ ...this.advanced(), [key]: v != null && Number.isFinite(v) ? v : null });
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
    this.advancedChange.emit({ ...this.advanced(), person: p && { id: p.id, name: p.name } });
    this.personQuery.set('');
    this.personResults.set([]);
  }
}
