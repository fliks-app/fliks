import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { CacheRead, cacheHeaders, cachedBody } from '../../interceptors/cache.interceptor';
import type { MediaType } from '../../enums/media-type.enum';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

/** A folder a user can choose for new files. No path: only managers see those. */
export interface LibraryFolderChoice {
  id: number;
  name: string;
}

/** Lightweight library projection for non-admin users (sidebar, route resolution). */
export interface LibrarySummary {
  id: number;
  name: string;
  icon: string | null;
  color: string | null;
  mediaTypes: MediaType[];
  defaultQualityProfileId: number | null;
  defaultLanguageProfileId: number | null;
  /** In order, the first being the default one. */
  folders: LibraryFolderChoice[];
}

export interface LibraryDiskMetrics {
  freeSpace: number;
  totalSpace: number;
  accessible: boolean;
}

/** One root folder of a library; the first by `position` is where new files go. */
export interface LibraryFolder {
  id: number;
  path: string;
  position: number;
  disk: LibraryDiskMetrics;
  mediaCount: number;
  /** Bytes of the media files in this folder. */
  size: number;
}

export interface RemoveFolderResult {
  /** Media whose files were all in the folder: gone from Fliks. */
  removedMedia: number;
  /** Media with files elsewhere: only this folder's files were dropped. */
  unlinkedMedia: number;
}

export interface UpdateLibraryFolderBody {
  path?: string;
  /** Zero-based index in the folder list. */
  position?: number;
}

/** Which release groups and releases of a provider a library of albums wants. */
export interface MetadataProfile {
  primaryTypes: string[];
  secondaryTypes: string[];
  statuses: string[];
}

export const PRIMARY_TYPES = ['album', 'ep', 'single', 'broadcast', 'other'] as const;
export const SECONDARY_TYPES = [
  'compilation', 'soundtrack', 'spokenword', 'interview', 'audiobook', 'audio drama', 'live',
  'remix', 'dj-mix', 'mixtape/street', 'demo', 'field recording',
] as const;
export const RELEASE_STATUSES = [
  'official', 'promotion', 'bootleg', 'pseudo-release', 'withdrawn', 'expunged', 'cancelled', 'unknown',
] as const;
/** Primary types of each release preset; a preset wants no secondary type. */
export const RELEASE_PRESETS = {
  studio: ['album'],
  album_ep: ['album', 'ep'],
  album_ep_single: ['album', 'ep', 'single'],
} as const satisfies Record<string, readonly (typeof PRIMARY_TYPES)[number][]>;
export type ReleasePreset = keyof typeof RELEASE_PRESETS;

export const DEFAULT_METADATA_PROFILE: MetadataProfile = {
  primaryTypes: ['album', 'ep'],
  secondaryTypes: [],
  statuses: ['official'],
};

/** Per media kind, the providers read first, most preferred first; a kind absent follows the global order. */
export type ProviderOrder = Partial<Record<MediaType, string[]>>;

export type WatchMode = 'off' | 'auto' | 'notifications' | 'polling';

export interface Library {
  id: number;
  name: string;
  icon: string | null;
  color: string | null;
  mediaTypes: MediaType[];
  /** Absent from older servers. */
  providerOrder?: ProviderOrder;
  metadataLanguage: string | null;
  metadataRegion: string | null;
  defaultQualityProfileId: number | null;
  defaultLanguageProfileId: number | null;
  mergeM4b: boolean;
  mergeM4bReplace: boolean;
  optimizeProfileId: number | null;
  optimizeNewFiles: boolean;
  allowRename: boolean;
  watchMode: WatchMode;
  watchPollSeconds: number;
  watchSettleSeconds: number;
  watchUserId: number | null;
  /** Set for a library of albums: the stored profile, else the default. */
  metadataProfile?: MetadataProfile | null;
  /** First folder, kept for older clients: `folders` is the list. */
  path: string | null;
  label: string | null;
  disk: LibraryDiskMetrics | null;
  folders: LibraryFolder[];
  userIds: number[];
}

