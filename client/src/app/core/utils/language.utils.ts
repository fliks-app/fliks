import { TranslateService } from '@ngx-translate/core';
import { SUBTITLE_LANGUAGE_CODES } from '../constants/subtitle-languages';
import { ISO_639_2_TO_1_FULL } from './iso-639-2';

/** Codes folded after the ISO 639-2 → 639-1 step: deprecated tags, macro-language forms, and `nb`/`nn` → `no`.
 *  Same table on the backend (`app-languages.ts`). */
const FOLDED_CODES: Readonly<Record<string, string>> = {
  iw: 'he', in: 'id', ji: 'yi', mo: 'ro', jw: 'jv', tw: 'ak',
  nb: 'no', nn: 'no',
  cmn: 'zh', arb: 'ar', twi: 'ak', scc: 'sr', scr: 'hr',
  // Media3 macro-language tags (`hbs-hrv`, `ms-ind`) carry the language in the 2nd subtag.
  'hbs-hrv': 'hr', 'hbs-srp': 'sr', 'hbs-bos': 'bs', 'ms-ind': 'id',
};

/** Canonical language tag: lowercase ISO 639-1 if any, else the 639-2/3 code; subtags dropped; `und` if empty. */
export function normalizeLangCode(
  code: string | undefined | null,
): string {
  const [primary, second] = (code ?? '').trim().toLowerCase().split(/[-_]/);
  if (!primary) return 'und';
  const macro = FOLDED_CODES[`${primary}-${second}`];
  if (macro) return macro;
  const iso1 = ISO_639_2_TO_1_FULL[primary] ?? primary;
  return FOLDED_CODES[iso1] ?? iso1;
}

/** A BCP-47 tag in comparable form (`pt_pt` → `pt-PT`), or '' when it names no variant past the language. */
export function normalizeLangTag(tag: string | undefined | null): string {
  const [primary, ...rest] = (tag ?? '').trim().split(/[-_]/);
  if (!primary || !rest.length) return '';
  const subtags = rest.map((t) => (t.length === 4 ? t[0].toUpperCase() + t.slice(1).toLowerCase() : t.toUpperCase()));
  return [primary.toLowerCase(), ...subtags].join('-');
}

export interface SubtitleTags {
  language: string | null;
  forced: boolean;
  hearingImpaired: boolean;
}

const FORCED_TOKENS = new Set(['forced', 'foreign']);
const HI_TOKENS = new Set(['hi', 'cc', 'sdh']);

/** Language and flags of a subtitle filename (`Movie.en.hi.srt`), parsed right to left like the backend `parseSubtitleFilename`:
 *  the leftmost part is the video name, a lone `hi` is Hindi, and the walk stops at the first unrecognised token. */
export function guessSubtitleTags(name: string, known: readonly string[] = SUBTITLE_LANGUAGE_CODES): SubtitleTags {
  const tags: SubtitleTags = { language: null, forced: false, hearingImpaired: false };
  let hiCandidate = false;
  for (const raw of name.split('.').slice(1, -1).reverse()) {
    const token = raw.toLowerCase();
    if (FORCED_TOKENS.has(token)) {
      tags.forced = true;
    } else if (HI_TOKENS.has(token)) {
      if (token === 'hi' && tags.language === null) {
        tags.language = 'hi';
        hiCandidate = true;
      } else {
        tags.hearingImpaired = true;
      }
    } else if (token === 'default' || token === 'ocr') {
      continue;
    } else {
      const code = normalizeLangCode(token);
      if (!known.includes(code)) break;
      tags.language = code;
      if (hiCandidate) {
        tags.hearingImpaired = true;
        hiCandidate = false;
      }
    }
  }
  return tags;
}

/** Resolves a language code to its translated name; falls back to the normalised code rather than printing a raw key. */
export function localizeLanguage(
  code: string | undefined | null,
  translate: TranslateService,
): string {
  const norm = normalizeLangCode(code);
  const key = `language.${norm}`;
  const t = translate.instant(key);
  if (typeof t === 'string' && t !== key) return t;
  // The platform calls `und` "Root".
  if (norm === 'und' || norm === 'xx') return norm;
  return nativeLanguageName(norm, uiLocale(translate)) ?? norm;
}

const displayNames = new Map<string, Intl.DisplayNames | null>();

/** The platform's name for a code of the given type, or null: no `Intl.DisplayNames`
 *  (Chromium < 81, i.e. the TV builds), an invalid code, or no name known for it. */
