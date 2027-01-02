/** How long the engine holds a segment request before its 503 (its `SEGMENT_WAIT_MS`). */
export const SEGMENT_WAIT_MS = 60_000;
/** The limit on anything that may be waiting for the server's disk: past the engine's own. */
export const SERVER_WAIT_TIMEOUT_MS = SEGMENT_WAIT_MS + 15_000;
export const SHAKA_SERVER_TIMEOUTS = { timeout: SERVER_WAIT_TIMEOUT_MS, connectionTimeout: SERVER_WAIT_TIMEOUT_MS };
