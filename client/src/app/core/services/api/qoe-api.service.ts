import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpParams } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import type { MediaProgressSubject } from '../sse.service';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

// Wire contract: plan/playback-qoe.plan.md. Every backend shape the admin UI
// reads is mapped here, so a backend adjustment touches this file only.

export type QoeVerdict = 'ok' | 'network' | 'device' | 'server' | 'error';
export type QoeEventType = 'stall' | 'error' | 'recovery' | 'quality_switch' | 'reload' | 'start';
export type QoeReloadReason = 'audio' | 'subtitles' | 'quality' | 'direct_fallback' | 'remux_fallback' | 'audio_fallback' | 'sdr_fallback' | 'other';
/** What forced a recovery: the server forgot the session, refused the stream, or the picture froze. */
export type QoeRecoveryReason = 'session_lost' | 'session_expired' | 'stall' | 'other';

export interface QoeEvent {
  type: QoeEventType;
  /** Epoch ms, client clock. */
  at: number;
  position: number | null;
  durationMs?: number;
  bufferAheadS?: number | null;
  bandwidthBps?: number | null;
  code?: number;
  message?: string;
  category?: string;
  fromBitrate?: number;
  toBitrate?: number;
  /** Stall: the active rung bitrate (bps) when it began. */
  variantBitrate?: number | null;
  /** Reload: why the stream was re-negotiated, with what changed (capped at 80 chars server-side). Recovery: what forced it. */
  reason?: QoeReloadReason | QoeRecoveryReason;
  from?: string;
  to?: string;
}

export type QoeStallCause = 'server' | 'network' | 'device' | 'unknown';

export interface QoeDiagnosis {
  verdict: QoeVerdict;
  confidence: 'high' | 'low';
  /** `qoe.reason.*` i18n keys, no params. */
  reasons: string[];
}

/** The `qoe` block of an `/api/system/streams` item. */
export interface StreamQoe extends QoeDiagnosis {
  stallCount: number;
  stallMs: number;
  droppedPct: number | null;
  bandwidthBps: number | null;
  variantBitrate: number | null;
  bufferAheadS: number | null;
  hwDecoder: boolean | null;
  decoderName: string | null;
  transcodeSpeed: number | null;
  engine: string | null;
  /** Server-parsed: CMCD actually received. */
  cmcd: boolean | null;
  /** The client declared CMCD. */
  cmcdClaimed?: boolean;
  playbackId?: string | null;
  lastStall?: { at: number; durationMs: number; cause: QoeStallCause; reason: string } | null;
}

/** One playback: the merged fields of its sessions (a quality switch or recovery mints a new sid). */
export interface QoeSessionRow extends QoeDiagnosis {
  sessionId: string;
  playbackId: string | null;
  sessionIds: string[];
  userId: number | null;
  mediaFileId: number | null;
  mediaTitle: string | null;
  /** The title and episode behind `mediaFileId`; null once the file is gone. */
  media: MediaProgressSubject | null;
  startedAt: string;
  lastSeenAt: string;
  endedAt: string | null;
  deviceLabel: string | null;
  systemName: string | null;
  appVersion: string | null;
  engine: string | null;
  cmcd: boolean | null;
  cmcdClaimed?: boolean;
  playMethod: 'transcode' | 'remux' | 'directplay' | 'live' | null;
  quality: string | null;
  transcodeReasons: string[] | null;
  pipeline?: QoePipeline | null;
  videoCodec: string | null;
  width: number | null;
  height: number | null;
  decoderName: string | null;
  hwDecoder: boolean | null;
  watchedMs: number | null;
  stallCount: number;
  stallMs: number;
  droppedFrames: number | null;
  decodedFrames: number | null;
  avgBandwidthBps: number | null;
  minBandwidthBps: number | null;
  avgVariantBitrate: number | null;
  recoveryReloads: number;
  errorCount: number;
  medianTranscodeSpeed: number | null;
  /** Heartbeat samples received; 0 means nothing measured the playback. */
  sampleCount?: number;
  /** Derived client-side for the shared badge. */
  droppedPct: number | null;
  bandwidthBps: number | null;
  variantBitrate: number | null;
  transcodeSpeed: number | null;
}

export interface QoePipelineStage {
  hw: boolean;
  /** qsv, vaapi, nvenc, amf, videotoolbox or cpu. */
  kind: string;
  name?: string | null;
}

/** What the server does to the stream of one session. */
export interface QoePipeline {
  source: { codec: string | null; width: number | null; height: number | null; hdr: 'HDR10' | 'HLG' | 'DV' | null } | null;
  output: { codec: string | null; hdr: 'HDR10' | 'HLG' | null; quality: string | null; bitrate: number | null; requested: string | null } | null;
  decode: QoePipelineStage | null;
  encode: QoePipelineStage | null;
  tonemap: string | null;
  burnIn: 'text' | 'image' | null;
  crop: boolean | null;
  audioTranscode: boolean | null;
}

export interface QoeServerLoad {
  activeTranscodes: number;
  activeSessions: number;
  /** Null where the server OS has no load average. */
  loadAvg1: number | null;
  cpuCount: number;
}

