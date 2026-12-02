import type { ActiveStream } from '../../core/services/api/streams-api.service';
import type { FilesystemEntry } from '../../core/services/api/system-api.service';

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

export function usedPercent(free: number, total: number): number {
  return total > 0 ? Math.round(((total - free) / total) * 100) : 0;
}

/** Days until the filesystem is full at its gross 30-day intake; null when nothing was added, the size is unknown or the horizon is past ten years. */
export function daysToFull(fs: Pick<FilesystemEntry, 'freeSpace' | 'addedBytes30d' | 'totalSpace'>): number | null {
  if (fs.totalSpace <= 0 || fs.addedBytes30d <= 0) return null;
  const days = Math.floor(fs.freeSpace / (fs.addedBytes30d / 30));
  return days > MAX_FORECAST_DAYS ? null : days;
}
