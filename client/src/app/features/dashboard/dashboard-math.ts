import type { ActiveStream } from '../../core/services/api/streams-api.service';
import type { FilesystemEntry } from '../../core/services/api/system-api.service';

export type ReasonGroup = 'subtitles' | 'quality_limit' | 'video_format' | 'picture' | 'audio' | 'container' | 'other';

/** Mirrors the server's grouping of engine reasons (`qoe/history`); an unknown reason reads as `other`. */
export function reasonGroup(reason: string): ReasonGroup {
  if (reason === 'SubtitleBurnIn') return 'subtitles';
  if (['VideoBitrateNotSupported', 'StreamLimit', 'VideoAbr', 'VideoQualityReduced'].includes(reason)) return 'quality_limit';
  if (reason === 'VideoCrop' || reason === 'VideoInterlaced') return 'picture';
  if (reason.startsWith('Video') || reason.toLowerCase().includes('tonemap')) return 'video_format';
  if (reason.startsWith('Audio')) return 'audio';
  if (['ContainerNotSupported', 'MuxNotSupported', 'ClientRequiresHls'].includes(reason)) return 'container';
  return 'other';
}

/** The distinct groups behind a live stream's decision, in display order. */
export function streamReasonGroups(s: Pick<ActiveStream, 'videoReasons' | 'audioReasons' | 'containerReasons'>): ReasonGroup[] {
  const all = [...s.videoReasons, ...s.audioReasons, ...s.containerReasons].map(reasonGroup);
  return [...new Set(all)];
}

export function usedPercent(free: number, total: number): number {
  return total > 0 ? Math.round(((total - free) / total) * 100) : 0;
}

/** Days until the filesystem is full at its gross 30-day intake; null when nothing was added or the size is unknown. */
export function daysToFull(fs: Pick<FilesystemEntry, 'freeSpace' | 'addedBytes30d' | 'totalSpace'>): number | null {
  if (fs.totalSpace <= 0 || fs.addedBytes30d <= 0) return null;
  return Math.floor(fs.freeSpace / (fs.addedBytes30d / 30));
}
