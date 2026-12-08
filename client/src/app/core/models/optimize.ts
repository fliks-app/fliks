/** Library optimization: wire types of `server/crates/server/src/optimize` (profile document, preview, difference). */

import type { MediaFileInfo } from '../services/api/media.service';
import type { TaskText } from './task';
import type { MediaType } from '../enums/media-type.enum';
import type { TranslateService } from '@ngx-translate/core';
import { formatBytes } from '../utils/format-bytes';
import { episodeLabel } from '../services/download-manager.service';

export type CodecChoice = 'auto' | 'hevc' | 'av1';
export type Goal = 'space' | 'compatibility';
export type Quality = 'small' | 'balanced' | 'faithful';
export type MaxResolution = 'source' | '2160' | '1080' | '720';
export type TooSlow = 'hardware' | 'skip';
export type Incompatible = 'keep' | 'add' | 'replace';
export type ImageSubs = 'keep' | 'drop' | 'ocr_then_drop';
export type Container = 'keep' | 'mkv' | 'mp4';
export type Vmaf = 'auto' | 'on' | 'off';
export type OptimizeLevel = 'metadata' | 'remux' | 'reencode';
export type TrackKind = 'audio' | 'subtitle';
export type PresetKey = 'balanced' | 'cleanup_only' | 'direct_playback';

export interface ProfileDocument {
  eligible: { min_age_days: number; skip_hardlinked: boolean };
  video: {
    enabled: boolean;
    when: {
      codec: string[];
      min_bitrate: number | null;
      only_if_transcoding_here: boolean;
      skip_hdr10plus_dv: boolean;
    };
    codec: CodecChoice;
    goal: Goal;
    quality: Quality;
    max_resolution: MaxResolution;
    prefer_software: boolean;
    software_max_hours: number;
    too_slow: TooSlow;
    crop_in_file: boolean;
  };
  audio: {
    languages: string[];
    drop_other_languages: boolean;
    drop: string[];
    default: string[];
    reorder: boolean;
    incompatible: Incompatible;
  };
  subtitles: {
    languages: string[];
    drop_other_languages: boolean;
    image: ImageSubs;
    reorder: boolean;
  };
  file: { clean: boolean; container: Container; rename_tokens: boolean };
  guards: { min_savings_pct: number; vmaf_sample: Vmaf };
}

export interface OptimizeProfile {
  id: number;
  name: string;
  document: ProfileDocument;
  libraryCount: number;
  createdAt: string;
  updatedAt: string;
}

export interface OptimizeProfileBody {
  name: string;
  document: ProfileDocument;
}

export interface OptimizePreset {
  key: PresetKey;
  document: ProfileDocument;
}

/** The editor's four format choices, as `video.codec` + `video.goal`. */
export type FormatChoice = 'most_compact' | 'playable_everywhere' | 'hevc' | 'av1';

export function formatChoice(v: ProfileDocument['video']): FormatChoice {
  if (v.codec === 'hevc') return 'hevc';
  if (v.codec === 'av1') return 'av1';
  return v.goal === 'compatibility' ? 'playable_everywhere' : 'most_compact';
}

export function applyFormatChoice(v: ProfileDocument['video'], c: FormatChoice): void {
  v.codec = c === 'hevc' ? 'hevc' : c === 'av1' ? 'av1' : 'auto';
  if (c === 'most_compact') v.goal = 'space';
  if (c === 'playable_everywhere') v.goal = 'compatibility';
}

export interface PerLevel {
  metadata: number;
  remux: number;
  reencode: number;
}

export interface OptimizePreview {
  files: number;
  conform: number;
  skippedContainer: number;
  withDifference: number;
  perLevel: PerLevel;
  /** Source bytes per level: the base of a savings estimate. */
  bytes: PerLevel;
  durationSeconds: PerLevel;
  removed: { kind: TrackKind; language: string | null; count: number }[];
  ocr: number;
  warnings: Record<string, number>;
}

export interface OptimizeSummary {
  profileId: number | null;
  filesWithDifference: number;
  computedAt: string;
}

export type DropReason =
  | 'commentary'
  | 'audio_description'
  | 'language'
  | 'image_subtitle'
  | 'replaced';

