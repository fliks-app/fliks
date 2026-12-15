import type { Media } from '../../core/services/api/media.service';
import type { ArtistHit, HitState, RecordingHit, SearchHit } from '../../core/services/api/metadata.service';
import type { MusicPersonRow, TrackRow } from '../../core/services/api/music.models';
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
}

export interface MusicItems {
  tracks: MusicItem[];
  albums: MusicItem[];
  artists: MusicItem[];
}

const albumLine = (h: SearchHit) => [h.artists?.join(', '), h.year].filter(Boolean).join(' · ');

/** What the library holds: every row is owned or, for a track without its file, wanted. */
export function libraryItems(s: { tracks: TrackRow[]; albums: Media[]; artists: MusicPersonRow[] }): MusicItems {
  return {
    tracks: s.tracks.map((t) => ({
      key: `t:${t.itemId}`, kind: 'track', title: t.title, subtitle: [artistLine(t.artists), t.albumTitle].filter(Boolean).join(' · '),
      cover: t.posterUrl, durationSeconds: t.durationSeconds, state: t.hasFile ? 'owned' : 'pending', mediaId: t.mediaId, itemId: t.itemId,
    })),
    albums: s.albums.map((m) => ({
      key: `m:${m.id}`, kind: 'album', title: m.title, subtitle: m.year ? String(m.year) : '', cover: m.posterUrl, durationSeconds: null, state: 'owned', mediaId: m.id, itemId: null,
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
      key: hitItemKey('a', h), kind: 'album', title: h.title, subtitle: albumLine(h), cover: h.posterUrl, durationSeconds: null, state: rowState(h, othersBlock(h, !!s.autoAlbum)), mediaId: h.existingMediaId, itemId: null, album: h,
    })),
    artists: s.artists.map((a) => ({
      key: hitItemKey('x', a), kind: 'artist', title: a.name, subtitle: a.disambiguation ?? '', cover: a.imageUrl ?? null, durationSeconds: null, state: 'owned', mediaId: null, itemId: null, personId: a.personId, artist: a,
    })),
  };
}
