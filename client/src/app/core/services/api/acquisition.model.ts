export type LastSearchOutcome = 'grabbed' | 'none' | 'busy' | 'timed_out';

/** What the latest automatic search of one unit found; `null` on the wire means never searched. */
export interface LastSearch {
  at: string;
  outcome: LastSearchOutcome;
  found: number;
  eligible: number;
  /** The three most frequent rejection codes. */
  rejections: { code: string; count: number }[];
  nextAt: string | null;
}

/** Transfer milestones of the journal, as stored. */
export type TransferKind =
  | 'grabbed'
  | 'started'
  | 'stalled'
  | 'downloaded'
  | 'import_failed'
  | 'imported'
  | 'failed'
  | 'removed'
  | 'retry_import'
  | 'manual_import'
  | 'blocklisted';

export interface Transfer {
  kind: TransferKind;
  at: string;
  /** The queue row of the transfer; null once it is gone. */
  queueId: number | null;
}

/** The `acquisition` object of every unit: the title, a season, an episode, a track, an issue. */
export interface UnitAcquisition {
  lastSearch: LastSearch | null;
  transfer: Transfer | null;
}

/** The book want a download serves. */
export interface DownloadWant {
  family: string;
  /** Null means any language. */
  language: string | null;
}

/** One want of a book: a family and a language have their own status. */
export interface WantAcquisition extends UnitAcquisition, DownloadWant {
  hasFile: boolean;
}

export type JournalKind = 'search' | TransferKind | 'requested' | 'approved' | 'declined' | 'added';

export interface JournalEntry {
  at: string;
  lastAt: string;
  repeat: number;
  kind: JournalKind;
  unit: { seasonNumber: number | null; episodeNumber: number | null; itemId: number | null } | null;
  /** Per kind: a search carries `{outcome, found, eligible, rejections, nextAt}`, a failure `{error}`. */
  data: Record<string, unknown>;
  /** Null for a caller without `media.grab`. */
  queue: { id: number; sourceTitle: string; quality: string | null; size: number | null } | null;
  /** `by` is null unless the caller manages requests or made this one. */
  request: { id: number; by: string | null; auto: boolean | null; reason: string | null } | null;
}

export interface JournalPage {
  items: JournalEntry[];
  total: number;
}

export type ImportReasonCode =
  | 'sample'
  | 'archive_not_extracted'
  | 'not_downloaded'
  | 'not_media'
  | 'not_wished'
  | 'host_refused'
  | 'imported'
  | 'host_placed_nothing';

export type ImportVerdict = 'imported' | 'refused' | 'skipped';

/** What the plugin saw in a transfer's folder at import time. */
export interface ImportReport {
  files: { path: string; size: number | null; verdict: ImportVerdict; code: ImportReasonCode | null; reason: string | null }[];
  log: string[];
}
