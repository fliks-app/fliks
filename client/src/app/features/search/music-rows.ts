import type { Media } from '../../core/services/api/media.service';
import type { ArtistHit, HitState, RecordingHit, SearchHit } from '../../core/services/api/metadata.service';
import type { MusicPersonRow, TrackRow } from '../../core/services/api/music.models';
import { normalizeText } from '../../core/utils/normalize-text';
import { artistLine } from '../music/music-utils';

/** What the glyph of a result says: `+` add, clock asked or searching, ring downloading, alert failed, check owned. */
export type RowState = 'add' | 'pending' | 'downloading' | 'failed' | 'owned';

/** Another user's in-flight add leaves nothing to ask, except a pending one an approved-at-once add absorbs. */
export function othersBlock(h: Pick<SearchHit, 'othersRequestStatus'>, auto: boolean): boolean {
  const s = h.othersRequestStatus;
  return s === 'approved' || s === 'processing' || (s === 'pending' && !auto);
}

export function rowState(h: { state?: HitState | null; requestStatus?: string | null }, othersBlocked = false): RowState {
  if (h.state === 'owned' || h.requestStatus === 'available') return 'owned';
  if (h.state === 'downloading') return 'downloading';
  if (h.state === 'wanted') return 'pending';
  switch (h.requestStatus) {
    case 'pending':
    case 'approved':
    case 'processing':
      return 'pending';
    case 'declined':
    case 'failed':
      return 'failed';
    default:
      return othersBlocked ? 'pending' : 'add';
  }
}

/** A provider hit whose provider cannot serve its page: an add needs the ids of the namespace that does. */
export const hitResolves = (i: MusicItem) => !!(i.recording ?? i.album ?? i.artist)?.resolve;

/** `hitResolves` for a hit opened: an album or track the library holds opens there instead. */
export const needsResolve = (i: MusicItem) => hitResolves(i) && (i.artist != null || i.mediaId == null);

/** The key of a provider hit's row: `r` recording, `a` album, `x` artist. */
export const hitItemKey = (prefix: 'r' | 'a' | 'x', h: { provider: string; externalId: string; origin?: string }) => `${prefix}:${h.origin ?? `${h.provider}:${h.externalId}`}`;

/** A row or a card of the music results: a library entry or a provider hit, with its state. */
export interface MusicItem {
  key: string;
  kind: 'track' | 'album' | 'artist';
  title: string;
  subtitle: string;
  cover: string | null;
  durationSeconds: number | null;
  state: RowState;
  /** The library album holding it, when it does. */
  mediaId: number | null;
  /** The library track, when it is one. */
  itemId: number | null;
  recording?: RecordingHit;
  album?: SearchHit;
  artist?: ArtistHit;
  personId?: number | null;
  /** The library album row, handed to its page so it paints at once. */
  media?: Media;
  /** An album the library holds: its tracks and how many have a file. */
  trackCount?: number | null;
  ownedTrackCount?: number | null;
}

/** The album counts of an item the library holds only partly, else null. */
export function partialOf(i: Pick<MusicItem, 'kind' | 'trackCount' | 'ownedTrackCount'>): { owned: number; total: number } | null {
  const [owned, total] = [i.ownedTrackCount ?? 0, i.trackCount ?? 0];
  return i.kind === 'album' && owned > 0 && owned < total ? { owned, total } : null;
}

/** The catalog album a row opens when the library holds none: a track opens its release, else its album. */
export function albumTarget(i: MusicItem): { provider: string; externalId: string } | null {
  const hit = i.recording?.album ?? i.album;
  return hit ? { provider: hit.provider, externalId: i.recording?.release?.externalId ?? hit.externalId } : null;
}

/** The words of a row's status, next to its glyph. */
export function statusText(i: MusicItem): { key: string; params?: { owned: number; total: number } } {
  const p = partialOf(i);
  if (p) return { key: 'search.state_partial', params: p };
  if (i.kind === 'artist') return { key: i.personId != null ? 'search.state_owned' : 'search.state_catalog' };
  return { key: i.state === 'add' ? 'search.state_add_short' : `search.state_${i.state}` };
}

/** What the library holds of a row, partial albums apart: they can still be completed. */
export const isHeld = (i: MusicItem): boolean => !partialOf(i) && (i.kind === 'artist' ? i.personId != null : i.state === 'owned');

/** The lowercase, accent-free, punctuation-free form two titles are compared in. */
export const normalizeTitle = (s: string): string => normalizeText(s.toLowerCase().replace(/[ßøæœłđðþ]/g, (c) => FOLDED[c]!));

/** What the server's `unaccent` spells for the letters NFD leaves whole. */
const FOLDED: Record<string, string> = { ß: 'ss', ø: 'o', æ: 'ae', œ: 'oe', ł: 'l', đ: 'd', ð: 'd', þ: 'th' };

/** The hit a query names exactly: an artist, else an album, else a track; the first of each kind. */
export function pickBest(query: string, m: MusicItems): MusicItem | null {
  const q = normalizeTitle(query);
  if (!q) return null;
  for (const rows of [m.artists, m.albums, m.tracks]) {
    const hit = rows.find((i) => normalizeTitle(i.title) === q);
    if (hit) return hit;
  }
  return null;
}

/** Every row but the one with `key`. */
export const withoutKey = (m: MusicItems, key: string | null): MusicItems =>
  key == null ? m : { tracks: m.tracks.filter((i) => i.key !== key), albums: m.albums.filter((i) => i.key !== key), artists: m.artists.filter((i) => i.key !== key) };

