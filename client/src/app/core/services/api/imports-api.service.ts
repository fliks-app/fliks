import { Injectable, computed, inject } from '@angular/core';
import { HttpClient, HttpContext } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { MediaType } from '../../enums/media-type.enum';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { DeviceService } from '../device.service';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import type { ProviderOrder } from './libraries-api.service';

export interface LetterboxdFilm {
  title: string;
  year: number | null;
}

export interface LetterboxdReport {
  plays: number;
  ratings: number;
  watchlist: number;
  requested: number;
  missing: LetterboxdFilm[];
  ambiguous: LetterboxdFilm[];
}

export interface OrphanFileEntry {
  filePath: string;
  filename: string;
  size: number;
  qualityName: string;
  qualityId: number;
  seasonNumber: number | null;
  episodeNumber: number | null;
  episodeEnd: number | null;
}

/** An id the group's files name (a video's nfo, a book's ISBN or ASIN). */
export interface OrphanFileId {
  provider: string;
  externalId: string;
}

export interface OrphanGroup {
  groupKey: string;
  mediaType: MediaType;
  folderName: string;
  guessTitle: string | null;
  guessYear: number | null;
  /** Books only, absent when the file names no author. */
  guessAuthors?: string[];
  fileIds: OrphanFileId[];
  suggestedProvider: string;
  /** The library folder the group was found in; absent for a preview. */
  folderId?: number;
  /** The title the group adds to, when the library holds it already. */
  mediaId?: number;
  mediaTitle?: string;
  files: OrphanFileEntry[];
}

/** A file a comic library leaves out, and why. */
export interface OrphanSkipped {
  filePath: string;
  filename: string;
  reason: 'unsupported_format' | 'text_epub';
}

export interface OrphanScanResult {
  libraryPath: string;
  groups: OrphanGroup[];
  scannedFiles: number;
  orphanCount: number;
  skipped?: OrphanSkipped[];
  /** Something could not be read: files may be missing from `groups`. */
  incomplete?: boolean;
}

export interface PreviewOrphansBody {
  path: string;
  mediaTypes?: MediaType[];
  providerOrder?: ProviderOrder;
}

/** Files sit outside the library: copy or move them into its naming layout. */
export type TransferMethod = 'copy' | 'move';

export interface RelinkFile {
  filePath: string;
  seasonNumber?: number;
  episodeNumber?: number;
  episodeEnd?: number;
}

export interface RelinkOrphansBody {
  libraryId: number;
  type: MediaType;
  externalId?: string;
  provider?: string;
  /** Used only when `externalId` is absent, to create an unmatched title. */
  title?: string;
  year?: number;
  qualityProfileId?: number;
  languageProfileId?: number;
  folderName: string;
  reorganize?: boolean;
  /** Batch only: with no `externalId`, the server takes the best hit of a search of `title`. */
  auto?: boolean;
  transfer?: TransferMethod;
  /** The folder this group was scanned from; caps a series-folder lookup on the server. */
  scanRoot?: string;
  folderId?: number;
  /** The title the files join: no search, no new title. */
  mediaId?: number;
  /** Absent for a series: the server walks `folderName` again. */
  files?: RelinkFile[];
}

export interface RelinkResult {
  mediaId: number;
  created: boolean;
  linked: number;
  /** Files already at their destination: a no-op re-run, not a failure. */
  alreadyPresent: number;
  errors: string[];
}

@Injectable({ providedIn: 'root' })
export class ImportsApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly device = inject(DeviceService);
  /** A TV has no file to pick. */
  readonly letterboxdSupported = computed(
    () => !this.device.isTv() && this.serverVersion.supports(SERVER_SINCE.letterboxdImport),
  );

  /** The ZIP of the user's own Letterboxd export. */
  importLetterboxd(file: File, requestMissing: boolean) {
    return firstValueFrom(this.http.post<LetterboxdReport>('/api/imports/letterboxd', file, { params: { requestMissing } }));
  }

  scanOrphans(libraryId: number) {
    return firstValueFrom(
      this.http.post<OrphanScanResult>(
        `/api/imports/library/${libraryId}/orphans/scan`,
        {},
      ),
    );
  }

  /** Scan a bare folder, for a library that does not exist yet. The caller reports the failure. */
  previewOrphans(body: PreviewOrphansBody) {
    return firstValueFrom(
      this.http.post<OrphanScanResult>('/api/imports/orphans/preview', body, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  /** Queue every group of a scan; the server imports them in the background. */
  relinkOrphansBatch(items: RelinkOrphansBody[]) {
    return firstValueFrom(
      this.http.post<{ queued: number }>(
        '/api/imports/library/orphans/relink-batch',
        { items },
      ),
    );
  }

  relinkOrphans(body: RelinkOrphansBody) {
    return firstValueFrom(
      this.http.post<RelinkResult>('/api/imports/library/orphans/relink', body),
    );
  }
}
