import type { ActiveStream } from '../../core/services/api/streams-api.service';
import type { EgressReport, FilesystemEntry } from '../../core/services/api/system-api.service';

export const REASON_GROUPS = ['subtitles', 'quality_limit', 'video_format', 'picture', 'audio', 'container', 'other'] as const;
export type ReasonGroup = (typeof REASON_GROUPS)[number];

const MAX_FORECAST_DAYS = 3650;

const GROUPS: Record<string, ReasonGroup> = {
  SubtitleBurnIn: 'subtitles',
  VideoBitrateNotSupported: 'quality_limit',
  StreamLimit: 'quality_limit',
  VideoAbr: 'quality_limit',
  VideoQualityReduced: 'quality_limit',
  VideoCodecNotSupported: 'video_format',
  VideoCodecTagNotSupported: 'video_format',
  VideoProfileNotSupported: 'video_format',
  VideoLevelNotSupported: 'video_format',
  VideoBitDepthNotSupported: 'video_format',
  VideoHdrNotSupported: 'video_format',
  VideoResolutionNotSupported: 'video_format',
  VideoDolbyVisionP7NotSupported: 'video_format',
  VideoCrop: 'picture',
  VideoInterlaced: 'picture',
  AudioCodecNotSupported: 'audio',
  AudioChannelsNotSupported: 'audio',
  AudioEndsEarly: 'audio',
  AudioFormatMayChange: 'audio',
  AudioStartOffset: 'audio',
  ClientCannotSwitchAudio: 'audio',
  ContainerNotSupported: 'container',
  MuxNotSupported: 'container',
  ClientRequiresHls: 'container',
  ClientNeedsHlsSubtitles: 'container',
};

/** Mirrors the server's `group_of` (`qoe/history`); a reason the map does not know is `other`. */
export function reasonGroup(reason: string): ReasonGroup {
  return GROUPS[reason] ?? 'other';
}

/** The distinct groups behind a live stream's decision, in display order. */
export function streamReasonGroups(s: Pick<ActiveStream, 'videoReasons' | 'audioReasons' | 'containerReasons'>): ReasonGroup[] {
  const all = [...s.videoReasons, ...s.audioReasons, ...s.containerReasons].map(reasonGroup);
  return [...new Set(all)];
}

/** A group id this client has no sentence for reads as `other`. */
export function reasonKey(group: string): ReasonGroup {
  return (REASON_GROUPS as readonly string[]).includes(group) ? (group as ReasonGroup) : 'other';
}

export function usedPercent(free: number, total: number): number {
  return total > 0 ? Math.round(((total - free) / total) * 100) : 0;
}

/** Days until the filesystem is full at its gross 30-day intake; null when nothing was added, the size is unknown or the horizon is past ten years. */
export function daysToFull(fs: Pick<FilesystemEntry, 'freeSpace' | 'addedBytes30d' | 'totalSpace'>): number | null {
  if (fs.totalSpace <= 0 || fs.addedBytes30d <= 0) return null;
  const days = Math.floor(fs.freeSpace / (fs.addedBytes30d / 30));
  return days > MAX_FORECAST_DAYS ? null : days;
}

/** Seconds each point covers: up to its `t` from the previous point's, the first one a full interval (a skipped sample widens the next). */
export function pointSeconds(r: EgressReport): number[] {
  return r.points.map((p, i) => (i === 0 ? r.intervalSeconds : (p.t - r.points[i - 1].t) / 1000));
}

export const mbps = (bytes: number, seconds: number) => (seconds > 0 ? (bytes * 8) / seconds / 1e6 : 0);

export interface EgressBar {
  t: number;
  /** Mean rates over the bucket, in Mbps. */
  wan: number;
  rest: number;
  /** Heights as a share of the chart's scale. */
  wanPct: number;
  restPct: number;
}

const EGRESS_BUCKETS = 48;

/** The 24 h series folded into at most `EGRESS_BUCKETS` bars, with the scale shared by the bars and the box upload line. */
export function egressBars(r: EgressReport): { bars: EgressBar[]; scale: number; uploadPct: number | null } {
  const per = Math.max(1, Math.ceil(r.points.length / EGRESS_BUCKETS));
  const secs = pointSeconds(r);
  const raw: Pick<EgressBar, 't' | 'wan' | 'rest'>[] = [];
  for (let i = 0; i < r.points.length; i += per) {
    const chunk = r.points.slice(i, i + per);
    const seconds = secs.slice(i, i + per).reduce((a, n) => a + n, 0);
    const wanBytes = chunk.reduce((a, p) => a + p.wanBytes, 0);
    const totalBytes = chunk.reduce((a, p) => a + p.totalBytes, 0);
    raw.push({ t: chunk[chunk.length - 1].t, wan: mbps(wanBytes, seconds), rest: mbps(Math.max(0, totalBytes - wanBytes), seconds) });
  }
  const scale = Math.max(1, r.uploadMbps ?? 0, ...raw.map((b) => b.wan + b.rest));
  return {
    bars: raw.map((b) => ({ ...b, wanPct: (b.wan / scale) * 100, restPct: (b.rest / scale) * 100 })),
    scale,
    uploadPct: r.uploadMbps ? (r.uploadMbps / scale) * 100 : null,
  };
}