export type Change =
  | {
      type: 'reencode';
      codec: string;
      bitDepth: number;
      crop: unknown;
      maxHeight: number | null;
      cropOnly: boolean;
    }
  | {
      type: 'drop';
      kind: TrackKind;
      streamIndex: number;
      language: string | null;
      reason: DropReason;
    }
  | { type: 'ocr'; streamIndex: number }
  | { type: 'addAudio'; sourceStream: number }
  | { type: 'reorder'; kind: TrackKind }
  | { type: 'default'; streamIndex: number }
  | { type: 'language'; kind: TrackKind; streamIndex: number; code: string }
  | { type: 'flags'; kind: TrackKind; streamIndex: number }
  | { type: 'title'; kind: TrackKind; streamIndex: number }
  | { type: 'statisticsTags' }
  | { type: 'hvc1' }
  | { type: 'container'; to: string }
  | { type: 'rename' };

export type Warning =
  | { type: 'noAudioWouldRemain' }
  | { type: 'noLanguageMatch' }
  | { type: 'profileSubtitleKept'; language: string }
  | { type: 'losslessReplaced'; streamIndex: number }
  | { type: 'videoCopied'; reason: string };

/** What one file would go through; `status` discriminates. */
export type FileOutcome =
  | { status: 'excluded'; why: string }
  | { status: 'skipped'; why: 'container' }
  | { status: 'conform'; warnings: Warning[] }
  | { status: 'diff'; level: OptimizeLevel; changes: Change[]; warnings: Warning[] };

export const CHANGE_GROUPS = ['video', 'audio', 'subtitles', 'file'] as const;
export type ChangeGroup = (typeof CHANGE_GROUPS)[number];

/** A translation key and its params. */
export interface ChangeLine {
  group: ChangeGroup;
  key: string;
  params: Record<string, unknown>;
}

/** Position of an ffprobe stream among the tracks of its kind, counted from 1 (the absolute index counts the video too). */
export type Ordinal = (kind: TrackKind, streamIndex: number) => number | string;

export function trackOrdinal(info: MediaFileInfo | null | undefined): Ordinal {
  return (kind, streamIndex) => {
    const list = kind === 'audio' ? info?.audio : info?.subtitles;
    const pos = list?.findIndex((t) => t.streamIndex === streamIndex) ?? -1;
    return pos >= 0 ? pos + 1 : '?';
  };
}

export function changeLine(c: Change, track: Ordinal): ChangeLine {
  const k = (t: string) => `settings.optimize.change.${t}`;
  const of = (kind: TrackKind): ChangeGroup => (kind === 'audio' ? 'audio' : 'subtitles');
  switch (c.type) {
    case 'reencode':
      return {
        group: 'video',
        key: k(c.cropOnly ? 'reencode_crop' : 'reencode'),
        params: { codec: c.codec.toUpperCase(), depth: c.bitDepth, height: c.maxHeight ?? '' },
      };
    case 'drop':
      return {
        group: of(c.kind),
        key: k(`drop_${c.reason}`),
        params: { n: track(c.kind, c.streamIndex), language: c.language ?? '?' },
      };
    case 'ocr':
      return { group: 'subtitles', key: k('ocr'), params: { n: track('subtitle', c.streamIndex) } };
    case 'addAudio':
      return { group: 'audio', key: k('add_audio'), params: { n: track('audio', c.sourceStream) } };
    case 'reorder':
      return { group: of(c.kind), key: k('reorder'), params: {} };
    case 'default':
      return { group: 'audio', key: k('default'), params: { n: track('audio', c.streamIndex) } };
    case 'language':
      return {
        group: of(c.kind),
        key: k('language'),
        params: { n: track(c.kind, c.streamIndex), code: c.code },
      };
    case 'flags':
      return { group: of(c.kind), key: k('flags'), params: { n: track(c.kind, c.streamIndex) } };
    case 'title':
      return { group: of(c.kind), key: k('title'), params: { n: track(c.kind, c.streamIndex) } };
    case 'statisticsTags':
      return { group: 'file', key: k('statistics_tags'), params: {} };
    case 'hvc1':
      return { group: 'file', key: k('hvc1'), params: {} };
    case 'container':
      return { group: 'file', key: k('container'), params: { to: c.to.toUpperCase() } };
    case 'rename':
      return { group: 'file', key: k('rename'), params: {} };
  }
}

