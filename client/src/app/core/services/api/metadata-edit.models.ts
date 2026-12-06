/** Wire contract: `PATCH <level>/metadata` and `<level>/images/:slot` (plans/metadata-editor.plan.md). */

export interface FieldSource {
  /** Null for a field written by hand or read from the file. */
  provider: string | null;
  locked: boolean;
}
export type FieldSources = Record<string, FieldSource>;

export interface EditBody {
  set?: Record<string, unknown>;
  unlock?: string[];
}

export type EditLevel = 'media' | 'item-groups' | 'items' | 'persons' | 'editions';
export type ImageLevel = Exclude<EditLevel, 'editions'>;
export type ImageSlot = 'poster' | 'fanart' | 'logo' | 'still' | 'photo';

export interface ImageCandidate {
  id: string;
  previewUrl: string;
  /** A provider id, or `file`. */
  source: string;
  language: string | null;
  width: number | null;
  height: number | null;
  score: number | null;
  origin: 'provider' | 'file' | 'embedded' | 'capture';
}

export interface ImageCandidates {
  /** `source` is null for seasons, episodes and persons. */
  current: { url: string | null; source: string | null; locked: boolean };
  /** The media's metadata language; absent from older servers. */
  language?: string | null;
  candidates: ImageCandidate[];
}

export interface ImageResult {
  url: string;
  locked: true;
}

/** One credit as the media edit route takes it: the list replaces the cast and crew, in order. */
export interface CreditWire {
  personId: number;
  role: 'cast' | 'crew';
  character?: string | null;
  job?: string;
  department?: string;
}
