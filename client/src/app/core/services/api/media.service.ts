import type { SeriesRef } from './books.models';
import type { FieldSources } from './metadata-edit.models';
import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext, HttpParams } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import type { Family } from '../../enums/family.enum';
import { MediaType } from '../../enums/media-type.enum';
import { CacheRead, cacheHeaders, knownBodyNow } from '../../interceptors/cache.interceptor';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { abortable } from '../../utils/abortable';
import { saveFile } from '../../plugins/save-file.plugin';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import type { UnitAcquisition } from './acquisition.model';
import type { CardAcquisition } from '../../acquisition/acquisition-view';

export interface QualityProfileBrief {
  id: number;
  name: string;
  cutoff: number;
  upgradeAllowed: boolean;
  /** Absent on grid and recently-added items. */
  items?: {
    quality: { id: number; name: string; resolution: number; source: string };
    allowed: boolean;
    sortOrder: number;
  }[];
}

export interface AppQualityDef {
  id: number;
  name: string;
  resolution: number;
  source: string;
  rank: number;
}

export interface EdlImportResult {
  ranges: number;
  rejected: { line: number; reason: string }[];
}

export interface CompanionFile {
  name: string;
  relativePath: string;
  size: number;
  mtime: string;
  kind: 'subtitle' | 'edl' | 'nfo' | 'image' | 'other';
  scope: 'file' | 'folder';
  subtitle: { id: number | null; language: string; forced: boolean; hearingImpaired: boolean } | null;
  sharedWith: { fileId: number; name: string }[];
  hasPair: boolean;
}

export interface Episode {
  id: number;
  fieldSources?: FieldSources;
  episodeNumber: number;
  /** Last episode number for multi-episode files (S07E25-E26 → 26). null/absent = single. */
  endEpisodeNumber?: number | null;
  title: string | null;
  overview: string | null;
  airDate: string | null;
  monitored: boolean;
  /** Has its own file (playback / watched). "On disk" coverage incl. multi-
   *  episode files is derived client-side via media-detail.utils. */
  hasFile: boolean;
  runtime?: number | null;
  stillUrl?: string | null;
  /** Set only while the episode is flagged for cleanup with a date. */
  deleteAt?: string | null;
  acquisition?: UnitAcquisition;
}

export interface Season {
  id: number;
  fieldSources?: FieldSources;
  seasonNumber: number;
  monitored: boolean;
  preferredProvider?: string | null;
  /** Season-specific poster (TMDB/TVDB); null → fall back to series poster. */
  posterUrl: string | null;
  /** Season synopsis; null on providers that don't carry one (TVDB). */
  overview?: string | null;
  /** First air date. May be a bare year: that's what TVDB reports. */
  airDate?: string | null;
  /** Set only while the season is flagged for cleanup with a date. */
  deleteAt?: string | null;
  acquisition?: UnitAcquisition;
  episodes: Episode[];
}

/** A source the detail credits: a plugin with its link, or an unofficial one. */
export interface MediaProvider {
  provider: string;
  name: string;
  url: string | null;
  unofficial?: boolean;
}

export type SeriesMonitoring = 'none' | 'partial' | 'all';

/** The series flags a season write answers with, so the page never derives them. */
export interface SeasonWriteResult extends Season {
  media?: Pick<Media, 'monitored' | 'monitoring' | 'monitorNewSeasons'>;
}

