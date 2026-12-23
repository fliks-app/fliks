import type { icons } from '../../shared/icons';
import type { DownloadTask } from './download-cache.service';

export const DOWNLOAD_STATUSES = ['preparing', 'queued', 'downloading', 'paused', 'waiting_wifi', 'waiting_network', 'ready', 'failed'] as const;
export type DownloadStatus = (typeof DOWNLOAD_STATUSES)[number];

/** Why a download failed, when it needs the user. */
export type DownloadFailure = 'no_space' | 'refused' | 'file_gone' | 'quota' | 'unknown';

/** How a transfer ended short: `network` is a wait, `session_lost` starts over on a new server session. */
export type TransferFailure = DownloadFailure | 'network' | 'session_lost';

/** States the native side reports on a `downloadProgress` event. */
export type NativeDownloadState = 'queued' | 'downloading' | 'paused' | 'waiting_wifi' | 'waiting_network';

const LEGACY: Record<string, DownloadStatus> = { transcoding: 'preparing', pending: 'preparing' };

/** Maps a persisted status onto the union; an unknown value reads as failed so the row stays visible and deletable. */
export function normalizeStatus(raw: unknown): DownloadStatus {
  if ((DOWNLOAD_STATUSES as readonly unknown[]).includes(raw)) return raw as DownloadStatus;
  return LEGACY[String(raw)] ?? 'failed';
}

/** In flight: the task still has work to do or is held. */
export const isActive = (s: DownloadStatus): boolean => s !== 'ready' && s !== 'failed';

export const isPausable = (s: DownloadStatus): boolean =>
  s === 'preparing' || s === 'queued' || s === 'downloading' || s === 'waiting_network';

/** Shows a progress bar (as opposed to held or finished). */
export const isTransferring = (s: DownloadStatus): boolean => s === 'preparing' || s === 'downloading';

/** Mean progress of a set, in whole percent; null for an empty one. */
export const meanPercent = (tasks: readonly DownloadTask[]): number | null =>
  tasks.length ? Math.round(tasks.reduce((n, t) => n + t.progress, 0) / tasks.length) : null;

/** The held state a native event names, or null while it is transferring. */
export function heldStatus(state?: string): DownloadStatus | null {
  return state === 'queued' || state === 'paused' || state === 'waiting_wifi' || state === 'waiting_network' ? state : null;
}

/** Toast key for a batch that started nothing: all targets already on the device, or nothing new. */
export function nothingStartedKey(skipped: number, total: number): string {
  return skipped > 0 && skipped === total ? 'downloads.already_downloaded' : 'downloads.nothing_new';
}

export type DownloadAction = 'play' | 'pause' | 'resume' | 'mobile_data' | 'retry' | 'remove';

/** How a download reads wherever it shows. */
export interface StatusDescription {
  icon: keyof typeof icons;
  tone: 'info' | 'warning' | 'error' | 'muted';
  labelKey: string;
  /** Why it failed, when the platform says. */
  reasonKey: string | null;
  /** Fill of the bar and the ring; null draws neither. */
  percent: number | null;
  actions: DownloadAction[];
}

const LOOK: Record<DownloadStatus, [keyof typeof icons, StatusDescription['tone'], string]> = {
  preparing: ['Download', 'info', 'downloads.preparing'],
  queued: ['Clock', 'muted', 'downloads.queued'],
  downloading: ['Download', 'info', 'downloads.downloading'],
  paused: ['Pause', 'muted', 'downloads.paused'],
  waiting_wifi: ['Wifi', 'warning', 'downloads.waiting_wifi'],
  waiting_network: ['CloudOff', 'warning', 'downloads.waiting_connection'],
  ready: ['Download', 'muted', 'downloads.on_device'],
  failed: ['AlertCircle', 'error', 'downloads.failed'],
};

/** A video plays while it downloads: from the server when online, else from the part on the device. */
export const isPlayable = (task: DownloadTask, online: boolean): boolean =>
  task.status === 'ready' || (!task.book && task.status !== 'failed' && (online || (task.playableUntilS ?? 0) > 0));

export function describeStatus(task: DownloadTask, online: boolean): StatusDescription {
  const { status, book } = task;
  const [icon, tone, labelKey] = LOOK[status];
  const actions: DownloadAction[] = [];
  if (isPlayable(task, online)) actions.push('play');
  if (status === 'failed') actions.push('retry');
  if (status === 'waiting_wifi') actions.push('mobile_data');
  if (!book && status === 'paused') actions.push('resume');
  if (!book && isPausable(status)) actions.push('pause');
  actions.push('remove');
  const failure = status === 'failed' ? task.failure : undefined;
  return {
    icon,
    tone,
    // With a server in reach, what it waits for is its turn there.
    labelKey: status === 'waiting_network' && online ? 'downloads.waiting_server' : labelKey,
    reasonKey: failure && failure !== 'unknown' ? `downloads.failure_${failure}` : null,
    percent: isActive(status) ? task.progress : null,
    actions,
  };
}

/** Which member of a group speaks for it, most telling first. */
const LEAD: readonly DownloadStatus[] = ['downloading', 'preparing', 'queued', 'waiting_network', 'waiting_wifi', 'paused', 'failed', 'ready'];

/** A season or any other set: the leading member's look, the mean progress, every action one of them offers. */
export function describeGroup(tasks: readonly DownloadTask[], online: boolean): StatusDescription {
  const all = tasks.map((t) => describeStatus(t, online));
  const lead = all[tasks.reduce((best, t, i) => (LEAD.indexOf(t.status) < LEAD.indexOf(tasks[best].status) ? i : best), 0)];
  return {
    ...lead,
    percent: lead.percent === null ? null : Math.round(tasks.reduce((n, t) => n + (t.status === 'ready' ? 100 : t.progress), 0) / tasks.length),
    actions: [...new Set(all.flatMap((d) => d.actions))].filter((a) => a !== 'play').sort((a, b) => Number(a === 'remove') - Number(b === 'remove')),
  };
}
