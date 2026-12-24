import type { Observable } from 'rxjs';
import type { DownloadTask } from '../download-cache.service';
import type { DownloadStatus, TransferFailure } from '../download-status';
import type { StreamingApiService, PlaybackInfoResponse } from '../api/streaming-api.service';
import type { DeviceProfile } from '../browser-device-profile.service';
import { offlineCropOf } from '../../utils/player.utils';
import { scopeHash } from '../../utils/scope-hash';

export type TransportEvent =
  | {
      id: number;
      type: 'progress';
      progress: number;
      state: DownloadStatus;
      bytesDone?: number;
      bytesTotal?: number;
      playableUntilS?: number;
    }
  | { id: number; type: 'done' }
  | { id: number; type: 'failed'; failure: TransferFailure }
  /** Cancelled outside the app. */
  | { id: number; type: 'removed' };

/** What the platform holds of a task at start-up or reconnect. */
export type Held =
  | { kind: 'done' }
  | { kind: 'running'; status: DownloadStatus; progress: number }
  /** The platform stopped it on `session_lost`. */
  | { kind: 'session_lost'; progress: number }
  | { kind: 'lost' };

export interface LocalCopy {
  url: string;
  /** Set on an unfinished copy: it plays up to here. */
  playableUntilS?: number;
  /** The player reads what lands after the load; without it, only a reload does. */
  grows?: boolean;
}

/** Moves the bytes of a download on one platform; the manager keeps the policy. */
export interface DownloadTransport {
  readonly events: Observable<TransportEvent>;
  /** Whether an unfinished task the platform no longer runs can be started again. */
  readonly restartable: boolean;
  start(task: DownloadTask): Promise<void>;
  pause(task: DownloadTask): Promise<void>;
  /** What changed on the task, or null when it cannot be resumed. */
  resume(task: DownloadTask): Promise<Partial<DownloadTask> | null>;
  /** `others` are the remaining tasks: one of them may share the files. */
  remove(task: DownloadTask, others: readonly DownloadTask[]): Promise<void>;
  /** Snapshots the platform, then answers per task. */
  reconcile(): Promise<(task: DownloadTask) => Promise<Held>>;
  localSource(task: DownloadTask): Promise<LocalCopy | null>;
  /** Bytes a finished download occupies, or null. */
  size(task: DownloadTask): Promise<number | null>;
}

/** The small files kept beside a video: subtitles and seek previews. */
export interface SidecarStore {
  /** True only once written. */
  save(url: string, key: string): Promise<boolean>;
  /** The URL the player opens a saved file from, or null. */
  playerUrl(key: string): Promise<string | null>;
  /** The URL the page reads a saved file from (fetch, CSS), or null. */
  pageUrl(key: string): Promise<string | null>;
  remove(key: string): Promise<void>;
}

export interface VideoTransport extends DownloadTransport {
  readonly sidecars: SidecarStore;
  /** Whether `original` downloads the file as it is; elsewhere it asks for the best rung. */
  readonly keepsOriginal: boolean;
  /** Where the bytes come from and what the player needs, before the task is saved. */
  prepare(task: DownloadTask): Promise<Partial<DownloadTask>>;
  allowMobileData?(task: DownloadTask): Promise<void>;
  /** The server stopped answering with the link up, or answers again. */
  serverDown?(down: boolean): void;
  /** Called with the in-flight tasks whenever that set changes. */
  sync?(active: readonly DownloadTask[]): void;
}

/** Opens the server session of an HLS download and reads what the stored copy keeps of it. */
export async function openDownloadSession(api: StreamingApiService, profile: DeviceProfile, task: DownloadTask) {
  const info: PlaybackInfoResponse = await api.getPlaybackInfo(
    task.mediaFileId,
    // A converted stream is not the original: without Direct Play the answer is a remux, stored as is.
    task.quality === 'original' ? { ...profile, supportsDirectPlay: false } : profile,
    undefined,
    undefined,
    task.quality,
    undefined,
    /* download */ true,
  );
  return {
    info,
    fields: {
      sessionId: info.sessionId,
      offlineCrop: offlineCropOf(info),
      offlineEdl: info.edl,
      offlineMarkers: info.markers,
      chapters: info.chapters ?? [],
      durationS: info.durationSeconds,
    } satisfies Partial<DownloadTask>,
  };
}

/** Sidecar names carry the (server, user) scope, so two servers' file ids never meet. */
export const scopedKey = (scope: string, key: string): string => `${scopeHash(scope)}-${key}`;

/** A video task has its source once its server session was opened; a queued one has none yet. */
export const isPrepared = (task: DownloadTask): boolean => !!task.book || !!task.hlsUrl;

/** Whether another live task keeps the same media file. */
export const sharesFile = (task: DownloadTask, others: readonly DownloadTask[]): boolean =>
  others.some((t) => t.mediaFileId === task.mediaFileId && t.status !== 'failed' && isPrepared(t));