export interface Media {
  id: number;
  /** Albums in a music search: the tracks, and those with a file. */
  trackCount?: number | null;
  ownedTrackCount?: number | null;
  /** The media's own collection, on a movie or series detail (`SERVER_SINCE.collections`). */
  collection?: SeriesRef | null;
  title: string;
  originalTitle: string;
  year: number;
  type: MediaType;
  tmdbId: number | null;
  overview: string;
  status: string;
  monitored: boolean;
  /** Series only, derived from the seasons; absent from an older server, then `monitored` decides. */
  monitoring?: SeriesMonitoring;
  /** Series only: whether a new season starts monitored; absent or null hides the switch. */
  monitorNewSeasons?: boolean | null;
  path?: string | null;
  /** On-disk folder name under the library root; empty for a movie file that sits directly at the root. */
  folderName?: string;
  libraryId?: number | null;
  /** `path` is the library folder root; managers only. */
  library?: { id: number; name: string; path?: string | null } | null;
  posterUrl: string | null;
  fanartUrl: string | null;
  /** Transparent PNG clearlogo (title treatment), or null. */
  logoUrl: string | null;
  /** Extra fanarts kept locally (variants `fanart-1`..`fanart-N`).
   *  Mixed with {@link fanartUrl} for the randomised page background. */
  additionalFanartUrls: string[];
  rating: number;
  /** The country rating text, e.g. "PG-13". */
  contentRating?: string | null;
  ageRating?: number | null;
  genres?: string[];
  runtime: number;
  releaseDate?: string | null;
  inCinemas?: string | null;
  digitalRelease?: string | null;
  physicalRelease?: string | null;
  seasons?: Season[];
  /** Set on the grid view, where `files` is cut to the first file. */
  fileCount?: number;
  /** `streamInfo` is absent on the grid view and recently-added. */
  files?: { id: number; quality: string; relativePath: string; size: number; createdAt?: string; episodeId?: number | null; streamInfo?: MediaFileInfo | null }[];
  qualityProfile?: QualityProfileBrief | null;
  languageProfile?: { id: number; name: string } | null;
  minimumAvailability?: 'announced' | 'inCinemas' | 'released';
  sizeOnDisk?: number;
  episodeStats?: { totalEpisodes: number; downloadedEpisodes: number; missingMonitored?: number };
  /** Fully watched (movie completed / series all episodes watched), per user. */
  watched?: boolean;
  /** The sources to credit, on the detail only (`GET /api/media/:id`). */
  providers?: MediaProvider[];
  /** Which provider wrote each field, `null` for one edited by hand; on the detail only. */
  fieldSources?: FieldSources;
  /** Resume progress 0-100 (movies only; 0 for series). */
  progressPercent?: number;
  preferredProvider?: string | null;
  /** Plugin namespaces only; absent when the media holds none. */
  externalIds?: { provider: string; value: string }[];
  imdbId?: string | null;
  tvdbId?: number | null;
  metadata?: MediaMetadataBrief | null;
  /** Set only while the media is flagged for cleanup with a date. */
  deleteAt?: string | null;
  /** Latest search and transfer: of the title on the detail, over all its units on a list item. */
  acquisition?: UnitAcquisition;
  /** Null until the first metadata pass; absent from a server before `SERVER_SINCE.bookSeries`. */
  metadataRefreshedAt?: string | null;
}

export type CutoffState =
  | 'unmonitored'
  | 'no-profile'
  | 'missing'
  | 'below'
  | 'met';

export interface TrackingItemState {
  monitored: boolean;
  state: CutoffState;
  currentQuality?: string;
  targetQuality?: string;
}

export interface TrackingEpisode extends TrackingItemState {
  episodeId: number;
  seasonNumber: number;
  episodeNumber: number;
  endEpisodeNumber: number | null;
  title: string | null;
}

export interface TrackingStatus {
  type: MediaType;
  hasProfile: boolean;
  movie?: TrackingItemState;
  seasons?: { seasonNumber: number; episodes: TrackingEpisode[] }[];
}

/** Extended TMDB fields rendered in the media-detail info panel. */
export interface MediaMetadataBrief {
  budget: number | null;
  revenue: number | null;
  tagline: string | null;
  originalLanguage: string | null;
  productionCountries: string[] | null;
  productionCompanies: string[] | null;
  videos?: { key: string; site: string; type: string; name: string }[] | null;
}

export interface MediaCastEntry {
  id: number;
  character: string;
  order: number;
  person: { id: number; name: string; avatarUrl: string | null };
}

/** Movie from the same library, related to the one being viewed. */
export interface RelatedMedia extends Partial<Omit<CardAcquisition, 'id'>> {
  id: number;
  title: string;
  year: number;
  posterUrl: string | null;
  /** The landscape half of the poster morph onto the detail page's hero. */
  fanartUrl: string | null;
  rating: number | null;
  genres: string[];
  hasFile: boolean;
}

/** TMDB collection the viewed movie belongs to, minus the movie itself. */
export interface MediaCollection {
  /** The TMDB value, or null for a collection of another provider. */
  id: number | null;
  /** The collection's own id, from `SERVER_SINCE.collections`. */
  collectionId?: number;
  name: string;
  items: RelatedMedia[];
}

export interface MediaCrewEntry {
  id: number;
  job: string;
  department: string;
  person: { id: number; name: string; avatarUrl: string | null };
}

