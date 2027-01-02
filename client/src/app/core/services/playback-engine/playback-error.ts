import { HttpErrorResponse } from '@angular/common/http';

/** A playback the account's limits refuse: its other sessions (one per device), which the viewer may stop to free a slot. */
export interface PlaybackCapacity {
  kind: 'stream' | 'transcode';
  limit: number;
  sessions: { sid: string; sids?: string[]; device: string; title: string | null; startedAt: number | null }[];
}

/** Structured error for the player's error card: a translated line plus a copyable technical block (code, category, severity, variant, Shaka `data[]`). */
export interface PlaybackError {
  /** Translated, human-facing one-liner shown under the title. */
  userMessage: string;
  /** Which layer reported it (drives the diagnostics header). `native` is
   *  ExoPlayer / AVPlayer, whose own error code the Capacitor bridge forwards. */
  source: 'shaka' | 'media' | 'session' | 'engine' | 'native';
  /** Numeric error code: Shaka `error.code`, or `MediaError.code` (1-4). */
  code?: number;
  /** Shaka error category (1 NETWORK, 3 MEDIA, 4 MANIFEST, …). */
  category?: number;
  /** Shaka severity (1 RECOVERABLE, 2 CRITICAL). */
  severity?: number;
  /** Shaka `error.data[]` — extra args (failing URL, nested error, …). */
  data?: unknown[];
  /** Active variant at failure, e.g. `hvc1.1.6.L120 1920×1080 @3.0Mb/s`. */
  variant?: string;
  /** Raw engine/console message (untranslated). */
  message?: string;
  /** Set when the account is at its session limit: the card lists the sessions to stop. */
  capacity?: PlaybackCapacity;
}

/** The capacity refusal (409) of a playback-info request, if that is what `e` is. */
export function capacityOf(e: unknown): PlaybackCapacity | null {
  if (!(e instanceof HttpErrorResponse) || e.status !== 409) return null;
  const b = e.error as { code?: string; limit?: number; sessions?: PlaybackCapacity['sessions'] } | null;
  if (b?.code !== 'stream_user_at_capacity' && b?.code !== 'transcode_user_at_capacity') return null;
  return {
    kind: b.code === 'stream_user_at_capacity' ? 'stream' : 'transcode',
    limit: b.limit ?? 0,
    sessions: b.sessions ?? [],
  };
}

/** A data-plane refusal of the account's limits (Shaka BAD_HTTP_STATUS 403 with the JSON `code`): retrying cannot help. */
export function limitRefusalOf(err: {
  source?: string;
  code?: number;
  data?: unknown[];
  refusal?: { code: string; limit?: number };
}): { code: string; limit?: number } | null {
  if (err.refusal) return err.refusal;
  if (err.source !== 'shaka' || err.code !== 1001 || err.data?.[1] !== 403) return null;
  const raw = err.data[2];
  try {
    const body = JSON.parse(typeof raw === 'string' ? raw : new TextDecoder().decode(raw as ArrayBuffer)) as { code?: string; limit?: number };
    return body.code === 'above_caps' || body.code === 'transcode_at_capacity' ? { code: body.code, limit: body.limit } : null;
  } catch {
    return null;
  }
}

/** shaka.util.Error.Category — the ones a playback failure can carry. */
const SHAKA_CATEGORY_NAMES: Record<number, string> = {
  1: 'NETWORK',
  2: 'TEXT',
  3: 'MEDIA',
  4: 'MANIFEST',
  5: 'STREAMING',
  6: 'DRM',
  7: 'PLAYER',
  8: 'CAST',
  9: 'STORAGE',
  10: 'ADS',
};