/** The changes sorted into their groups, empty groups left out. */
export function groupedChanges(changes: Change[], track: Ordinal) {
  const all = changes.map((c) => changeLine(c, track));
  return CHANGE_GROUPS.map((g) => ({ group: g, items: all.filter((l) => l.group === g) })).filter(
    (g) => g.items.length > 0,
  );
}

export function warningLine(w: Warning): { key: string; params: Record<string, unknown> } {
  const k = (t: string) => `settings.optimize.warning.${t}`;
  switch (w.type) {
    case 'noAudioWouldRemain':
      return { key: k('no_audio'), params: {} };
    case 'noLanguageMatch':
      return { key: k('no_language_match'), params: {} };
    case 'profileSubtitleKept':
      return { key: k('profile_subtitle'), params: { language: w.language } };
    case 'losslessReplaced':
      return { key: k('lossless'), params: { n: w.streamIndex + 1 } };
    case 'videoCopied':
      return { key: k(`video_copied.${w.reason}`), params: {} };
  }
}

export type OriginalPolicy = 'trash' | 'keep' | 'delete';

/** `GET/PUT /api/optimize/settings`; `window` minutes are since local midnight. */
export interface OptimizeSettings {
  window: { startMin: number; endMin: number } | null;
  optimizeOriginal: OriginalPolicy;
  trashRetentionDays: number;
  trashMinFreeGb: number;
  deviceMaxJobs: Record<string, number>;
  gpuPlaybackBeforePause: number;
  /** Per device id: overrides `gpuPlaybackBeforePause` for that device. */
  deviceGpuPlaybackBeforePause: Record<string, number>;
  cpuWeight: number;
  verifyIntervalDays: number;
  verifyBatch: number;
  /** Read only: the PUT ignores it, pause and resume have their own routes. */
  paused?: boolean;
}

export interface LevelLeft {
  jobs: number;
  playSeconds: number;
  estimateSeconds: number | null;
}

export interface QueueEstimate {
  perLevel: Partial<Record<OptimizeLevel, LevelLeft>>;
  /** Null while a level with jobs has no history yet. */
  etaSeconds: number | null;
  endsAt: string | null;
  /** Why the queue makes no progress; the ETA is null then. */
  suspended?: 'paused' | 'global_pause' | 'no_worker';
}

export interface QueueStatus {
  paused: boolean;
  /** Inside the time window (or none): new leases may start. */
  open: boolean;
  /** Every task type is paused, not only the optimization. */
  globalPause?: boolean;
  /** No worker is connected to take a job. */
  noWorker?: boolean;
  counts: Record<string, number>;
  estimate: QueueEstimate;
}

export type JobState =
  | 'queued'
  | 'leased'
  | 'staged'
  | 'committing'
  | 'done'
  | 'failed'
  | 'skipped'
  | 'cancelled';

export type PauseReason =
  | 'session'
  | 'cooldown'
  | 'gpu_playback'
  | 'cpu_playback'
  | 'background'
  | 'device_limit'
  | 'cool_off'
  | 'unknown';

export interface OptimizeJob {
  id: number;
  kind: string;
  mediaFileId: number | null;
  state: JobState;
  priority: number;
  attempt: number;
  failures: number;
  progress: number;
  /** No run progresses: it yields its slot or waits for one. */
  paused: boolean;
  /** Why it is paused; absent from an older server. */
  pauseReason?: PauseReason;
  /** `upload`: the output is being sent to the server, `uploaded` is the 0-1 fraction done. */
  stage?: 'upload';
  uploaded?: number;
  workerId: string | null;
  deviceId: string | null;
  /** While leased: the device the job runs on when it is not `deviceId` (a GPU encode redone on the CPU). */
  runsOn: string | null;
  error: {
    class?: string;
    message?: string;
    stderr?: string;
    worker?: string;
    device?: string;
    /** Consecutive `busy` answers. */
    repeat?: number;
    /** Bytes a `nospace` job needed and the directory had free. */
    need?: number;
    free?: number;
  } | null;
  /** Why a queued job does not start: a translation key and its params. */
  waitReason?: TaskText | null;
  retryAt?: string | null;
  /** The original can be put back: a backup is kept and no restore ran or was purged. */
  restorable: boolean;
  inPath: string | null;
  inSize: number | null;
  outSize: number | null;
  title: string | null;
  /** Of the episode the file belongs to; null for any other file. */
  seasonNumber?: number | null;
  episodeNumber?: number | null;
  mediaId: number | null;
  mediaType: MediaType | null;
  libraryId: number | null;
  level: OptimizeLevel | null;
  codec: string | null;
  durationSeconds: number | null;
  createdAt: string;
  updatedAt: string;
}

