import type { HdrFormat, SearchParams } from '../../core/services/api/media.service';

export interface LibraryAdvancedFilters {
  countries: string[];
  originalLanguages: string[];
  studios: string[];
  keywords: string[];
  audioLanguages: string[];
  subtitleLanguages: string[];
  resolutions: number[];
  hdrFormats: HdrFormat[];
  person: { id: number; name: string } | null;
  yearMin: number | null;
  yearMax: number | null;
  runtimeMin: number | null;
  runtimeMax: number | null;
  ageRatingMax: number | null;
  voteMin: number | null;
}

export const EMPTY_ADVANCED_FILTERS: LibraryAdvancedFilters = {
  countries: [], originalLanguages: [], studios: [], keywords: [], audioLanguages: [], subtitleLanguages: [],
  resolutions: [], hdrFormats: [], person: null,
  yearMin: null, yearMax: null, runtimeMin: null, runtimeMax: null, ageRatingMax: null, voteMin: null,
};

const LIST_KEYS = ['countries', 'originalLanguages', 'studios', 'keywords', 'audioLanguages', 'subtitleLanguages', 'resolutions', 'hdrFormats'] as const;
const NUMBER_KEYS = ['yearMin', 'yearMax', 'runtimeMin', 'runtimeMax', 'ageRatingMax', 'voteMin'] as const;
const HDR_FORMATS = new Set(['hdr10', 'hdr10plus', 'hlg', 'dv']);
const RESOLUTIONS = new Set([480, 720, 1080, 2160]);
export const INT_KEYS = new Set<string>(['yearMin', 'yearMax', 'runtimeMin', 'runtimeMax', 'ageRatingMax']);
const INT4_MAX = 2_147_483_647;

/** An integer within int4, else null: what the API accepts for the integer filters. */
export function toInt4(n: number): number | null {
  const i = Math.trunc(n);
  return Number.isFinite(i) && Math.abs(i) <= INT4_MAX ? i : null;
}

const normalizers: Partial<Record<(typeof LIST_KEYS)[number], (items: string[]) => (string | number)[]>> = {
  resolutions: (items) => items.map(Number).filter((n) => RESOLUTIONS.has(n)),
  hdrFormats: (items) => items.filter((v) => HDR_FORMATS.has(v)),
  countries: (items) => items.filter((v) => /^[A-Za-z]{2}$/.test(v)).map((v) => v.toUpperCase()),
  originalLanguages: (items) => items.filter((v) => /^[A-Za-z]{2,3}$/.test(v)).map((v) => v.toLowerCase()),
  audioLanguages: (items) => items.filter((v) => /^[A-Za-z]{2,3}$/.test(v)).map((v) => v.toLowerCase()),
  subtitleLanguages: (items) => items.filter((v) => /^[A-Za-z]{2,3}$/.test(v)).map((v) => v.toLowerCase()),
};

// Studio and keyword names may hold a comma: items escape it so the list stays one comma-joined param.
const joinList = (items: readonly (string | number)[]) =>
  items.map((v) => String(v).replaceAll('%', '%25').replaceAll(',', '%2C')).join(',');
const splitList = (raw: string) =>
  raw.split(',').filter(Boolean).map((v) => v.replaceAll('%2C', ',').replaceAll('%25', '%'));

/** Filters out of URL or stored params: the keys are the API's own (plus `personName`), lists comma-joined. */
export function advancedFromParams(get: (key: string) => string | null | undefined): LibraryAdvancedFilters {
  const f: Record<string, unknown> = { ...EMPTY_ADVANCED_FILTERS };
  for (const k of LIST_KEYS) {
    const items = splitList(get(k) ?? '');
    f[k] = normalizers[k]?.(items) ?? items;
  }
  for (const k of NUMBER_KEYS) {
    const n = get(k) ? Number(get(k)) : NaN;
    f[k] = INT_KEYS.has(k) ? toInt4(n) : Number.isFinite(n) ? n : null;
  }
  const id = Number(get('personId'));
  f['person'] = id ? { id, name: get('personName') ?? '' } : null;
  return f as unknown as LibraryAdvancedFilters;
}

/** Inverse of {@link advancedFromParams}: only the engaged keys. */
export function advancedToParams(f: LibraryAdvancedFilters): Record<string, string> {
  const p: Record<string, string> = {};
  for (const k of LIST_KEYS) if (f[k].length) p[k] = joinList(f[k]);
  for (const k of NUMBER_KEYS) if (f[k] != null) p[k] = String(f[k]);
  if (f.person) Object.assign(p, { personId: String(f.person.id), personName: f.person.name });
  return p;
}

/** The list request fields of the filters. */
export function advancedToSearch(f: LibraryAdvancedFilters): SearchParams {
  const p: SearchParams = {};
  for (const k of LIST_KEYS) if (f[k].length) Object.assign(p, { [k]: f[k] });
  for (const k of NUMBER_KEYS) if (f[k] != null) p[k] = f[k];
  if (f.person) p.personId = f.person.id;
  return p;
}

/** Engaged filters, a range counting once. */
export function advancedCount(f: LibraryAdvancedFilters): number {
  const ranges = [f.yearMin != null || f.yearMax != null, f.runtimeMin != null || f.runtimeMax != null];
  const singles = [f.ageRatingMax != null, f.voteMin != null, f.person != null];
  return LIST_KEYS.filter((k) => f[k].length).length + [...ranges, ...singles].filter(Boolean).length;
}