/** One list per kind: the library rows, then the catalog rows the library does not hold. */
export function mergeItems(library: MusicItems, catalog: MusicItems): MusicItems {
  const kind = (lib: MusicItem[], cat: MusicItem[], same: (l: MusicItem, c: MusicItem) => boolean, join: (l: MusicItem, c: MusicItem) => MusicItem) => {
    const used = new Set<MusicItem>();
    const rows = lib.map((l) => {
      const c = cat.find((x) => same(l, x));
      if (!c) return l;
      used.add(c);
      return join(l, c);
    });
    return [...rows, ...cat.filter((c) => !used.has(c) && !lib.some((l) => same(l, c)))];
  };
  const held = <K extends 'mediaId' | 'itemId' | 'personId'>(f: K) => (l: MusicItem, c: MusicItem) => l[f] != null && l[f] === c[f];
  return {
    tracks: kind(library.tracks, catalog.tracks, sameTrack, (l) => l),
    albums: kind(library.albums, catalog.albums, held('mediaId'), joinAlbum),
    artists: kind(library.artists, catalog.artists, held('personId'), (l) => l),
  };
}

/** A fully held album keeps its row; a partial or empty one takes the catalog hit's action and state. */
function joinAlbum(l: MusicItem, c: MusicItem): MusicItem {
  if (l.state === 'owned') return l;
  return { ...l, album: c.album, state: c.state === 'owned' ? l.state : c.state };
}

/** The same track: its library item, or its album and title when the library holds it without a file. */
const sameTrack = (l: MusicItem, c: MusicItem): boolean =>
  (l.itemId != null && l.itemId === c.itemId) || (l.mediaId != null && l.mediaId === c.mediaId && normalizeTitle(l.title) === normalizeTitle(c.title));

/** The rows still to add: whatever the library does not fully hold. */
export const toAddItems = (m: MusicItems): MusicItems => ({ tracks: m.tracks.filter((i) => !isHeld(i)), albums: m.albums.filter((i) => !isHeld(i)), artists: m.artists.filter((i) => !isHeld(i)) });

export const countItems = (m: MusicItems): number => m.tracks.length + m.albums.length + m.artists.length;

export interface MusicItems {
  tracks: MusicItem[];
  albums: MusicItem[];
  artists: MusicItem[];
}

const albumLine = (h: SearchHit) => [h.artists?.join(', '), h.year].filter(Boolean).join(' · ');

/** A partly held album is not owned: it offers the rest. */
const partialAsAdd = (state: RowState, c: Pick<MusicItem, 'kind' | 'trackCount' | 'ownedTrackCount'>): RowState => (state === 'owned' && partialOf(c) ? 'add' : state);

const albumCounts = (m: Media) => ({ trackCount: m.episodeStats?.totalEpisodes, ownedTrackCount: m.episodeStats?.downloadedEpisodes });

/** An album with no file yet is wanted when monitored, else to add. */
const libraryAlbumState = (m: Media): RowState => ((m.episodeStats?.downloadedEpisodes ?? 0) === 0 ? (m.monitored ? 'pending' : 'add') : partialAsAdd('owned', { kind: 'album', ...albumCounts(m) }));

/** What the library holds: every row is owned or, for a track without its file, wanted. */
export function libraryItems(s: { tracks: TrackRow[]; albums: Media[]; artists: MusicPersonRow[] }): MusicItems {
  return {
    tracks: s.tracks.map((t) => ({
      key: `t:${t.itemId}`, kind: 'track', title: t.title, subtitle: [artistLine(t.artists), t.albumTitle].filter(Boolean).join(' · '),
      cover: t.posterUrl, durationSeconds: t.durationSeconds, state: t.hasFile ? 'owned' : 'pending', mediaId: t.mediaId, itemId: t.itemId,
    })),
    albums: s.albums.map((m) => ({
      key: `m:${m.id}`, kind: 'album', title: m.title, subtitle: m.year ? String(m.year) : '', cover: m.posterUrl, durationSeconds: null,
      state: libraryAlbumState(m), mediaId: m.id, itemId: null, media: m, ...albumCounts(m),
    })),
    artists: s.artists.map((a) => ({
      key: `p:${a.id}`, kind: 'artist', title: a.name, subtitle: '', cover: a.avatarUrl ?? null, durationSeconds: null, state: 'owned', mediaId: null, itemId: null, personId: a.id,
    })),
  };
}

/** What the providers know, with the library's mark on the hits it holds. */
export function catalogItems(s: { recordings: RecordingHit[]; albums: SearchHit[]; artists: ArtistHit[]; autoAlbum?: boolean }): MusicItems {
  return {
    tracks: s.recordings.map((r) => ({
      key: hitItemKey('r', r), kind: 'track', title: r.title, subtitle: [r.artists.join(', '), r.album.title].filter(Boolean).join(' · '),
      cover: r.album.posterUrl, durationSeconds: r.durationMs ? r.durationMs / 1000 : null, state: rowState(r), mediaId: r.existingMediaId, itemId: r.trackId, recording: r,
    })),
    albums: s.albums.map((h) => ({
      key: hitItemKey('a', h), kind: 'album', title: h.title, subtitle: albumLine(h), cover: h.posterUrl, durationSeconds: null, state: partialAsAdd(rowState(h, othersBlock(h, !!s.autoAlbum)), { kind: 'album', ...h }), mediaId: h.existingMediaId, itemId: null, album: h,
      trackCount: h.trackCount, ownedTrackCount: h.ownedTrackCount,
    })),
    artists: s.artists.map((a) => ({
      key: hitItemKey('x', a), kind: 'artist', title: a.name, subtitle: a.disambiguation ?? '', cover: a.imageUrl ?? null, durationSeconds: null, state: 'owned', mediaId: null, itemId: null, personId: a.personId, artist: a,
    })),
  };
}
