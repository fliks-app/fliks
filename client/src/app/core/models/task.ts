import type { MediaProgressSubject } from '../services/sse.service';

export type TaskState = 'queued' | 'running' | 'paused' | 'done' | 'failed' | 'cancelled' | 'skipped';
/** States of a task still going, and of one that ended. */
export const ACTIVE_STATES: readonly TaskState[] = ['queued', 'running', 'paused'];
export const ENDED_STATES: readonly TaskState[] = ['done', 'failed', 'cancelled', 'skipped'];
export type TaskOrigin = 'scheduled' | 'manual' | 'download' | 'library' | 'playback' | 'boot' | 'system' | 'watch';

/** A translation key with its parameters, as the server sends labels, steps, reasons and errors. */
export interface TaskText {
  key: string;
  params?: Record<string, string | number>;
}

export interface TaskCan {
  stop: boolean;
  stopReason?: TaskText;
  pause: boolean;
  resume: boolean;
  prioritize: boolean;
  retry: boolean;
  interrupt: boolean;
}

/** `GET /api/tasks` row; `origin` only on a root, `children` only on a live root or a detail. */
export interface TaskRow {
  id: number;
  kind: string;
  category: string;
  label: TaskText;
  subject?: MediaProgressSubject;
  state: TaskState;
  held: boolean;
  phase?: string;
  progress?: { current: number; total?: number; unit?: string };
  step?: TaskText;
  waitReason?: TaskText;
  retryAt?: string;
  lastError?: TaskText;
  error?: TaskText;
  summary?: TaskText;
  origin?: { kind: TaskOrigin; userId?: number; userName?: string; device?: string; ref?: Record<string, unknown> };
  parentId?: number;
  rootId: number;
  exempt: boolean;
  attempt: number;
  priority: number;
  failedDescendants: number;
  activeDescendants: number;
  childCount: number;
  children?: TaskRow[];
  ancestors?: number[];
  executor?: { kind: 'engine' | 'worker'; name: string; device?: { kind: 'cpu' | 'gpu' } };
  createdAt: string;
  startedAt?: string;
  endedAt?: string;
  stoppedBy?: { userId: number; userName?: string };
  retriedBy?: number;
  retryOf?: number;
  stopNote?: TaskText;
  can: TaskCan;
}

export interface TaskPause {
  active: boolean;
  since: string | null;
  until: string | null;
  exempt: string[];
  finishing: TaskRow[];
}

export interface TaskPage {
  data: TaskRow[];
  total: number;
  counts: Record<string, number>;
  paused: TaskPause;
}

export interface TaskSummary {
  playbacks: number;
  downloadsAwaitingImport: number;
  failuresSince: number;
  paused: { active: boolean; since: string | null; until: string | null };
}

export interface TaskRun {
  state: TaskState;
  endedAt?: string;
  durationMs?: number;
  error?: TaskText;
}

export interface TaskSchedule {
  name: string;
  label: TaskText;
  category: string;
  cadence: { cron: string } | { intervalMinutes: number };
  enabled: boolean;
  nextRun?: string;
  lastRun?: TaskRun;
  activeTaskId?: number;
  runsUnderPause: boolean;
}

export interface TaskOnDemand {
  name: string;
  label: TaskText;
  lastRun?: TaskRun;
  activeTaskId?: number;
}

export type TaskAction = 'stop' | 'pause' | 'resume' | 'prioritize' | 'retry' | 'interrupt';

export interface TaskQuery {
  view: 'live' | 'flat' | 'history';
  category?: string;
  exclude?: string;
  state?: string;
  origin?: string;
  q?: string;
  scheduled?: boolean;
  page?: number;
  limit?: number;
}