/** Set by the server on a stall once it classified it. */
export interface QoeStallCauseData {
  cause?: QoeStallCause;
  causeConfidence?: 'high' | 'low';
  /** `qoe.stall.*` i18n key. */
  causeReason?: string;
  causeEvidence?: Record<string, number>;
  /** `qoe.stall.hint_*` i18n keys. */
  causeHints?: string[];
  serverLoad?: QoeServerLoad | null;
}

export interface QoeEventRow {
  id: number;
  sessionId?: string;
  at: string | number;
  type: QoeEventType;
  data: (Partial<Omit<QoeEvent, 'type' | 'at'>> & QoeStallCauseData) | null;
}

export interface QoeSessionDetail extends QoeSessionRow {
  /** Per-session breakdown, oldest first. */
  sessions: QoeSessionRow[];
  events: QoeEventRow[];
}

export interface QoeSessionPage {
  items: QoeSessionRow[];
  total: number;
}

export interface QoeDeviceSummary {
  /** The newest row's label; `raw` lists every distinct raw label the row covers, for the session filter. */
  device: string | null;
  raw: string[];
  systemName: string | null;
  engine: string | null;
  sessions: number;
  stallSessions: number;
  avgDroppedPct: number | null;
  hwDecoderPct: number | null;
  topVerdict: QoeVerdict;
}

export interface QoeSummary {
  byVerdict: Record<QoeVerdict, number>;
  byDevice: QoeDeviceSummary[];
}

export type QoeHistoryRange = '24h' | '7d' | '30d';

/** `GET /api/system/qoe/history`: playbacks (not sessions) bucketed in the admin's time zone. */
export interface QoeHistory {
  /** False while QoE collection is off. */
  collecting: boolean;
  buckets: { start: string; directPlay: number; remux: number; transcode: number; watchedMs: number }[];
  /** Why playbacks transcoded; `group` is a `dashboard.reason.<group>` key suffix, unknown ones read as `other`. */
  reasons: { group: string; count: number }[];
  /** Absent when optimize is off. */
  optimizable?: { files: number; sharePct: number };
  users: { userId: number; name: string; watchedMs: number; lastTitle?: string }[];
}

export interface QoeSessionFilter {
  days: number;
  verdict?: QoeVerdict | '';
  userId?: number | null;
  /** Raw device labels; one admin-facing device can span several. */
  devices?: string[];
  limit: number;
  offset: number;
}

export const QOE_SETTING_ENABLED = 'qoe_enabled';
export const QOE_SETTING_RETENTION_DAYS = 'qoe_retention_days';

type RawRow = Omit<
  QoeSessionRow,
  'droppedPct' | 'bandwidthBps' | 'variantBitrate' | 'transcodeSpeed' | 'playbackId' | 'sessionIds'
> & { playbackId?: string | null; sessionIds?: string[] };

function normalizeRow(row: RawRow): QoeSessionRow {
  const decoded = row.decodedFrames ?? 0;
  return {
    ...row,
    playbackId: row.playbackId ?? null,
    sessionIds: row.sessionIds ?? [row.sessionId],
    droppedPct: row.droppedFrames != null && decoded > 0 ? (row.droppedFrames / decoded) * 100 : null,
    bandwidthBps: row.avgBandwidthBps,
    variantBitrate: row.avgVariantBitrate,
    transcodeSpeed: row.medianTranscodeSpeed,
  };
}

@Injectable({ providedIn: 'root' })
export class QoeApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  async summary(days: number): Promise<QoeSummary> {
    return firstValueFrom(
      this.http.get<QoeSummary>('/api/system/qoe/summary', { params: { days } }),
    );
  }

  /** `null` before `SERVER_SINCE.dashboard`, which has no such route. */
  async history(range: QoeHistoryRange): Promise<QoeHistory | null> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.dashboard))) return null;
    const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
    return firstValueFrom(this.http.get<QoeHistory>('/api/system/qoe/history', { params: { range, tz } }));
  }

  async sessions(filter: QoeSessionFilter): Promise<QoeSessionPage> {
    let params = new HttpParams()
      .set('days', filter.days)
      .set('limit', filter.limit)
      .set('offset', filter.offset);
    if (filter.verdict) params = params.set('verdict', filter.verdict);
    if (filter.userId) params = params.set('userId', filter.userId);
    for (const d of filter.devices ?? []) params = params.append('device', d);
    const res = await firstValueFrom(
      this.http.get<{ items: RawRow[]; total: number }>('/api/system/qoe/sessions', { params }),
    );
    return { total: res.total, items: res.items.map(normalizeRow) };
  }

  /** `id` is a sessionId or a playbackId. */
  async session(id: string): Promise<QoeSessionDetail> {
    const res = await firstValueFrom(
      this.http.get<RawRow & { sessions?: RawRow[]; events?: QoeEventRow[] }>(
        `/api/system/qoe/sessions/${encodeURIComponent(id)}`,
      ),
    );
    return {
      ...normalizeRow(res),
      sessions: (res.sessions ?? []).map(normalizeRow),
      events: res.events ?? [],
    };
  }
}