/** shaka.util.Error.Code subset seen on playback failures; unknown codes fall back to the bare number. */
const SHAKA_CODE_NAMES: Record<number, string> = {
  1001: 'BAD_HTTP_STATUS',
  1002: 'HTTP_ERROR',
  1003: 'TIMEOUT',
  1006: 'REQUEST_FILTER_ERROR',
  3014: 'MEDIA_SOURCE_OPERATION_FAILED',
  3015: 'MEDIA_SOURCE_OPERATION_THREW',
  3016: 'VIDEO_ERROR',
  3017: 'QUOTA_EXCEEDED_ERROR',
  3018: 'TRANSMUXING_FAILED',
  3019: 'CONTENT_TRANSFORMATION_FAILED',
  4000: 'UNABLE_TO_GUESS_MANIFEST_TYPE',
  4012: 'RESTRICTIONS_CANNOT_BE_MET',
  4032: 'CONTENT_UNSUPPORTED_BY_BROWSER',
  4038: 'HLS_INTERNAL_ERROR',
  7000: 'LOAD_INTERRUPTED',
  7002: 'OBJECT_DESTROYED',
};

/** HTMLMediaElement `MediaError.code`. */
const MEDIA_ERROR_NAMES: Record<number, string> = {
  1: 'MEDIA_ERR_ABORTED',
  2: 'MEDIA_ERR_NETWORK',
  3: 'MEDIA_ERR_DECODE',
  4: 'MEDIA_ERR_SRC_NOT_SUPPORTED',
};

/** A raw file whose metadata didn't load in time: too slow to open over this link, not broken. */
export class StartTimeoutError extends Error {
  constructor() {
    super('direct play: metadata not loaded within the load timeout');
    this.name = 'StartTimeoutError';
  }
}

/** A native pipeline that got no stream within the server's wait: slow, not unplayable. */
export class LoadTimeoutError extends Error {
  constructor(what: string) {
    super(`${what}: load timeout`);
    this.name = 'LoadTimeoutError';
  }
}

/** Classifies into `{source, code}`: HttpErrorResponse reports its transport status, a Shaka `category` is Shaka, a `source: 'media'` error keeps it, else an engine failure. */
export function classifyPlaybackError(
  e: unknown,
): { source: PlaybackError['source']; code?: number } {
  if (e instanceof HttpErrorResponse) return { source: 'session', code: e.status };
  const obj = e as { category?: number; code?: number; source?: string } | null | undefined;
  if (obj?.category != null) return { source: 'shaka', code: obj.code };
  if (obj?.source === 'media') return { source: 'media', code: obj.code };
  return { source: 'engine', code: obj?.code };
}

/** i18n key for the human line, mapped from the error class. Falls back to
 *  the generic `player.playback_error`. */
export function userMessageKeyFor(err: {
  source: PlaybackError['source'];
  code?: number;
  category?: number;
  dolbyVision?: boolean;
}): string {
  // A fatal failure presenting untouched Dolby Vision is almost always an undecodable DV bitstream; network/abort blips keep their own message.
  if (err.dolbyVision && !isNetworkOrAbort(err)) {
    return 'player.dolby_vision_decode_failed';
  }
  if (err.source === 'media') {
    switch (err.code) {
      case 1:
        return 'player.error_aborted';
      case 2:
        return 'player.error_network';
      case 3:
        return 'player.error_decode';
      case 4:
        return 'player.error_unsupported';
    }
  }
  if (err.source === 'shaka') {
    if (err.category === 1) return 'player.error_network';
    if (err.code === 3016) return 'player.error_decode';
    if (err.code === 4032 || err.code === 4012) return 'player.error_unsupported';
  }
  // A playback-info/session request that failed transport-side (status 0 —
  // no response reached the browser) reads the same as a media network error.
  if (err.source === 'session' && err.code === 0) return 'player.error_network';
  return 'player.playback_error';
}

/** Transient transport failures, so a Dolby Vision title doesn't blame DV for a dropped connection. */
export function isNetworkOrAbort(err: {
  source: PlaybackError['source'];
  code?: number;
  category?: number;
}): boolean {
  if (err.source === 'media') return err.code === 1 || err.code === 2;
  if (err.source === 'shaka') return err.category === 1;
  // A session request that never got a response (status 0) is the same class.
  if (err.source === 'session') return err.code === 0;
  return false;
}

