import { computed, signal } from '@angular/core';
import type { Media } from '../../../core/services/api/media.service';
import type { BookEdition } from '../../../core/services/api/books.models';
import type { ComicIssue } from '../../../core/services/api/comics.models';
import type { Track } from '../../../core/services/api/music.models';
import type { Episode, Season } from '../../../core/services/api/media.service';
import type { Person } from '../../../core/services/api/persons-api.service';
import type { EditBody, EditLevel, FieldSources } from '../../../core/services/api/metadata-edit.models';
import { asBookMedia } from '../../../core/services/api/book-media';
import { asComicMedia } from '../../../features/media-detail/comic/comic-media';

export type FieldType = 'text' | 'number' | 'date' | 'area' | 'select' | 'chips' | 'dates' | 'credits';

/** One line of the credits list: cast carries a character, crew a job and department. */
export interface CreditEntry {
  personId: number;
  name: string;
  avatarUrl: string | null;
  role: 'cast' | 'crew';
  character: string;
  job: string;
  department: string;
}
export type FieldValue = string | number | null | string[] | Record<string, string> | CreditEntry[];

export interface FieldSpec {
  /** The wire name: a `set` key, an `unlock` name and the key of `fieldSources`. */
  key: string;
  type: FieldType;
  half?: boolean;
  /** Not editable: read from the file. */
  readonly?: boolean;
  /** A `select`'s values; each is translated at `metadata_editor.option.<key>.<value>`. */
  options?: string[];
  /** Cannot be cleared. */
  required?: boolean;
  /** Label key under `metadata_editor.field`, when it is not the wire name. */
  label?: string;
  /** The wire value of a field that is a part of a bigger one. */
  toWire?: (v: FieldValue) => unknown;
}

export interface SectionSpec {
  /** Stable id of the section within the dialog. */
  id: string;
  /** Translation key of the section heading; absent for the main section. */
  titleKey?: string;
  level: EditLevel;
  entityId: number;
  fields: FieldSpec[];
  /** The field values of an entity as the server answers it. */
  read: (entity: Record<string, unknown>) => Record<string, FieldValue>;
}

const DATES = ['releaseDate', 'inCinemas', 'digitalRelease', 'physicalRelease'] as const;
const day = (v: unknown): string => (typeof v === 'string' ? v.slice(0, 10) : '');
const str = (v: unknown): string => (typeof v === 'string' ? v : '');
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const list = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []);
const names = (v: unknown): string[] => (Array.isArray(v) ? v.map((x) => str((x as { name?: unknown })?.name)).filter(Boolean) : []);

const f = (key: string, type: FieldType, o: Partial<FieldSpec> = {}): FieldSpec => ({ key, type, ...o });

const MEDIA_FIELDS: Record<string, FieldSpec[]> = {
  movie: [
    f('title', 'text', { required: true }),
    f('originalTitle', 'text'),
    f('year', 'number', { half: true }),
    f('runtime', 'number', { half: true }),
    f('releaseDates', 'dates'),
    f('rating', 'number', { half: true }),
    f('genres', 'chips'),
    f('alternativeTitles', 'chips'),
    f('overview', 'area'),
    f('credits', 'credits'),
  ],
  series: [
    f('title', 'text', { required: true }),
    f('originalTitle', 'text'),
    f('year', 'number', { half: true }),
    f('status', 'select', { half: true, options: ['tba', 'announced', 'continuing', 'ended', 'released', 'deleted'] }),
    f('rating', 'number', { half: true }),
    f('runtime', 'number', { half: true }),
    f('genres', 'chips'),
    f('alternativeTitles', 'chips'),
    f('overview', 'area'),
    f('credits', 'credits'),
  ],
  album: [f('title', 'text', { required: true }), f('year', 'number', { half: true }), f('genres', 'chips'), f('overview', 'area')],
  book: [
    f('title', 'text', { required: true }),
    f('subtitle', 'text'),
    f('authors', 'chips'),
    f('year', 'number', { half: true }),
    f('rating', 'number', { half: true }),
    f('genres', 'chips'),
    f('overview', 'area'),
  ],
  comic: [
    f('title', 'text', { required: true }),
    f('details', 'number', { half: true, label: 'volume', toWire: (v) => ({ volume: v }) }),
    f('year', 'number', { half: true, label: 'start_year' }),
    f('publisher', 'text'),
    f('overview', 'area'),
  ],
};

