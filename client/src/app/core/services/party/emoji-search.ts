import { normalizeText } from '../../utils/normalize-text';

export interface EmojiEntry {
  emoji: string;
  label: string;
  /** Normalized label and tags, what a query is matched against. */
  haystack: string;
}

export interface EmojiGroup {
  key: string;
  label: string;
  emojis: EmojiEntry[];
}

/** Entries whose label or tags contain every word of `query`; all of them for an empty query. */
export function searchEmojis(entries: readonly EmojiEntry[], query: string): EmojiEntry[] {
  const words = normalizeText(query).split(' ').filter(Boolean);
  return entries.filter((e) => words.every((w) => e.haystack.includes(w)));
}
