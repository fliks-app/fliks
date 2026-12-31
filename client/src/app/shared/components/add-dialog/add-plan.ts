import type { MediaType } from '../../../core/enums/media-type.enum';
import type { LibrarySummary } from '../../../core/services/api/libraries-api.service';
import type { FliksRequestRow, FliksRequestStatus, TitleKey } from '../../../core/services/api/requests.service';
import type { WantSpec } from '../../../core/services/api/wants-api.service';
import { kindOf } from '../../../core/media-kinds';
import { defaultFolderId } from '../library-folder-select/default-folder';

/** What a page asks the dialog to add: a provider hit of any kind. */
export interface AddRequest {
  kind: MediaType;
  provider: string;
  externalId: string;
  title: string;
  /** Music: one track of the album is wanted, not the whole album. */
  recording?: { externalId: string; albumExternalId: string };
  /** Music: these tracks of the album, a held one being completed, in place of the whole album. */
  recordings?: string[];
  /** A page that shows the choices anyway always opens the dialog. */
  alwaysAsk?: boolean;
  /** What a video request is keyed by, when it is not the provider and id above. */
  titleKey?: TitleKey;
  alreadyRequestedSeasons?: number[];
  preselectedSeasons?: number[];
  profilesLocked?: boolean;
  lockedQualityProfileId?: number | null;
  lockedLanguageProfileId?: number | null;
  /** The editions an active request already covers (books). */
  requestedWants?: WantSpec[];
  /** The pending rows the add would approve: the dialog starts from the first one's choices and their seasons. */
  pending?: FliksRequestRow[];
  /** People behind the title's active request, when the caller is not one of them. */
  requesterCount?: number;
  /** Offer the whole series the book belongs to: only the book preview opts in, every other add is a single book. */
  series?: boolean;
  /** The series already follows new seasons: the toggle is not offered. */
  followsNewSeasons?: boolean;
}

export interface AddResult {
  /** `pending` waits for a manager; any other status was approved on create. */
  status: FliksRequestStatus;
  mediaId: number | null;
  /** A track request: the recordings it asked for. */
  recordings?: string[];
}

export interface Profile {
  id: number;
  name: string;
}

export interface Choices {
  libraries: LibrarySummary[];
  quality: Profile[];
  language: Profile[];
  /** The family of the wants of a book or an album. */
  wantQuality: Profile[];
}

export const compatible = (libs: LibrarySummary[], kind: MediaType): LibrarySummary[] =>
  libs.filter((l) => l.mediaTypes.includes(kind));

const KEY = (kind: MediaType) => `fliks-add-library-${kind}`;

/** The library chosen last time for this kind: a preselection only. */
export function lastLibrary(kind: MediaType): number | null {
  try {
    const n = Number(localStorage.getItem(KEY(kind)));
    return Number.isInteger(n) && n > 0 ? n : null;
  } catch {
    return null;
  }
}

export function rememberLibrary(kind: MediaType, id: number | null): void {
  try {
    if (id != null) localStorage.setItem(KEY(kind), String(id));
  } catch {
    /* private window or blocked storage: no preselection next time */
  }
}

/** The preselected library: the one chosen last time if it still fits, else the first. */
export function preselect(libs: LibrarySummary[], kind: MediaType): LibrarySummary | null {
  const fit = compatible(libs, kind);
  const last = lastLibrary(kind);
  return fit.find((l) => l.id === last) ?? fit[0] ?? null;
}

/** The library's own profile defaults, else the first profile of each list. */
export function profileDefaults(lib: LibrarySummary | null, c: Choices) {
  return {
    quality: lib?.defaultQualityProfileId ?? c.quality[0]?.id ?? null,
    language: lib?.defaultLanguageProfileId ?? c.language[0]?.id ?? null,
    want: c.wantQuality[0]?.id ?? null,
  };
}

/** Whether the add needs no question: one library takes the kind (a track: or the remembered one fits) and nothing else is to be picked. */
export function askNothing(req: AddRequest, c: Choices): boolean {
  if (req.alwaysAsk || req.pending?.length || req.requesterCount || kindOf(req.kind).hasSeasons) return false;
  if (req.kind === 'album' && !req.recording && !req.recordings) return false;
  const fit = compatible(c.libraries, req.kind);
  if (req.kind === 'album') return fit.length > 0 && c.wantQuality.length > 0 && (fit.length === 1 || fit.some((l) => l.id === lastLibrary('album')));
  if (fit.length !== 1) return false;
  if (req.kind === 'podcast') return true;
  const d = profileDefaults(fit[0], c);
  if (req.kind === 'movie') return d.quality != null;
  if (req.kind === 'book') return d.want != null;
  return false;
}

/** The server's rule for an unset choice: later seasons are followed for the whole title or a scope holding the latest season. */
export function followsByDefault(asked: number[], known: number[]): boolean {
  return !asked.length || !known.length || asked.includes(Math.max(...known));
}

export { defaultFolderId };
