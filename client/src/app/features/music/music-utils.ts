import { type Signal, computed, signal } from '@angular/core';
import type { TranslateService } from '@ngx-translate/core';
import { translatePlural } from '../../core/pipes/translate-plural.pipe';
import type { MusicTrackRequest } from '../../core/services/audio-player/music-queue';
import { weightedProgress } from '../../core/services/karaoke/karaoke-prep';
import type { CardAction } from '../../core/services/card-actions.service';
import type { ArtistAlbum, Track, TrackArtist, TrackRow, TrackWork } from '../../core/services/api/music.models';

/** `m:ss`, or `h:mm:ss` from an hour up. */
export function formatDuration(seconds: number | null | undefined): string {
  if (seconds == null) return '';
  const s = Math.round(seconds);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`;
}

/** `1 h 28` from an hour up, else `42 min`. */
export function formatHoursMinutes(seconds: number): string {
  const m = Math.round(seconds / 60);
  return m >= 60 ? `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, '0')}` : `${m} min`;
}

/** The credited names with their join phrases ("A & B"); a missing phrase between two names is a comma. */
export function artistLine(artists: Pick<TrackArtist, 'name' | 'creditedName' | 'joinPhrase'>[]): string {
  return artists
    .map((a, i) => (a.creditedName ?? a.name) + (i < artists.length - 1 ? (a.joinPhrase ?? ', ') : ''))
    .join('');
}

export interface Disc {
  discNumber: number;
  title: string | null;
  tracks: Track[];
}

/** Tracks of one edition by disc; the input is already ordered by disc and position. */
export function groupDiscs(tracks: Track[]): Disc[] {
  const discs: Disc[] = [];
  for (const t of tracks) {
    let d = discs.find((x) => x.discNumber === t.discNumber);
    if (!d) discs.push((d = { discNumber: t.discNumber, title: t.discTitle, tracks: [] }));
    d.tracks.push(t);
  }
  return discs;
}

export interface WorkSection {
  work: TrackWork | null;
  tracks: Track[];
}

/** Consecutive tracks sharing their first work go under it; the others stay alone. */
export function groupByWork(tracks: Track[]): WorkSection[] {
  const out: WorkSection[] = [];
  for (const t of tracks) {
    const work = [...t.works].sort((a, b) => a.position - b.position)[0] ?? null;
    const last = out[out.length - 1];
    if (last && last.work && work && last.work.workId === work.workId) last.tracks.push(t);
    else out.push({ work, tracks: [t] });
  }
  return out;
}

export interface AlbumFacts {
  mediaId: number;
  title: string;
  coverUrl: string | null;
  artists: string;
  albumGain: number | null;
  albumPeak: number | null;
}

export function toTrackRequest(t: Track, a: AlbumFacts): MusicTrackRequest {
  return {
    itemId: t.itemId,
    mediaId: a.mediaId,
    title: t.title,
    artists: t.artists.length ? artistLine(t.artists) : a.artists,
    albumTitle: a.title,
    coverUrl: a.coverUrl,
    durationSeconds: t.durationSeconds,
    gain: t.gain,
    peak: t.peak,
    albumGain: a.albumGain,
    albumPeak: a.albumPeak,
  };
}

/** A track of `GET /api/tracks`, which names its album: no album gain, so the track's own applies. */
export function trackRowRequest(t: TrackRow): MusicTrackRequest {
  return {
    itemId: t.itemId,
    mediaId: t.mediaId,
    title: t.title,
    artists: artistLine(t.artists),
    albumTitle: t.albumTitle,
    coverUrl: t.posterUrl,
    durationSeconds: t.durationSeconds,
    gain: t.gain,
    peak: t.peak,
    albumGain: null,
    albumPeak: null,
  };
}

/** The year and the release's own label ("2005 · Deluxe") under an album card. */
export function albumSubtitle(year: number | null | undefined, disambiguation: string | null | undefined): string | undefined {
  return [year, disambiguation].filter(Boolean).join(' · ') || undefined;
}

/** The card line of a release group: its version count replaces the label when it has several. */
export function releaseGroupSubtitle(
  translate: TranslateService,
  a: { year?: number | null; versions: number; disambiguation?: string | null },
): string | undefined {
  return albumSubtitle(a.year, a.versions > 1 ? translatePlural(translate, 'music.version_count', a.versions) : a.disambiguation);
}

export type DiscographyKind = 'albums' | 'singles' | 'compilations' | 'other';
export type DiscographyTab = 'all' | DiscographyKind;
export const DISCOGRAPHY_TABS: readonly DiscographyKind[] = ['albums', 'singles', 'compilations', 'other'];

/** Albums holds studio albums only: live, remix, soundtrack and the like go to `other`. */
export function discographyTab(a: Pick<ArtistAlbum, 'primaryType' | 'secondaryTypes'>): DiscographyKind {
  const secondary = a.secondaryTypes.map((s) => s.toLowerCase());
  if (secondary.includes('compilation')) return 'compilations';
  const p = a.primaryType?.toLowerCase();
  if (p === 'ep' || p === 'single') return 'singles';
  return p === 'album' && !secondary.length ? 'albums' : 'other';
}

/** One card per release group: the release holding most owned tracks stands for it. */
export function groupReleases<A extends ArtistAlbum>(albums: A[]): (A & { versions: number })[] {
  const groups = new Map<string, A & { versions: number }>();
  albums.forEach((a, i) => {
    const key = a.releaseGroupId ?? `solo:${i}`;
    const cur = groups.get(key);
    if (!cur) groups.set(key, { ...a, versions: 1 });
    else groups.set(key, { ...(a.ownedTrackCount > cur.ownedTrackCount ? a : cur), versions: cur.versions + 1 });
  });
  return [...groups.values()];
}

/** The albums by tab, owned and missing together: those holding a popular track first, in its order, then newest first. */
export function discographyTabs<A extends ArtistAlbum>(albums: A[], popular: { albumExternalId?: string | null }[] = []): Record<DiscographyTab, (A & { versions: number })[]> {
  const all = groupReleases(albums);
  const out: Record<DiscographyTab, (A & { versions: number })[]> = { all, albums: [], singles: [], compilations: [], other: [] };
  for (const a of all) out[discographyTab(a)].push(a);
  const rank = new Map<string, number>();
  popular.forEach((p, i) => p.albumExternalId && !rank.has(p.albumExternalId) && rank.set(p.albumExternalId, i));
  const rankOf = (a: A) => Math.min(rank.get(a.externalId ?? '') ?? Infinity, rank.get(a.releaseGroupId ?? '') ?? Infinity);
  // Infinity - Infinity is NaN, which falls through to the year like a tie.
  const order = (a: A & { versions: number }, b: A & { versions: number }) =>
    rankOf(a) - rankOf(b) || (b.year ?? 0) - (a.year ?? 0) || a.title.localeCompare(b.title);
  for (const k of ['all', ...DISCOGRAPHY_TABS] as const) out[k].sort(order);
  return out;
}

/** The discography's tab chips and the albums of the picked one: "all" first, only beside two kinds or more. */
export function discographyPicker<A>(tabs: () => Record<DiscographyTab, A[]>) {
  const filled = computed<DiscographyTab[]>(() => {
    const kinds = DISCOGRAPHY_TABS.filter((t) => tabs()[t].length);
    return kinds.length > 1 ? ['all', ...kinds] : kinds;
  });
  const picked = signal<DiscographyTab | null>(null);
  const tab = computed(() => {
    const p = picked();
    return p && filled().includes(p) ? p : (filled()[0] ?? null);
  });
  return { filled, tab, shown: computed(() => (tab() ? tabs()[tab()!] : [])), pick: (t: DiscographyTab | null) => picked.set(t) };
}

/** What the tab chips read and write of a picker. */
export interface DiscographyChips {
  filled: Signal<DiscographyTab[]>;
  tab: Signal<DiscographyTab | null>;
  pick: (t: DiscographyTab) => void;
}

/** The release's own label as a chip, only when the group has several releases to tell apart. */
export function versionChip(disambiguation: string | null | undefined, versions: number): string | null {
  return versions > 1 ? (disambiguation ?? null) : null;
}

/** Tracks the release lists, then the files the ingest could not pair with any of its tracks. */
export function splitOrphans(tracks: Track[]): { listed: Track[]; orphans: Track[] } {
  return { listed: tracks.filter((t) => !t.orphaned), orphans: tracks.filter((t) => t.orphaned) };
}

/** What a track row draws beside its acquisition status: owned (with the karaoke prep), wanted, or unwanted and dimmed. */
export interface TrackRowState {
  kind: 'owned' | 'wanted' | 'unwanted';
  /** Owned: the karaoke prep ring (`progress` null when unknown), or `ready` once the track can be sung. */
  karaoke?: { progress: number | null } | { ready: true };
}

/** Merges the track, its request and its karaoke prep into the one state the row draws. */
export function trackRowStates(
  tracks: Track[],
  o: { requested: (t: Track) => boolean; karaoke: (t: Track) => Track['karaoke'] },
): Map<number, TrackRowState> {
  const out = new Map<number, TrackRowState>();
  for (const t of tracks) {
    const k = o.karaoke(t);
    let s: TrackRowState;
    if (t.hasFile) s = { kind: 'owned', ...(k ? { karaoke: k.state === 'ready' ? { ready: true as const } : { progress: k.stage && k.progress != null ? weightedProgress(k.stage, k.progress) : null } } : {}) };
    else s = { kind: t.monitored || o.requested(t) ? 'wanted' : 'unwanted' };
    out.set(t.itemId, s);
  }
  return out;
}

/** Scrolls the row tagged `data-track-id` into view and tints it for two seconds; false when it is not rendered. */
export function flashTrack(root: HTMLElement, id: string): boolean {
  const el = [...root.querySelectorAll<HTMLElement>('[data-track-id]')].find((e) => e.dataset['trackId'] === id);
  if (!el) return false;
  el.scrollIntoView({ block: 'center' });
  el.classList.add('bg-primary/20');
  setTimeout(() => el.classList.remove('bg-primary/20'), 2000);
  return true;
}

export function trackAction(labelKey: string, icon: string, run: () => void, disabled = false): CardAction {
  return { labelKey, icon, run, disabled, section: 'track' };
}

/** The queue and playlist rows every track menu opens with. */
export function trackMenuRows(
  t: { hasFile: boolean },
  h: { canPlayNext: boolean; enqueue: (where: 'next' | 'last') => void; addToPlaylist: () => void },
): CardAction[] {
  return [
    ...(h.canPlayNext ? [trackAction('music.play_next', 'list-start', () => h.enqueue('next'), !t.hasFile)] : []),
    trackAction('music.add_to_queue', 'list-end', () => h.enqueue('last'), !t.hasFile),
    trackAction('playlists.add_to_playlist_title', 'list-plus', h.addToPlaylist, !t.hasFile),
  ];
}