export interface CalendarEntry {
  id: number;
  mediaId: number;
  title: string;
  type: MediaType;
  event: string;
  date: string;
  posterUrl: string | null;
  fanartUrl: string | null;
  status: string;
  year: number;
  seasonNumber?: number;
  episodeNumber?: number;
  episodeTitle?: string;
  hasFile?: boolean;
}

export interface MediaPage {
  data: Media[];
  total: number;
}

/** One Genres tab row: genre, media count, and up to 4 poster URLs for the mosaic. */
export interface GenreSummary {
  genre: string;
  count: number;
  posters: string[];
}

export interface CollectionSummary {
  id: number;
  name: string;
  count: number;
  posters: string[];
}

export type HdrFormat = 'hdr10' | 'hdr10plus' | 'hlg' | 'dv';

export interface FacetValue<T = string> {
  value: T;
  count: number;
}

/** What the library's advanced filters may offer; lists come sorted by count. */
export interface MediaFacets {
  countries: FacetValue[];
  originalLanguages: FacetValue[];
  studios: FacetValue[];
  keywords: FacetValue[];
  audioLanguages: FacetValue[];
  subtitleLanguages: FacetValue[];
  ageRatings: FacetValue<number>[];
  resolutions: FacetValue<number>[];
  hdrFormats: FacetValue<HdrFormat>[];
  year: { min: number; max: number } | null;
  runtime: { min: number; max: number } | null;
}

export interface SearchParams {
  q?: string;
  type?: MediaType | MediaType[];
  status?: string;
  monitored?: boolean;
  year?: number;
  genre?: string;
  /** Multi-genre filter matched by name; all must be present (AND). */
  genres?: string[];
  yearMin?: number;
  yearMax?: number;
  /** Minimum rating (compared against media.rating). */
  voteMin?: number;
  /** Filters by the collection's own id; sent as `collection` from `SERVER_SINCE.collections`, `collectionId` (TMDB value) before. */
  collectionId?: number;
  /** ISO 3166-1 alpha-2. */
  countries?: string[];
  /** ISO 639-1. */
  originalLanguages?: string[];
  studios?: string[];
  keywords?: string[];
  /** Any credit role. */
  personId?: number;
  runtimeMin?: number;
  runtimeMax?: number;
  /** Minimum age in years; unrated titles are excluded. */
  ageRatingMax?: number;
  resolutions?: number[];
  hdrFormats?: HdrFormat[];
  audioLanguages?: string[];
  subtitleLanguages?: string[];
  collection?: number;
  sortBy?: string;
  sortOrder?: 'ASC' | 'DESC';
  page?: number;
  limit?: number;
  missing?: boolean;
  cutoffUnmet?: boolean;
  unidentified?: boolean;
  letter?: string;
  excludeWatched?: boolean;
  onlyWatched?: boolean;
  libraryId?: number;
  requestedByMe?: boolean;
  /** `grid`: `files` keeps only the first file and `fileCount` carries the total. */
  view?: 'grid';
  /** `false`: the server skips the count and answers `total: null`, for a caller that never reads it. */
  withTotal?: false;
}

export interface VideoStreamInfo {
  streamIndex: number;
  codec: string;
  profile?: string;
  level?: number;
  width?: number;
  height?: number;
  displayAspectRatio?: string;
  pixelFormat?: string;
  frameRate?: string;
  bitRate?: number;
  bitDepth?: number;
  colorSpace?: string;
  colorTransfer?: string;
  colorPrimaries?: string;
  hdrFormat?: string;
  dvProfile?: number;
  dvBlSignalCompatId?: number;
}

export interface AudioStreamInfo {
  streamIndex: number;
  codec: string;
  language: string;
  /** BCP-47 tag with region/script (`pt-BR`), Matroska only; labels, never matching. */
  languageTag?: string;
  title?: string;
  channels?: number;
  channelLayout?: string;
  sampleRate?: number;
  bitRate?: number;
  isDefault?: boolean;
  /** Server-derived markers: dispositions, codec profile (`atmos`, `dtsX`), title fallback. */
  trackMarkers?: string[];
}

export interface SubtitleStreamInfo {
  streamIndex: number;
  codec: string;
  language: string;
  languageTag?: string;
  title?: string;
  forced: boolean;
  hearingImpaired: boolean;
  /** Server-derived markers: dispositions, title fallback. */
  trackMarkers?: string[];
}