/** The job's title, `S01E02` appended for an episode file, else its path. */
export function jobTitle(
  j: Pick<OptimizeJob, 'title' | 'inPath' | 'seasonNumber' | 'episodeNumber'>,
): string {
  const t = j.title ?? j.inPath ?? '';
  return j.seasonNumber != null && j.episodeNumber != null
    ? `${t} · ${episodeLabel(j.seasonNumber, j.episodeNumber)}`
    : t;
}

/** The device a job runs on now. */
export function jobDevice(j: Pick<OptimizeJob, 'runsOn' | 'deviceId'>): string | null {
  return j.runsOn ?? j.deviceId;
}

export type EncodeOutcome = 'done' | 'skipped' | 'failed';

/** `GET /api/optimize/encodes` row: a finished job row, its `state` named `outcome`. */
export type EncodeRow = Omit<OptimizeJob, 'state'> & {
  outcome: EncodeOutcome;
  finishedAt: string;
  /** The job the encode came from: `id` is the encode's, the retry route takes this one. */
  jobId?: number;
};

/** What a job or an encode does to its file (job and encode detail routes). */
export interface OptimizeJobDetail {
  /** Null on a job queued before the diff was kept. */
  diff: { changes: Change[]; warnings: Warning[] } | null;
  /** Probe at queueing. */
  source: (MediaFileInfo & { formatName?: string }) | null;
  /** Probe of the output, once encoded. */
  output: (MediaFileInfo & { formatName?: string }) | null;
  /** A planned re-encode whose video was copied reports `remux`. */
  doneLevel: OptimizeLevel | null;
  copyReason: string | null;
  cpuFallback: boolean;
  /** The failure that sent the encode to the CPU. */
  cpuFallbackReason: string | null;
  /** Video savings the engine's test encode predicted and the encode reached, in percent. */
  sampledSavingsPct: number | null;
  savingsPct: number | null;
  /** Lowest mean SSIM of the output's check windows. */
  ssim: number | null;
  startedAt: string | null;
  encodedAt: string | null;
  finishedAt: string | null;
}

export interface WorkerDevice {
  id: string;
  name?: string;
  encoders: string[];
  decoders: string[];
  maxJobs: number;
}

export interface DeviceLoad {
  leased: number;
  running: number;
  paused: number;
}

export interface OptimizeWorker {
  instance: string;
  /** Token name; null for the server's own engine. */
  name?: string | null;
  online?: boolean;
  /** Per device id: the counts the queue's cap check reads. */
  load?: Record<string, DeviceLoad>;
  engineVersion: string;
  tokenId: number | null;
  /** ISO time of the worker's last hello, lease or heartbeat. */
  lastSeenAt: string;
  devices: WorkerDevice[];
  /** Takes karaoke separation jobs now. */
  karaoke: boolean;
  /** Prefix of its scoped `deviceMaxJobs` keys: `local` or `t<tokenId>`. */
  scope: string;
  /** Per device id: the cap its leases apply, 0 = no encode. */
  maxJobs: Record<string, number>;
  /** It could not open a file: takes no job until it restarts or its token changes. */
  blocked: boolean;
  /** Its engine cannot read from the worker URL or runs another version than the front: leased nothing. */
  needsUpdate?: boolean;
  /** Per device id: why it takes no new job now. */
  notReady?: Record<string, { reason: PauseReason; since: string }>;
}

export interface PathMapping {
  from: string;
  to: string;
}

export type WorkerPathAccess = 'none' | 'shared';

export type WorkerRole = 'jobs' | 'playback' | 'both';

export type NodeState =
  | 'connecting'
  | 'up'
  | 'updating'
  | 'down'
  | 'unauthorized'
  | 'incompatible'
  | 'misconfigured';