/** Decode/format failure a fresh session can't fix, shown terminally; conservative: network/session/timeout/quota stay recoverable. */
export function isUndecodableError(err: {
  source?: PlaybackError['source'];
  code?: number;
  message?: string;
}): boolean {
  if (err.source === 'media') return err.code === 3 || err.code === 4;
  if (err.source === 'shaka') {
    return err.code === 3016 || err.code === 4032 || err.code === 4012;
  }
  if (err.source === 'native') {
    // media3 PlaybackException.errorCode (Android) or AVFoundationErrorDomain
    // NSError.code (iOS); media3's 2xxx IO codes stay recoverable.
    if (err.code == null) return false;
    if (err.code >= 3001 && err.code <= 3004) return true; // ERROR_CODE_PARSING_*
    // DECODER_*/DECODING_*, minus 4006 RESOURCES_RECLAIMED (another app took the codec).
    if (err.code >= 4001 && err.code <= 4005) return true;
    // AVError FileFormatNotRecognized / FileFailedToParse / DecoderNotFound; -12927 = variant rejected.
    return [-11828, -11829, -11833, -12927].includes(err.code);
  }
  // Tizen AVPlay and mpv (end-file `file_error`) carry no code, only these texts.
  // The macOS mpv bridge reports a bare "end-file error", so it stays unclassified.
  const msg = err.message ?? '';
  return msg.includes('PLAYER_ERROR_NOT_SUPPORTED_FILE') || msg.startsWith('unrecognized file format');
}

/** Terse English tokens on purpose: a diagnostic meant to be pasted into bug reports, not translated UI. */
export function formatErrorDiagnostics(
  err: PlaybackError,
  ctx: {
    currentTime?: number;
    mode?: string;
    hwAccel?: string;
    engine?: string;
    url?: string;
    title?: string;
    device?: string;
    appVersion?: string;
  },
): string {
  const codeName =
    err.source === 'media'
      ? MEDIA_ERROR_NAMES[err.code ?? -1]
      : SHAKA_CODE_NAMES[err.code ?? -1];
  const catName =
    err.category != null ? SHAKA_CATEGORY_NAMES[err.category] : undefined;
  const lines: string[] = [];
  if (ctx.title) lines.push(`title: ${ctx.title}`);
  if (ctx.device) lines.push(`device: ${ctx.device}`);
  if (ctx.appVersion) lines.push(`appVersion: ${ctx.appVersion}`);
  lines.push(`source: ${err.source}`);
  if (ctx.engine) lines.push(`engine: ${ctx.engine}`);
  if (err.code != null) lines.push(`code: ${err.code}${codeName ? ` (${codeName})` : ''}`);
  if (err.category != null) lines.push(`category: ${err.category}${catName ? ` (${catName})` : ''}`);
  if (err.severity != null) lines.push(`severity: ${err.severity}${err.severity === 2 ? ' (CRITICAL)' : err.severity === 1 ? ' (RECOVERABLE)' : ''}`);
  if (err.variant) lines.push(`variant: ${err.variant}`);
  if (ctx.mode) lines.push(`playMethod: ${ctx.mode}`);
  if (ctx.hwAccel) lines.push(`hwAccel: ${ctx.hwAccel}`);
  if (ctx.currentTime != null) lines.push(`position: ${ctx.currentTime.toFixed(1)}s`);
  if (ctx.url) lines.push(`url: ${ctx.url}`);
  if (err.message) lines.push(`message: ${err.message}`);
  if (err.data && err.data.length) {
    let dump: string;
    try {
      dump = JSON.stringify(err.data, (_k, v) => (v instanceof Error ? { name: v.name, message: v.message } : v));
    } catch {
      dump = String(err.data);
    }
    lines.push(`data: ${dump}`);
  }
  return lines.join('\n');
}
