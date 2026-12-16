import { ACCENT_PRESETS } from '../services/branding.service';

export interface LibraryAppearanceOption {
  value: string;
  label?: string;
  labelKey?: string;
}

export const LIBRARY_ICON_OPTIONS: readonly LibraryAppearanceOption[] = [
  { value: 'library', labelKey: 'settings.libraries.icons.library' },
  { value: 'film', labelKey: 'settings.libraries.icons.film' },
  { value: 'tv', label: 'TV' },
  { value: 'popcorn', labelKey: 'settings.libraries.icons.popcorn' },
  { value: 'clapperboard', labelKey: 'settings.libraries.icons.clapperboard' },
  { value: 'book', labelKey: 'settings.libraries.icons.book' },
  { value: 'book-open', labelKey: 'settings.libraries.icons.book_open' },
  { value: 'book-marked', labelKey: 'settings.libraries.icons.book_marked' },
  { value: 'library-big', labelKey: 'settings.libraries.icons.bookshelf' },
  { value: 'book-headphones', labelKey: 'settings.libraries.icons.audiobook' },
  { value: 'book-audio', labelKey: 'settings.libraries.icons.book_audio' },
  { value: 'headphones', labelKey: 'settings.libraries.icons.headphones' },
  { value: 'gamepad-2', labelKey: 'settings.libraries.icons.games' },
  { value: 'music', labelKey: 'settings.libraries.icons.music' },
  { value: 'disc-3', labelKey: 'settings.libraries.icons.disc' },
  { value: 'list-music', labelKey: 'settings.libraries.icons.playlist' },
  { value: 'guitar', labelKey: 'settings.libraries.icons.guitar' },
  { value: 'piano', labelKey: 'settings.libraries.icons.piano' },
  { value: 'heart', labelKey: 'settings.libraries.icons.heart' },
  { value: 'star', labelKey: 'settings.libraries.icons.star' },
  { value: 'globe', labelKey: 'settings.libraries.icons.globe' },
  { value: 'monitor', labelKey: 'settings.libraries.icons.monitor' },
  { value: 'users', labelKey: 'settings.libraries.icons.users' },
  { value: 'folder', labelKey: 'settings.libraries.icons.folder' },
  { value: 'swords', labelKey: 'settings.libraries.icons.swords' },
] as const;

/** CSS color for a library color: `primary` follows the server accent, else an accent preset. */
export function libraryColorVar(color: string | null | undefined): string {
  const c = color || 'primary';
  if (c === 'primary') return 'var(--color-primary)';
  return ACCENT_PRESETS.find((p) => p.id === c)?.color ?? c;
}

/** Route of a library page. */
export function libraryUrl(lib: { name: string }): string {
  return `/libraries/${encodeURIComponent(lib.name)}`;
}

/** Icon key for a library: explicit icon > default 'library'. */
export function libraryIcon(lib: { icon?: string | null }): string {
  return lib.icon || 'library';
}