export interface Chapter {
  startSeconds: number;
  endSeconds: number;
  title?: string;
}

export interface MediaFileInfo {
  video: VideoStreamInfo[];
  audio: AudioStreamInfo[];
  subtitles: SubtitleStreamInfo[];
  /** Overall container bitrate from ffprobe (bits/s). */
  formatBitRate?: number;
  durationSeconds?: number;
  chapters?: Chapter[];
  error?: string;
}

@Injectable({ providedIn: 'root' })
export class MediaService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  getCounts() {
    return firstValueFrom(this.http.get<{ movies: number; series: number }>('/api/media/counts'));
  }

  getCountsByLibrary() {
    return firstValueFrom(
      this.http.get<Record<number, number>>('/api/media/counts-by-library'),
    );
  }

  getGenres(libraryId?: number, opts: CacheRead = {}) {
    const reqOpts: { params?: { libraryId: string }; headers?: { [k: string]: string } } = {};
    if (libraryId) reqOpts.params = { libraryId: String(libraryId) };
    reqOpts.headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<GenreSummary[]>('/api/media/genres', reqOpts),
    );
  }

  facets(libraryId: number) {
    return firstValueFrom(this.http.get<MediaFacets>('/api/media/facets', { params: { libraryId } }));
  }

  /** From `SERVER_SINCE.collections` the collections of `kinds` by their own id; before, the TMDB ones. */
  async getCollections(libraryId?: number, opts: CacheRead = {}, kinds: ('movie' | 'series')[] = []) {
    if (kinds.length && (await this.serverVersion.supportsWhenKnown(SERVER_SINCE.collections))) {
      const rows = await firstValueFrom(
        this.http.get<CollectionSummary[]>('/api/collections', { params: { ...(libraryId && { libraryId }), kind: kinds.join(',') }, headers: cacheHeaders(opts) }),
      );
      // Same rows as the TMDB list: a collection with one title in the library is not browsed.
      return rows.filter((c) => c.count >= 2).sort((a, b) => a.name.localeCompare(b.name) || a.id - b.id);
    }
    const reqOpts: { params?: { libraryId: string }; headers?: { [k: string]: string } } = {};
    if (libraryId) reqOpts.params = { libraryId: String(libraryId) };
    reqOpts.headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<CollectionSummary[]>('/api/media/collections', reqOpts),
    );
  }

  /** Hand edit of a movie's or series' collection (books use `BooksApiService.putSeries`). */
  putCollection(id: number, body: { id?: number; name?: string; position: string | null }) {
    return firstValueFrom(this.http.put(`/api/media/${id}/collection`, body));
  }

  deleteCollection(id: number) {
    return firstValueFrom(this.http.delete(`/api/media/${id}/collection`));
  }

  resetCollection(id: number) {
    return firstValueFrom(this.http.post(`/api/media/${id}/collection/reset`, {}));
  }

  async getAll(params: SearchParams = {}, opts: CacheRead = {}, signal?: AbortSignal): Promise<MediaPage> {
    if (params.view && !(await this.serverVersion.supportsWhenKnown('5.2.0'))) params = { ...params, view: undefined };
    if (Array.isArray(params.type) && params.type.length > 1 && !(await this.serverVersion.supportsWhenKnown('6.1.0'))) params = { ...params, type: undefined };
    if (params.withTotal === false && !(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.listWithoutTotal))) params = { ...params, withTotal: undefined };
    if (params.collectionId !== undefined && (await this.serverVersion.supportsWhenKnown(SERVER_SINCE.collections))) params = { ...params, collectionId: undefined, collection: params.collectionId };
    let httpParams = new HttpParams();
    for (const [key, value] of Object.entries(params)) {
      if (value === undefined || value === null || value === '') continue;
      if (Array.isArray(value)) {
        for (const v of value) httpParams = httpParams.append(key, String(v));
        continue;
      }
      httpParams = httpParams.set(key, String(value));
    }
    const headers = cacheHeaders(opts);
    return abortable(
      this.http.get<MediaPage>('/api/media', headers ? { params: httpParams, headers } : { params: httpParams }),
      signal,
    );
  }

  /** `silent`: the caller reports a failure itself. */
  /** The media a touch's warm-up already brought in, for a page that must render it before its transition captures. */
  knownNow(id: number): Media | undefined {
    return knownBodyNow<Media>(`/api/media/${id}`);
  }

  getOne(id: number, opts: CacheRead & { silent?: boolean } = {}) {
    const headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<Media>(`/api/media/${id}`, {
        ...(headers && { headers }),
        context: new HttpContext().set(SKIP_ERROR_TOAST, !!opts.silent),
      }),
    );
  }

  /** The media (and episode) a file belongs to. */
  getFileOwner(fileId: number) {
    return firstValueFrom(
      this.http.get<{ mediaId: number; episodeId: number | null }>(`/api/media-files/${fileId}`, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  /** Home "Recently added" feed. `mode` picks the ranking basis (media
   *  add time / newest file / both); `libraryId` scopes to one library. */
  getRecentlyAdded(
    params: {
      libraryId?: number;
      limit?: number;
      mode?: 'media' | 'file' | 'both';
      excludeWatched?: boolean;
      requestedByMe?: boolean;
    } = {},
    opts: CacheRead = {},
  ) {
    let httpParams = new HttpParams();
    for (const [key, value] of Object.entries(params)) {
      if (value !== undefined && value !== null) {
        httpParams = httpParams.set(key, String(value));
      }
    }
    const headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<Media[]>(
        '/api/media/recently-added',
        headers ? { params: httpParams, headers } : { params: httpParams },
      ),
    );
  }

  async getLeavingSoon(opts: CacheRead = {}): Promise<Media[]> {
    if (!(await this.serverVersion.supportsWhenKnown('5.1.0'))) return [];
    const headers = cacheHeaders(opts);
    return firstValueFrom(this.http.get<Media[]>('/api/media/leaving-soon', headers ? { headers } : {}));
  }

  getTracking(id: number) {
    return firstValueFrom(
      this.http.get<TrackingStatus>(`/api/media/${id}/tracking`),
    );
  }

  getCast(id: number, opts: CacheRead = {}) {
    return firstValueFrom(this.http.get<MediaCastEntry[]>(`/api/media/${id}/cast`, { headers: cacheHeaders(opts) }));
  }

  getSimilar(id: number, opts: CacheRead = {}) {
    return firstValueFrom(
      this.http.get<RelatedMedia[]>(`/api/media/${id}/similar`, { headers: cacheHeaders(opts) }),
    );
  }

  getCollection(id: number, opts: CacheRead = {}) {
    return firstValueFrom(
      this.http.get<MediaCollection | null>(`/api/media/${id}/collection`, { headers: cacheHeaders(opts) }),
    );
  }

  getCrew(id: number, opts: CacheRead = {}) {
    return firstValueFrom(this.http.get<MediaCrewEntry[]>(`/api/media/${id}/crew`, { headers: cacheHeaders(opts) }));
  }

  getAppQualities(family: Family = 'video') {
    return firstValueFrom(
      this.http.get<AppQualityDef[]>('/api/media/qualities', { params: { family } }),
    );
  }

  create(data: Partial<Media>) {
    return firstValueFrom(this.http.post<Media>('/api/media', data));
  }

  update(id: number, data: Partial<Media>) {
    return firstValueFrom(this.http.put<Media>(`/api/media/${id}`, data));
  }

  delete(id: number) {
    return firstValueFrom(this.http.delete(`/api/media/${id}`));
  }

  deleteFile(mediaId: number, fileId: number, deleteOnDisk: boolean) {
    return firstValueFrom(
      this.http.delete<void>(`/api/media/${mediaId}/files/${fileId}`, {
        params: { deleteOnDisk: String(deleteOnDisk) },
      }),
    );
  }

  listCompanions(mediaId: number, fileId: number) {
    return firstValueFrom(
      this.http.get<CompanionFile[]>(`/api/media/${mediaId}/files/${fileId}/companions`),
    );
  }

  importEdl(mediaId: number, fileId: number, file: File, replace: boolean) {
    const form = new FormData();
    form.append('file', file, file.name);
    return firstValueFrom(
      this.http.post<EdlImportResult>(`/api/media/${mediaId}/files/${fileId}/companions/edl`, form, {
        params: replace ? { replace: 'true' } : {},
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  /** Fetched through HttpClient so cookie and Bearer auth both apply. */
  async downloadCompanion(mediaId: number, fileId: number, c: Pick<CompanionFile, 'name' | 'relativePath'>) {
    const blob = await firstValueFrom(
      this.http.get(`/api/media/${mediaId}/files/${fileId}/companions/download`, {
        params: { path: c.relativePath },
        responseType: 'blob',
      }),
    );
    await saveFile(blob, c.name);
  }

  deleteCompanion(mediaId: number, fileId: number, relativePath: string) {
    return firstValueFrom(
      this.http.delete<void>(`/api/media/${mediaId}/files/${fileId}/companions`, {
        params: { path: relativePath },
      }),
    );
  }

  /** Library without a folder: the server answers with the reason. */
  patchLibrary(id: number, libraryId: number) {
    return firstValueFrom(this.http.patch<Media>(`/api/media/${id}/library`, { libraryId }));
  }

  /** Detached on the server (202): files, sidecars and library follow; `media.move.completed` ends it. */
  moveToFolder(id: number, folderId: number) {
    return firstValueFrom(this.http.post<{ ok: true }>(`/api/media/${id}/move`, { folderId }));
  }

  patchProfiles(
    id: number,
    body: { qualityProfileId: number | null; languageProfileId: number | null },
  ) {
    return firstValueFrom(this.http.patch<Media>(`/api/media/${id}/profiles`, body));
  }

  /** `monitorNewSeasons` of a series overrides the policy `monitored` would otherwise set. */
  toggleMonitored(id: number, monitored: boolean, monitorNewSeasons?: boolean) {
    return firstValueFrom(this.http.put<Media>(`/api/media/${id}`, { monitored, monitorNewSeasons }));
  }

  getCalendar(start: string, end: string, monitoredOnly = false, requestedByMe = false, opts: CacheRead = {}) {
    const params: Record<string, string> = { start, end };
    if (monitoredOnly) params['monitoredOnly'] = 'true';
    if (requestedByMe) params['requestedByMe'] = 'true';
    const headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<CalendarEntry[]>('/api/media/calendar', headers ? { params, headers } : { params }),
    );
  }

  updateSeasonMonitored(seasonId: number, monitored: boolean) {
    return this.updateSeason(seasonId, { monitored });
  }

  updateSeason(
    seasonId: number,
    patch: { monitored?: boolean; preferredProvider?: string | null },
  ) {
    return firstValueFrom(
      this.http.patch<SeasonWriteResult>(`/api/media/seasons/${seasonId}`, patch),
    );
  }

  /** Album only: `null` item ids are every track. */
  updateItemsMonitored(id: number, itemIds: number[] | null, monitored: boolean) {
    return firstValueFrom(
      this.http.patch<{ monitored: boolean; monitoring: SeriesMonitoring }>(`/api/media/${id}/items/monitored`, { itemIds, monitored }),
    );
  }

  updateEpisodeMonitored(episodeId: number, monitored: boolean) {
    return firstValueFrom(
      this.http.patch<Episode>(`/api/media/episodes/${episodeId}`, { monitored }),
    );
  }

  bulkUpdate(body: { ids: number[]; qualityProfileId?: number; languageProfileId?: number; monitored?: boolean; libraryId?: number }) {
    return firstValueFrom(this.http.patch<{ updated: number }>('/api/media/bulk', body));
  }

  refreshMetadata(id: number) {
    return firstValueFrom(this.http.post<Media>(`/api/media/${id}/refresh`, {}));
  }

  /** Synchronous, unlike the refresh above: returns the re-identified media, and an id held by another title is a 409. */
  identify(
    id: number,
    target: {
      tmdbId?: number;
      tvdbId?: number;
      imdbId?: string;
      preferredProvider?: string;
      provider?: string;
      externalId?: string;
    },
  ) {
    return firstValueFrom(this.http.post<Media>(`/api/media/${id}/identify`, target));
  }

  refreshEpisodeMetadata(mediaId: number, episodeId: number) {
    return firstValueFrom(this.http.post<Media>(`/api/media/${mediaId}/episodes/${episodeId}/refresh`, {}));
  }

  /** `force` reads every file again, unchanged ones included. */
  rescanFiles(id: number, force = false) {
    const params: Record<string, string> = force ? { force: 'true' } : {};
    return firstValueFrom(this.http.post<{ ok: boolean }>(`/api/media/${id}/rescan`, {}, { params }));
  }

  analyzeMedia(
    id: number,
    opts: { sprites?: boolean; crop?: boolean; subtitleCache?: boolean },
  ) {
    return firstValueFrom(
      this.http.post<{ ok: boolean }>(`/api/media/${id}/analyze`, opts),
    );
  }

}
