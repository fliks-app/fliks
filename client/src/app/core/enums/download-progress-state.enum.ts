/** The wire states of a `download.progress` entry; `searching` is a search under way for a unit, before any transfer exists. */
export type DownloadProgressState = 'queued' | 'active' | 'stalled' | 'paused' | 'importing' | 'searching';

/** A leaf's UI phase. */
export type ProgressPhase = DownloadProgressState;