function readMedia(e: Record<string, unknown>): Record<string, FieldValue> {
  const m = e as unknown as Media;
  const comic = asComicMedia(m)?.comic;
  const book = asBookMedia(m)?.book;
  return {
    title: str(m.title),
    originalTitle: str(m.originalTitle),
    year: comic ? comic.startYear : num(m.year),
    runtime: num(m.runtime),
    releaseDates: Object.fromEntries(DATES.map((k) => [k, day((m as unknown as Record<string, unknown>)[k])])),
    rating: num(m.rating),
    status: str(m.status),
    genres: list(m.genres),
    alternativeTitles: list((e as { alternativeTitles?: unknown }).alternativeTitles),
    overview: str(m.overview),
    subtitle: str(book?.subtitle),
    authors: names(book?.authors),
    publisher: str(comic?.publisher),
    details: comic ? comic.volume : null,
    credits: [],
  };
}

export function mediaSection(media: Media): SectionSpec {
  return {
    id: 'media',
    level: 'media',
    entityId: media.id,
    fields: MEDIA_FIELDS[media.type] ?? MEDIA_FIELDS['movie'],
    read: readMedia,
  };
}

export function seasonSection(season: Pick<Season, 'id'>): SectionSpec {
  return {
    id: 'season',
    level: 'item-groups',
    entityId: season.id,
    fields: [f('airDate', 'date', { half: true }), f('overview', 'area')],
    read: (e) => ({ airDate: day(e['airDate']), overview: str(e['overview']) }),
  };
}

export function episodeSection(ep: Pick<Episode, 'id'>): SectionSpec {
  return {
    id: 'episode',
    level: 'items',
    entityId: ep.id,
    fields: [f('title', 'text'), f('airDate', 'date', { half: true }), f('runtime', 'number', { half: true }), f('overview', 'area')],
    read: (e) => ({ title: str(e['title']), airDate: day(e['airDate']), runtime: num(e['runtime']), overview: str(e['overview']) }),
  };
}

export function trackSection(t: Pick<Track, 'itemId'>): SectionSpec {
  return {
    id: 'track',
    level: 'items',
    entityId: t.itemId,
    fields: [
      f('title', 'text', { required: true }),
      f('artists', 'chips'),
      f('trackNumber', 'number', { half: true }),
      f('discNumber', 'number', { half: true }),
    ],
    read: (e) => ({ title: str(e['title']), artists: names(e['artists']), trackNumber: num(e['trackNumber']), discNumber: num(e['discNumber']) }),
  };
}

export const ISSUE_KINDS = ['issue', 'annual', 'special'];

export function issueSection(i: Pick<ComicIssue, 'itemId'>): SectionSpec {
  return {
    id: 'issue',
    level: 'items',
    entityId: i.itemId,
    fields: [
      f('label', 'text', { half: true, required: true, label: 'number' }),
      f('sort', 'number', { half: true, required: true }),
      f('kind', 'select', { half: true, options: ISSUE_KINDS, required: true }),
      f('airDate', 'date', { half: true }),
      f('title', 'text'),
      f('overview', 'area'),
    ],
    read: (e) => ({
      label: str(e['label'] ?? e['number']),
      sort: num(e['sort']),
      kind: str(e['kind']),
      airDate: day(e['airDate'] ?? e['releaseDate']),
      title: str(e['title']),
      overview: str(e['overview']),
    }),
  };
}

export function personSection(p: Pick<Person, 'id'>): SectionSpec {
  return {
    id: 'person',
    level: 'persons',
    entityId: p.id,
    fields: [f('name', 'text', { required: true }), f('sortName', 'text'), f('biography', 'area')],
    read: (e) => ({ name: str(e['name']), sortName: str(e['sortName']), biography: str(e['biography']) }),
  };
}

export function editionSection(ed: BookEdition): SectionSpec {
  return {
    id: `edition-${ed.id}`,
    titleKey: `metadata_editor.edition.${ed.family}`,
    level: 'editions',
    entityId: ed.id,
    fields: [
      f('language', 'text', { half: true }),
      f('format', 'text', { half: true }),
      f('publisher', 'text', { half: true }),
      f('pageCount', 'number', { half: true }),
      f('narrators', 'chips'),
    ],
    read: (e) => ({
      language: str(e['language']),
      format: str(e['format']),
      publisher: str(e['publisher']),
      pageCount: num(e['pageCount']),
      narrators: names(e['narrators']),
    }),
  };
}

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

