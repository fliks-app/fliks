import { Component, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { SUBTITLE_LANGUAGE_CODES } from '../../core/constants/subtitle-languages';
import type { PersonListItem } from '../../core/services/api/books.models';
import { MediaService, type FacetValue, type HdrFormat, type MediaFacets } from '../../core/services/api/media.service';
import { PersonsApiService, type Person } from '../../core/services/api/persons-api.service';
import { DeviceService } from '../../core/services/device.service';
import { TvService } from '../../core/services/tv.service';
import { isAbort } from '../../core/utils/abortable';
import { localizeLanguage, localizeRegion } from '../../core/utils/language.utils';
import { resolutionLabel } from '../../core/utils/player.utils';
import { DropdownMenuComponent } from '../../shared/components/dropdown-menu';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';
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

interface Chip {
  id: string;
  kind: 'single' | 'multi' | 'person' | 'range' | 'vote';
  title: string;
  /** Value summary when the filter is active. */
  display: string | null;
}

interface SingleDef {
  titleKey: string;
  anyKey: string;
  options: Option[];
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
const FORMAT_OPTIONS = [
  { value: 'text', labelKey: 'books_library.format_text' },
  { value: 'audio', labelKey: 'books_library.format_audio' },
];

/** Chip row of the library page: every filter is a chip opening its own menu, and a change applies at once. */
@Component({
  selector: 'app-library-filter-bar',
  imports: [FormsModule, TranslatePipe, DropdownMenuComponent, TvRowDirective, LucideDynamicIcon],
  templateUrl: './library-filter-bar.html',
})
export class LibraryFilterBarComponent {
  private readonly media = inject(MediaService);
  private readonly persons = inject(PersonsApiService);
  private readonly translate = inject(TranslateService);
  private readonly tv = inject(TvService);
  private readonly device = inject(DeviceService);

  readonly libraryId = input<number | undefined>();
  readonly bookOnly = input(false);
  readonly canMonitoring = input(false);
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
  /** Menus are clipped by a scrolling row, so only the bottom-sheet form factors scroll. */
  protected readonly scrolls = computed(() => this.tv.isTv() || this.device.isTouch());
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
      ...adv('watched', 'library.filter_watched_label', 'library.filter_disabled', watched),
      ...adv('status', 'library.filter_status_label', 'library.filter_disabled', [
        { value: 'downloaded', label: t('library.filter_downloaded') },
        { value: 'missing', label: t('library.filter_missing') },
        { value: 'cutoffUnmet', label: t('library.filter_cutoff_unmet') },
      ]),
      ...adv('monitored', 'library.filter_monitoring_label', 'library.filter_disabled', [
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

  protected readonly chips = computed<Chip[]>(() => {
    const out: Chip[] = [];
    const vals = this.values();
    const singles = this.singles();
    const single = (id: string) => {
      const s = singles[id];
      const v = vals[id] ?? '';
      out.push({ id, kind: 'single', title: this.translate.instant(s.titleKey), display: v ? (s.options.find((o) => o.value === v)?.label ?? v) : null });
    };
    single('watched');
    if (!this.bookOnly()) single('status');
    if (!this.bookOnly() && this.canMonitoring()) single('monitored');
    if (this.bookOnly()) for (const id of ['format', 'language', 'authorId', 'narratorId']) single(id);
    const f = this.facets();
    if (!f) return out;
    const adv = this.advanced();
    const lists = this.lists();
    const multi = (id: ListKey) => {
      const l = lists[id];
      if (!l.options.length) return;
      const picked = adv[id] as (string | number)[];
      const first = l.options.find((o) => o.value === picked[0])?.label ?? String(picked[0]);
      out.push({ id, kind: 'multi', title: this.translate.instant(l.titleKey), display: picked.length ? (picked.length === 1 ? first : String(picked.length)) : null });
    };
    const t = (k: string) => this.translate.instant(k);
    const range = (id: RangeKey, titleKey: string, unit = '') => {
      if (!f[id]) return;
      const lo = adv[`${id}Min`];
      const hi = adv[`${id}Max`];
      const u = unit ? ` ${unit}` : '';
      out.push({ id, kind: 'range', title: t(titleKey), display: lo == null && hi == null ? null : lo != null && hi != null ? `${lo}–${hi}${u}` : lo != null ? `≥ ${lo}${u}` : `≤ ${hi}${u}` });
    };
    multi('countries');
    multi('originalLanguages');
    multi('studios');
    multi('keywords');
    out.push({ id: 'person', kind: 'person', title: t('library.advanced.person'), display: adv.person?.name ?? null });
    range('year', 'library.advanced.year');
    range('runtime', 'library.advanced.runtime', t('library.advanced.minutes'));
    if (singles['ageRatingMax'].options.length) {
      const v = adv.ageRatingMax;
      out.push({ id: 'ageRatingMax', kind: 'single', title: t('library.advanced.age_rating'), display: v == null ? null : this.translate.instant('library.advanced.age_max', { age: v }) });
    }
    out.push({ id: 'voteMin', kind: 'vote', title: t('search.rating_label'), display: adv.voteMin == null ? null : `≥ ${adv.voteMin}` });
    multi('resolutions');
    multi('hdrFormats');
    multi('audioLanguages');
    multi('subtitleLanguages');
    return out;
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

  protected single(id: string): { anyKey: string; options: Option[]; searchable: boolean } {
    const s = this.singles()[id];
    const q = (this.textFilter()[id] ?? '').trim().toLowerCase();
    return { anyKey: s.anyKey, searchable: s.options.length >= SEARCHABLE_FROM, options: q ? s.options.filter((o) => o.label.toLowerCase().includes(q)) : s.options };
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
