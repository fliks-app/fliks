import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext, HttpParams } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { abortable } from '../../utils/abortable';
import type { Media } from './media.service';
import type { ArtistHit, RecordingHit, SearchHit } from './metadata.service';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import type { MusicTrackRequest } from '../audio-player/music-queue';
import { trackRowRequest } from '../../../features/music/music-utils';
import type { WantSpec } from './wants-api.service';
import type {
  AlbumCandidate,
  AlbumPreview,
  AlbumPreviewTrack,
  ArtistCard,
  ArtistDiscography,
  SimilarArtist,
  ComposerWork,
  Discography,
  MusicPersonRow,
  TrackRow,
  TracksQuery,
  WorkRecording,
} from './music.models';

export interface MusicSearchResult {
  library: { albums: Media[]; tracks: TrackRow[]; artists: MusicPersonRow[] };
  catalog: { albums: SearchHit[]; artists: ArtistHit[]; recordings: RecordingHit[] };
  provider: string | null;
  catalogFailed: boolean;
}

export interface ResolvedHit {
  provider: string;
  externalId: string;
  album?: { provider: string; externalId: string; title?: string };
  release?: { externalId: string; title: string } | null;
}

@Injectable({ providedIn: 'root' })
export class MusicApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  /** `after`: the last track of the previous title-sorted page, which a server without the cursor pages by `page`. */
  async tracks(q: TracksQuery & { after?: number } = {}, signal?: AbortSignal): Promise<TrackRow[]> {
    if (q.after !== undefined && !(await this.serverVersion.supportsWhenKnown('6.1.0'))) q = { ...q, after: undefined };
    let params = new HttpParams();
    for (const [k, v] of Object.entries(q)) if (v !== undefined && v !== false) params = params.set(k, String(v));
    return abortable(this.http.get<TrackRow[]>('/api/tracks', { params }), signal);
  }

  /** The tracks of a remote queue as the player takes them; ids the caller cannot read are left out. */
  async trackRequests(ids: readonly number[]): Promise<MusicTrackRequest[]> {
    if (!ids.length) return [];
    const rows = await this.tracks({ ids: ids.join(',') });
    return rows.map((t) => trackRowRequest(t));
  }

  people(role: 'artist' | 'composer', q: { libraryId?: number; q?: string; page?: number; limit?: number } = {}, signal?: AbortSignal): Promise<MusicPersonRow[]> {
    let params = new HttpParams().set('role', role);
    for (const [k, v] of Object.entries(q)) if (v !== undefined) params = params.set(k, String(v));
    return abortable(this.http.get<MusicPersonRow[]>('/api/persons', { params }), signal);
  }

  /** The music search; `library: false` asks the catalog alone. */
  search(q: string, opts: { limit: number; catalog: boolean; library?: boolean; kinds?: string }, signal?: AbortSignal): Promise<MusicSearchResult> {
    let params = new HttpParams().set('q', q).set('limit', opts.limit).set('catalog', opts.catalog ? 1 : 0);
    if (opts.library === false) params = params.set('library', 0);
    if (opts.kinds) params = params.set('kinds', opts.kinds);
    return abortable(this.http.get<MusicSearchResult>('/api/music/search', { params }), signal);
  }

  /** The same item in a namespace that serves its page; 404 when the catalog does not know it. */
  resolve(body: { kind: 'album' | 'artist' | 'recording'; provider: string; externalId: string; title: string; artist?: string; album?: { title: string; primaryType?: string | null } }): Promise<ResolvedHit> {
    return firstValueFrom(this.http.post<ResolvedHit>('/api/music/resolve', body, { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }));
  }

  /** The library person of an artist a provider found, created when new. */
  resolveArtist(body: { provider: string; externalId: string }): Promise<{ id: number }> {
    return firstValueFrom(this.http.post<{ id: number }>('/api/persons/resolve', body));
  }

  /** Adds the album of a provider recording with that one track wanted. */
  wantRecording(body: { provider: string; externalId: string; albumExternalId: string; libraryId?: number; folderId?: number; wants?: WantSpec[] }): Promise<{ mediaId: number; itemId: number | null }> {
    return firstValueFrom(this.http.post<{ mediaId: number; itemId: number | null }>('/api/music/want-recording', body));
  }

  discography(personId: number): Promise<Discography> {
    return firstValueFrom(this.http.get<Discography>(`/api/persons/${personId}/discography`));
  }

  composerWorks(personId: number): Promise<ComposerWork[]> {
    return firstValueFrom(this.http.get<ComposerWork[]>(`/api/composers/${personId}/works`));
  }

  workRecordings(workId: number): Promise<WorkRecording[]> {
    return firstValueFrom(this.http.get<WorkRecording[]>(`/api/works/${workId}/recordings`));
  }

  async recentlyPlayed(limit = 20): Promise<Media[]> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.recentlyPlayed))) return [];
    return firstValueFrom(this.http.get<Media[]>('/api/playback/recently-played', { params: { limit } }));
  }

  /** The add preview of an album: its hit, artists and the tracklist of the release it names (a group's main release). */
  albumPreview(provider: string, externalId: string): Promise<AlbumPreview> {
    return firstValueFrom(this.http.get<AlbumPreview>(`/api/metadata/${encodeURIComponent(provider)}/album/${encodeURIComponent(externalId)}`));
  }

  /** A provider's artist card: name, biography and the library person holding it, nothing written to the library. */
  async artistCard(provider: string, externalId: string): Promise<ArtistCard> {
    return firstValueFrom(this.http.get<ArtistCard>(await this.artistUrl(provider, externalId)));
  }

  /** The artist's albums and popular tracks; its failure is shown in place, so it raises no toast. */
  async artistDiscography(provider: string, externalId: string): Promise<ArtistDiscography> {
    const url = `${await this.artistUrl(provider, externalId)}/discography`;
    return firstValueFrom(this.http.get<ArtistDiscography>(url, { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }));
  }

  /** Artists close to a MusicBrainz artist; empty on a server without discovery, never a toast. */
  async similarArtists(mbid: string): Promise<SimilarArtist[]> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.similarArtists))) return [];
    const url = `${await this.artistUrl('musicbrainz', mbid)}/similar`;
    return firstValueFrom(this.http.get<SimilarArtist[]>(url, { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }));
  }

  private async artistUrl(provider: string, externalId: string): Promise<string> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.catalogPages))) throw new Error('catalog pages unsupported');
    return `/api/metadata/${encodeURIComponent(provider)}/artist/${encodeURIComponent(externalId)}`;
  }

  /** The tracklist of the release an album added to the library would be (the id names a release or its group). */
  albumTracks(provider: string, externalId: string, libraryId: number): Promise<AlbumPreviewTrack[]> {
    const params = { provider, externalId, libraryId };
    return firstValueFrom(this.http.get<AlbumPreviewTrack[]>('/api/music/albums/tracks', { params }));
  }

  /** Adds an identified album (a provider hit) to a library; only `monitoredRecordings` stay monitored when given. */
  importAlbum(body: { provider: string; externalId: string; libraryId?: number; folderId?: number; wants?: WantSpec[]; monitoredRecordings?: string[] }): Promise<Media> {
    return firstValueFrom(this.http.post<Media>('/api/media/import', { type: 'album', ...body }));
  }

  candidates(mediaId: number): Promise<AlbumCandidate[]> {
    return firstValueFrom(this.http.get<AlbumCandidate[]>(`/api/media/${mediaId}/music/candidates`));
  }

  identify(mediaId: number, c: Pick<AlbumCandidate, 'group'>): Promise<unknown> {
    return firstValueFrom(this.http.post(`/api/media/${mediaId}/identify`, { provider: 'musicbrainz', externalId: c.group }));
  }
}

/** Pairs each requested id with its row and its wire index: ids with no row are skipped, repeated ids keep their own place. */
export function alignTrackRows(ids: readonly number[], rows: readonly MusicTrackRequest[]): { row: MusicTrackRequest; wireIndex: number }[] {
  const out: { row: MusicTrackRequest; wireIndex: number }[] = [];
  let j = 0;
  ids.forEach((id, wireIndex) => {
    if (rows[j]?.itemId === id) out.push({ row: rows[j++], wireIndex });
  });
  return out;
}