function toWire(field: FieldSpec, v: FieldValue): unknown {
  if (field.toWire) return field.toWire(v);
  if (field.type === 'credits') {
    return (v as CreditEntry[]).map((c) =>
      c.role === 'cast'
        ? { personId: c.personId, role: 'cast', character: c.character.trim() || null }
        : { personId: c.personId, role: 'crew', job: c.job, department: c.department },
    );
  }
  if (field.type === 'dates') return Object.fromEntries(Object.entries(v as Record<string, string>).map(([k, d]) => [k, d || null]));
  if (typeof v === 'string' && !field.required) return v.trim() || null;
  return typeof v === 'string' ? v.trim() : v;
}

/** The edit state of one level: what is typed, what is locked, and the `PATCH` body that follows. */
export class EditSection {
  readonly base = signal<Record<string, FieldValue>>({});
  readonly values = signal<Record<string, FieldValue>>({});
  readonly sources = signal<FieldSources>({});
  /** False while the locks of the level cannot be read: only an edit's answer tells them. */
  readonly known = signal(false);
  /** Fields the user locked with the button, without editing them. */
  private readonly pinned = signal<ReadonlySet<string>>(new Set());
  /** Fields the user freed: the next refresh fills them again. */
  private readonly freed = signal<ReadonlySet<string>>(new Set());

  readonly dirty = computed(() => this.spec.fields.filter((fl) => !fl.readonly && !same(this.values()[fl.key], this.base()[fl.key])).map((fl) => fl.key));
  readonly lockedCount = computed(() => this.spec.fields.filter((fl) => this.isLocked(fl.key)).length);
  readonly changed = computed(() => this.dirty().length > 0 || this.pinned().size > 0 || this.freed().size > 0);

  constructor(readonly spec: SectionSpec, entity: Record<string, unknown>, sources?: FieldSources) {
    this.apply(entity, sources);
  }

  /** A value the entity does not carry (the credits come from their own routes): the base the edits are compared with. */
  seed(key: string, value: FieldValue): void {
    this.base.update((b) => ({ ...b, [key]: value }));
    this.values.update((v) => ({ ...v, [key]: value }));
  }

  /** Takes the server's answer as the new state. */
  apply(entity: Record<string, unknown>, sources: FieldSources | undefined): void {
    const read = this.spec.read(entity);
    if ('credits' in read) read['credits'] = this.values()['credits'] ?? [];
    this.base.set(read);
    this.values.set({ ...read });
    this.sources.set(sources ?? {});
    if (sources) this.known.set(true);
    this.pinned.set(new Set());
    this.freed.set(new Set());
  }

  isLocked(key: string): boolean {
    if (this.freed().has(key)) return false;
    return !!this.sources()[key]?.locked || this.pinned().has(key) || this.dirty().includes(key);
  }

  /** Provider shown as the field's source: null for the file or a hand edit. */
  provider(key: string): string | null {
    return this.sources()[key]?.provider ?? null;
  }

  edit(key: string, value: FieldValue): void {
    this.values.update((v) => ({ ...v, [key]: value }));
    this.free(key, false);
  }

  /** Lock a free field as it is, or free a locked one and take back the stored value. */
  toggle(key: string): void {
    if (this.isLocked(key)) {
      this.values.update((v) => ({ ...v, [key]: this.base()[key] }));
      this.pinned.update((s) => without(s, key));
      this.free(key, true);
    } else {
      this.free(key, false);
      this.pinned.update((s) => new Set(s).add(key));
    }
  }

  /** Frees every lock of the level; while the locks are unknown (no read route), every field. */
  resetAll(): void {
    this.values.set({ ...this.base() });
    this.pinned.set(new Set());
    const known = this.known();
    this.freed.set(new Set(this.spec.fields.filter((fl) => !fl.readonly && (!known || this.sources()[fl.key]?.locked)).map((fl) => fl.key)));
  }

  /** What `Save` sends; null when nothing changed. Edited and pinned fields lock, freed ones unlock. */
  body(): EditBody | null {
    const keys = new Set([...this.dirty(), ...this.pinned()]);
    const set: Record<string, unknown> = {};
    for (const fl of this.spec.fields) if (keys.has(fl.key)) set[fl.key] = toWire(fl, this.values()[fl.key]);
    const known = this.known();
    const unlock = [...this.freed()].filter((k) => !keys.has(k) && (!known || this.sources()[k]?.locked));
    const body: EditBody = {};
    if (Object.keys(set).length) body.set = set;
    if (unlock.length) body.unlock = unlock;
    return body.set || body.unlock ? body : null;
  }

  private free(key: string, on: boolean): void {
    this.freed.update((s) => (on ? new Set(s).add(key) : without(s, key)));
  }
}

function without(s: ReadonlySet<string>, key: string): ReadonlySet<string> {
  const n = new Set(s);
  n.delete(key);
  return n;
}