export interface NodeUpdate {
  target: string;
  state: 'downloading' | 'off' | 'failed' | 'unavailable';
  reason?: string;
}

export interface NodeDevice {
  id: string;
  name?: string;
  hwAccel: string;
  encoders: string[];
  playbackReads: number;
  saturated: boolean;
  usable: boolean;
}

/** The front engine's view of a playback node (`GET /v1/nodes` entry without its URL). */
export interface NodeStatus {
  id: string;
  name: string;
  state: NodeState;
  error?: string;
  engineVersion?: string;
  instanceId?: string;
  lastContactMs?: number;
  update?: NodeUpdate;
  /** The front's own counts: the only ones there are. */
  sessions: number;
  transcodes: number;
  maxSessions?: number;
  maxTranscodes?: number;
  cacheUsedBytes?: number;
  devices: NodeDevice[];
  cpu?: { playbackRuns: number; ffmpegSlots: number; saturated: boolean };
}

/** Host-local settings the front pushes to the node; an absent key keeps the node's own default. */
export interface NodeSettings {
  ffmpegSlots?: number;
  gpuRenderNode?: string;
  openclDevice?: string;
  ortThreads?: number;
  cacheMaxBytes?: number;
  cacheTtlMs?: number;
  optimizePauseRestart?: boolean;
  jobMinFreeBytes?: number;
}

export interface WorkerToken {
  id: number;
  name: string;
  enabled: boolean;
  pathAccess: WorkerPathAccess;
  pathMappings: PathMapping[];
  role: WorkerRole;
  playbackUrl: string | null;
  maxSessions: number | null;
  maxTranscodes: number | null;
  nodeSettings: NodeSettings;
  /** Null for a `jobs` token and while the front engine is down. */
  node: NodeStatus | null;
  createdAt: string;
  lastSeenAt: string | null;
}

/** The creation answer: the plaintext token is shown once. */
export interface IssuedWorkerToken extends WorkerToken {
  token: string;
}

export interface WorkerTokenPatch {
  name?: string;
  enabled?: boolean;
  pathAccess?: WorkerPathAccess;
  pathMappings?: PathMapping[];
  role?: WorkerRole;
  playbackUrl?: string | null;
  maxSessions?: number | null;
  maxTranscodes?: number | null;
  nodeSettings?: NodeSettings;
}

export type QueueOutcome =
  | 'queued'
  | 'active'
  | 'missing'
  | 'unprobed'
  | 'nothing_to_do'
  | 'shared'
  | 'stale'
  | 'ocr_pending';

export interface Queued {
  mediaFileId: number;
  outcome: QueueOutcome;
  jobId: number | null;
}

export const LEVELS: OptimizeLevel[] = ['metadata', 'remux', 'reencode'];

/** Bytes a finished job saved; negative when the file grew. */
export function savedBytes(j: Pick<OptimizeJob, 'inSize' | 'outSize'>): number | null {
  return j.inSize != null && j.outSize != null ? j.inSize - j.outSize : null;
}

/** Minutes since midnight to `HH:MM`, and back (null when malformed). */
export function minutesToTime(m: number): string {
  return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}

export function timeToMinutes(t: string): number | null {
  const m = /^(\d{2}):(\d{2})$/.exec(t);
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
}

/** Error classes the server and the engine emit; each has an `optimize.queue.error_class.*` key. */
export const ERROR_CLASSES = [
  'access',
  'busy',
  'cancelled',
  'corrupt',
  'damaged',
  'engine',
  'hardware',
  'io',
  'lease_lost',
  'model',
  'network',
  'nospace',
  'shared',
  'stale',
  'unsupported',
  'verify',
] as const;

/** Translation key of an error class, null for an unknown one. */
export function errorClassKey(c: string | undefined | null): string | null {
  return c && (ERROR_CLASSES as readonly string[]).includes(c) ? `optimize.queue.error_class.${c}` : null;
}

/** The message of a job's error; a `nospace` one reads its byte counts, localized. */
export function errorMessage(e: NonNullable<OptimizeJob['error']>, translate: TranslateService): string | undefined {
  return e.class === 'nospace' && e.need != null && e.free != null
    ? translate.instant('optimize.queue.info.no_space', { need: formatBytes(e.need), free: formatBytes(e.free) })
    : e.message;
}