export interface CreateLibraryBody {
  name: string;
  icon?: string | null;
  color?: string | null;
  mediaTypes?: MediaType[];
  providerOrder?: ProviderOrder;
  metadataLanguage?: string | null;
  metadataRegion?: string | null;
  defaultQualityProfileId?: number | null;
  defaultLanguageProfileId?: number | null;
  mergeM4b?: boolean;
  mergeM4bReplace?: boolean;
  optimizeProfileId?: number | null;
  optimizeNewFiles?: boolean;
  allowRename?: boolean;
  watchMode?: WatchMode;
  watchPollSeconds?: number;
  watchSettleSeconds?: number;
  metadataProfile?: MetadataProfile | null;
  path?: string;
  userIds?: number[];
}

export type UpdateLibraryBody = Partial<Omit<CreateLibraryBody, 'userIds'>> & {
  /** Zero-based index in the library list. */
  position?: number;
};

export interface WatchFolderStatus {
  folderId: number;
  path: string;
  detector: 'notifications' | 'polling' | 'unavailable' | 'attention';
  /** Stable code (`unreadable`, `empty`, `timeout`, ...), translated by the client. */
  reason?: string;
  detail?: string;
  pending: number;
  /** Null before the first complete walk. */
  lastWalkMs: number | null;
  /** Removals waiting for an admin's confirmation. */
  attention?: { removals: { mediaId: number; title: string }[] };
}

/** `GET /api/libraries/{id}/watch`. */
export interface LibraryWatch {
  mode: WatchMode;
  userId: number | null;
  folders: WatchFolderStatus[];
}

@Injectable({ providedIn: 'root' })
export class LibrariesApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  list() {
    return firstValueFrom(this.http.get<Library[]>('/api/libraries'));
  }

  /** User-accessible lightweight list (sidebar, route resolution). */
  /** {@link listMine}'s last cached answer, or null; never touches the network. */
  cachedMine() {
    return cachedBody<LibrarySummary[]>('/api/libraries/mine');
  }

  listMine(opts: CacheRead = {}) {
    return firstValueFrom(
      this.http.get<LibrarySummary[]>(
        '/api/libraries/mine',
        { headers: cacheHeaders(opts) },
      ),
    );
  }

  get(id: number) {
    return firstValueFrom(this.http.get<Library>(`/api/libraries/${id}`));
  }

  /** Off with no folder before `SERVER_SINCE.libraryWatch`, which has no such route. */
  async watch(id: number): Promise<LibraryWatch> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.libraryWatch))) {
      return { mode: 'off', userId: null, folders: [] };
    }
    return firstValueFrom(this.http.get<LibraryWatch>(`/api/libraries/${id}/watch`));
  }

  /** Nothing confirmed before `SERVER_SINCE.libraryWatch`. */
  async confirmWatch(id: number): Promise<{ confirmed: number }> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.libraryWatch))) return { confirmed: 0 };
    return firstValueFrom(this.http.post<{ confirmed: number }>(`/api/libraries/${id}/watch/confirm`, {}));
  }

  create(body: CreateLibraryBody) {
    return firstValueFrom(this.http.post<Library>('/api/libraries', body));
  }

  update(id: number, body: UpdateLibraryBody) {
    return firstValueFrom(this.http.patch<Library>(`/api/libraries/${id}`, body));
  }

  /** `deleteFolders` also erases the library's folders from disk, with everything in them. */
  remove(id: number, deleteFolders = false) {
    return firstValueFrom(
      this.http.delete<void>(`/api/libraries/${id}`, {
        params: deleteFolders ? { deleteFolders: true } : {},
      }),
    );
  }

  addFolder(libraryId: number, path: string) {
    return firstValueFrom(
      this.http.post<LibraryFolder>(`/api/libraries/${libraryId}/folders`, { path }),
    );
  }

  updateFolder(libraryId: number, folderId: number, body: UpdateLibraryFolderBody) {
    return firstValueFrom(
      this.http.patch<LibraryFolder>(`/api/libraries/${libraryId}/folders/${folderId}`, body),
    );
  }

  /** Answers 409 `folder_in_use` while files are linked; `removeMedia` drops those media from Fliks instead, files kept. The caller reports the failure. */
  removeFolder(libraryId: number, folderId: number, removeMedia = false) {
    return firstValueFrom(
      this.http.delete<RemoveFolderResult>(`/api/libraries/${libraryId}/folders/${folderId}`, {
        params: removeMedia ? { removeMedia: true } : {},
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  setAccess(id: number, userIds: number[]) {
    return firstValueFrom(
      this.http.put<void>(`/api/libraries/${id}/access`, { userIds }),
    );
  }
}