function displayName(type: 'language' | 'region' | 'script', code: string, locale: string): string | null {
  if (typeof Intl === 'undefined' || typeof Intl.DisplayNames !== 'function') return null;
  const key = `${type}:${locale}`;
  if (!displayNames.has(key)) {
    try {
      displayNames.set(key, new Intl.DisplayNames([locale], { type }));
    } catch {
      displayNames.set(key, null);
    }
  }
  try {
    const name = displayNames.get(key)?.of(code);
    return name && name !== code ? name : null;
  } catch {
    return null;
  }
}

function uiLocale(translate: TranslateService): string {
  return translate.currentLang() || translate.fallbackLang() || 'en';
}

/** The platform's own name for a code we have no translation for, in the UI locale; null when the runtime can't name it. */
function nativeLanguageName(code: string, locale: string): string | null {
  const name = displayName('language', code, locale);
  // Our own names are capitalised; several locales render theirs lowercase.
  return name && name.charAt(0).toLocaleUpperCase(locale) + name.slice(1);
}

/** Script and region subtags of a BCP-47 tag, null when its language isn't `code`'s. */
function tagSubtags(code: string | undefined | null, tag: string | undefined | null) {
  const m = /^[a-z]{2,3}(?:[-_]([a-z]{4}))?(?:[-_]([a-z]{2}|\d{3}))?(?:[-_]|$)/i.exec((tag ?? '').trim());
  if (!m || normalizeLangCode(tag) !== normalizeLangCode(code)) return null;
  const script = m[1] && m[1].charAt(0).toUpperCase() + m[1].slice(1).toLowerCase();
  return { script, region: m[2]?.toUpperCase() };
}

/** Script then region names of the tag in `locale`; empty when it has none or the runtime can't name them. */
function tagQualifiers(code: string | undefined | null, tag: string | undefined | null, locale: string): string[] {
  const sub = tagSubtags(code, tag);
  if (!sub) return [];
  return [
    sub.script && displayName('script', sub.script, locale),
    sub.region && displayName('region', sub.region, locale),
  ].filter((n): n is string => !!n);
}

/** The country name of an ISO 3166-1 code in the UI locale; any other value (a legacy name) comes back as is. */
export function localizeRegion(code: string, translate: TranslateService): string {
  return displayName('region', code, uiLocale(translate)) ?? code;
}

/** The language name with the region or script of a BCP-47 tag (`es-419` → `Espagnol (Amérique latine)`); plain {@link localizeLanguage} when none.
 *  Labels only: the canonical `language` stays what selection matches on. */
export function localizeLanguageTag(
  code: string | undefined | null,
  tag: string | undefined | null,
  translate: TranslateService,
): string {
  const base = localizeLanguage(code, translate);
  const qualifiers = tagQualifiers(code, tag, uiLocale(translate));
  return qualifiers.length ? `${base} (${qualifiers.join(', ')})` : base;
}

/** Lowercased words naming the tag's variant (region, script, dialect), in English and the UI language;
 *  empty when {@link localizeLanguageTag} shows nothing extra. */
export function languageTagWords(
  code: string | undefined | null,
  tag: string | undefined | null,
  translate: TranslateService,
): Set<string> {
  const words = new Set<string>();
  const ui = uiLocale(translate);
  if (!tagQualifiers(code, tag, ui).length) return words;
  for (const locale of new Set([ui, 'en'])) {
    const names = [...tagQualifiers(code, tag, locale), displayName('language', tag!.trim(), locale)];
    for (const n of names) n?.toLowerCase().split(/[^\p{L}\p{N}]+/u).forEach((w) => w && words.add(w));
  }
  return words;
}

/** Track lists ordered by displayed language name; unnamed codes (`und`, `xx`) go last, and the stable sort keeps source order. */
export function sortByLanguageName<T extends { language?: string }>(
  items: readonly T[],
  translate: TranslateService,
): T[] {
  const name = (i: T) => localizeLanguage(i.language, translate);
  const unnamed = (i: T) => {
    const norm = normalizeLangCode(i.language);
    return norm === 'und' || name(i) === norm ? 1 : 0;
  };
  return [...items].sort(
    (a, b) =>
      unnamed(a) - unnamed(b) ||
      (unnamed(a) ? 0 : name(a).localeCompare(name(b))),
  );
}
