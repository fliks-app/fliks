import type { QoeSample } from '../playback-engine/playback-engine';
import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { ServerConfigService } from '../server-config.service';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import { AuthService } from '../auth.service';

export interface LiveChannel {
  id: number;
  name: string;
  number: number;
  logoPath: string | null;
  groupName: string | null;
  favorite: boolean;
  hidden: boolean;
  /** Records into the restricted library; absent from a server without recordings. */
  restricted?: boolean;
  /** Present on guide responses; absent elsewhere. */
  guideChannelId?: string | null;
}

export interface LiveProgram {
  id: number;
  guideChannelId: string;
  startsAt: string;
  endsAt: string;
  title: string;
  subtitle: string | null;
  description: string | null;
  categories: string[];
  iconUrl: string | null;
  seasonNumber: number | null;
  episodeNumber: number | null;
  isNew: boolean;
  isLive: boolean;
  rating: string | null;
  year: number | null;
}

export interface OnNowEntry {
  channel: LiveChannel;
  now: LiveProgram | null;
  next: LiveProgram | null;
}

export interface OnNowPage {
  entries: OnNowEntry[];
  page: number;
  pageSize: number;
  total: number;
}

export interface GuidePage {
  channels: LiveChannel[];
  /** Keyed by guide channel id; what servers before `channelPrograms` send. */
  programs: Record<string, LiveProgram[]>;
  /** Keyed by channel id, each channel's own `guideShiftMinutes` applied. */
  channelPrograms?: Record<string, LiveProgram[]>;
  page: number;
  pageSize: number;
  total: number;
}

export interface PlayRequestBody {
  directPlay?: boolean;
  maxBitrateBps?: number;
  useTs?: boolean;
}

export interface PlaySession {
  sessionId: string;
  channelId: number;
  channelName: string;
  url: string;
  mode: 'direct' | 'remux' | 'transcode';
  isLive: true;
  dvrWindowSeconds: number;
  segmentSeconds: number;
}

export interface ChannelPrefsBody {
  favorite?: boolean;
  hidden?: boolean;
}

export interface AdminSource {
  id: number;
  name: string;
  kind: 'm3u' | 'xtream';
  url: string;
  username: string | null;
  userAgent: string | null;
  referer: string | null;
  maxStreams: number;
  refreshIntervalHours: number;
  enabled: boolean;
  lastSyncAt: string | null;
  lastSyncStatus: string | null;
  lastSyncError: string | null;
  lastAdultGuardError: string | null;
  channelCount: number;
  /** Below: reported by the provider panel. Absent until that lands server-side. */
  accountStatus?: string | null;
  expiresAt?: string | null;
  /** False when `maxStreams` came from the panel rather than from an admin,
   *  which is what makes the field read-only until they take it over. */
  maxStreamsIsManual?: boolean;
  includeGroupsPattern?: string | null;
  excludeGroupsPattern?: string | null;
}

export interface CreateAdminSourceBody {
  name: string;
  kind: 'm3u' | 'xtream';
  url: string;
  username?: string;
  password?: string;
  userAgent?: string;
  referer?: string;
  maxStreams?: number;
  refreshIntervalHours?: number;
  enabled?: boolean;
  includeGroupsPattern?: string;
  excludeGroupsPattern?: string;
}

export type UpdateAdminSourceBody = Partial<CreateAdminSourceBody>;

export interface TestSourceBody {
  /** Names the saved source being edited, so the server can fall back to its
   *  stored password instead of the blank the form always shows. */
  id?: number;
  kind: 'm3u' | 'xtream';
  url: string;
  username?: string;
  password?: string;
  userAgent?: string;
  referer?: string;
  includeGroupsPattern?: string;
  excludeGroupsPattern?: string;
}

export interface TestSourceResult {
  ok: boolean;
  kind: 'm3u' | 'xtream';
  /** Entries that would become channels: on demand and filtered-out groups excluded. */
  channelCount: number;
  onDemandCount: number;
  groups: { name: string; count: number }[];
  guideUrl: string | null;
  guideUrls: string[];
  /** A self-refreshing link rebuilt from an uploaded file's own entries. */
  playlistUrlFromFile?: string | null;
  /** `null` when the provider didn't report a limit. */
  maxConnections: number | null;
  expiresAt: string | null;
  accountStatus: string | null;
  suggestion?: {
    suggestedKind: 'xtream';
    baseUrl: string;
    username: string;
    password: string;
  };
  error?: string;
}

export interface AdminChannelStream {
  id: number;
  sourceId: number;
  providerName: string;
  qualityLabel: string | null;
  priority: number;
  lastOkAt: string | null;
  lastError: string | null;
}

export interface AdminChannel {
  id: number;
  name: string;
  number: number;
  groupName: string | null;
  enabled: boolean;
  sourceId: number;
  guideChannelId: string | null;
  guideMatchKind: 'id' | 'name' | 'fuzzy' | 'manual' | null;
  guideShiftMinutes: number;
  lastErrorAt: string | null;
  consecutiveFailures: number;
  streams?: AdminChannelStream[];
}

export interface AdminChannelsPage {
  items: AdminChannel[];
  total: number;
  groups: { name: string; count: number }[];
}

export interface BulkChannelSelection {
  channelIds?: number[];
  group?: string;
  sourceId?: number;
  namePattern?: string;
}

export interface BulkChannelUpdateBody {
  selection: BulkChannelSelection;
  enabled?: boolean;
  groupName?: string;
  startNumber?: number;
}

export interface MergeChannelsBody {
  targetChannelId: number;
  sourceChannelIds: number[];
}

export interface UpdateAdminChannelBody {
  name?: string;
  number?: number;
  groupName?: string;
  enabled?: boolean;
  guideChannelId?: string;
  guideShiftMinutes?: number;
}

export interface GuideSource {
  id: number;
  name: string;
  kind: 'xmltv' | 'source';
  url: string | null;
  sourceId: number | null;
  refreshIntervalHours: number;
  timezoneOffsetMinutes: number;
  enabled: boolean;
  lastSyncAt: string | null;
  lastSyncStatus: string | null;
  lastSyncError: string | null;
  programCount: number;
}

export type CreateGuideSourceBody = Omit<
  GuideSource,
  'id' | 'lastSyncAt' | 'lastSyncStatus' | 'lastSyncError' | 'programCount'
>;
export type UpdateGuideSourceBody = Partial<CreateGuideSourceBody>;

export interface GuideMatchReport {
  total: number;
  byKind: { id: number; name: number; fuzzy: number; manual: number };
  unmatched: { channelId: number; name: string }[];
  candidates: { id: string; displayName: string; guideSourceId: number }[];
}

export interface RestrictedGroup {
  name: string;
  /** Still matches the server's automatic adult-content pattern. */
  automatic: boolean;
  /** ISO date it first went missing from a full, successful sync; null while seen. */
  vanishedSince: string | null;
  /** ISO date its access is dropped if it stays missing; null while seen. */
  cleanupAt: string | null;
}

export interface LiveTvUserAccess {
  id: number;
  username: string;
  groups: string[];
  /** Account manages Live TV itself: sees every restricted group, computed server-side from the same permission list as the access check. */
  hasFullAccess: boolean;
}

export interface RestrictedGroupsView {
  groups: RestrictedGroup[];
  /** Auto-matched groups an admin deliberately unrestricted: no longer in
   *  `groups`, but the next sync won't re-add them either. */
  exempt: string[];
}

export interface SetUserGroupGrantsResult {
  groups: string[];
  /** Requested names that don't name a currently-restricted group: never granted. */
  ignored: string[];
}

export type LibraryState = 'ok' | 'unset' | 'no_access';
export type RecordingKind = 'series' | 'movie';

export interface RecordingStatus {
  series: LibraryState;
  movie: LibraryState;
  restricted: LibraryState;
  /** False when the guide never marks a programme new. */
  newFlag: boolean;
}

export interface RecordingPlan {
  status: 'ok' | 'trimmed' | 'conflict';
  startsAt: string;
  endsAt: string;
  with: { id: number; title?: string; startsAt: string; endsAt: string }[];
}

export interface Recording {
  id: number;
  channelId: number | null;
  channelName: string;
  title: string;
  subtitle: string | null;
  seasonNumber: number | null;
  episodeNumber: number | null;
  mediaType: RecordingKind;
  startsAt: string;
  endsAt: string;
  padBefore: number;
  padAfter: number;
  state: 'scheduled' | 'recording' | 'importing' | 'done' | 'failed' | 'cancelled';
  reason: string | null;
  mediaId: number | null;
  mediaFileId: number | null;
  plan?: RecordingPlan;
  mine: boolean;
  ruleId?: number;
  can: { edit: boolean; stop: boolean; delete: boolean; retry: boolean };
}

/** Options of a recording and of a rule; an absent one keeps the server's default. */
export interface RecordingOptions {
  mediaType?: RecordingKind;
  padBefore?: number;
  padAfter?: number;
  anyChannel?: boolean;
  newOnly?: boolean;
  keepLast?: number | null;
  deleteWatched?: boolean;
  enabled?: boolean;
}

export interface RecordingRule {
  id: number;
  mine: boolean;
  anyChannel: boolean;
  channelId: number | null;
  channelName: string | null;
  title: string;
  mediaType: RecordingKind;
  newOnly: boolean;
  padBefore: number;
  padAfter: number;
  keepLast: number | null;
  deleteWatched: boolean;
  enabled: boolean;
  upcoming: Recording[];
}

/** Drops undefined/empty values. `HttpClient` stringifies every remaining key as a query param. */
function queryParams(
  obj: Record<string, string | number | boolean | undefined>,
): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(obj)) {
    if (value !== undefined && value !== '') out[key] = String(value);
  }
  return out;
}

/** The server answers 202 and syncs on; the page follows `command.completed`. */
const RESPOND_ASYNC = { Prefer: 'respond-async' };

@Injectable({ providedIn: 'root' })
export class LiveTvApiService {
  private readonly http = inject(HttpClient);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly auth = inject(AuthService);
  private readonly serverVersion = inject(ServerVersionService);

  // ── User routes ──

  /** The groups of the visible lineup; a server before `SERVER_SINCE.liveTvGroups` has them only in the channel list. */
  async getChannelGroups(): Promise<string[]> {
    if (await this.serverVersion.supportsWhenKnown(SERVER_SINCE.liveTvGroups)) {
      return firstValueFrom(this.http.get<string[]>('/api/livetv/channels/groups'));
    }
    const channels = await firstValueFrom(this.http.get<LiveChannel[]>('/api/livetv/channels'));
    return [...new Set(channels.flatMap((c) => (c.groupName ? [c.groupName] : [])))].sort();
  }

  /** Whether the signed-in user has any channel. Silent on failure: it only gates a nav entry. */
  getStatus() {
    return firstValueFrom(
      this.http.get<{ available: boolean; recording?: RecordingStatus }>('/api/livetv/status', {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  /** The whole visible lineup, unpaged, favorites first then number: the order of `on-now`. */
  getChannels() {
    return firstValueFrom(this.http.get<LiveChannel[]>('/api/livetv/channels'));
  }

  getOnNow(opts: { page?: number; pageSize?: number; group?: string; query?: string } = {}) {
    return firstValueFrom(
      this.http.get<OnNowPage>('/api/livetv/channels/on-now', {
        params: queryParams(opts),
      }),
    );
  }

  getGuide(opts: {
    from: string;
    to: string;
    group?: string;
    favoritesOnly?: boolean;
    page?: number;
    pageSize?: number;
  }) {
    return firstValueFrom(
      this.http.get<GuidePage>('/api/livetv/guide', { params: queryParams(opts) }),
    );
  }

  /** The 409 capacity case needs the source name/limit for a custom toast, so the
   *  caller reports its own errors instead of the generic interceptor message. */
  play(channelId: number, body: PlayRequestBody = {}) {
    return firstValueFrom(
      this.http.post<PlaySession>(`/api/livetv/channels/${channelId}/play`, body, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  /** Stores a playlist file on the server and answers the location to use as
   *  the source's URL. Avoids the container-path trap of typing a host path. */
  uploadPlaylist(file: File) {
    const body = new FormData();
    body.append('file', file);
    return firstValueFrom(
      this.http.post<{ location: string }>('/api/livetv/admin/sources/playlist', body),
    );
  }

  /** Live player heartbeat; the server only reads its optional `qoe` block. */
  heartbeat(sessionId: string, qoe: QoeSample, state: 'playing' | 'paused') {
    return firstValueFrom(this.http.put<void>(`/api/livetv/sessions/${sessionId}/state`, { qoe, state }));
  }

  stopSession(sessionId: string) {
    return firstValueFrom(this.http.delete<void>(`/api/livetv/sessions/${sessionId}`));
  }

  /** Release path for a page going away, where an Angular request is dropped and the provider connection waits out its idle timer (409 on the next tune).
   *  Bypasses HttpClient, so the URL and Bearer header are resolved here. */
  stopSessionOnUnload(sessionId: string): void {
    const path = `/api/livetv/sessions/${sessionId}`;
    const url = this.serverConfig.isNative ? this.serverConfig.resolveUrl(path) : path;
    const token = this.serverConfig.isNative ? this.auth.accessToken : null;
    void fetch(url, {
      method: 'DELETE',
      keepalive: true,
      credentials: 'include',
      headers: token ? { Authorization: `Bearer ${token}` } : undefined,
    }).catch(() => {});
  }

  setPrefs(channelId: number, body: ChannelPrefsBody) {
    return firstValueFrom(this.http.put<void>(`/api/livetv/channels/${channelId}/prefs`, body));
  }

  // ── Recordings ──

  listRecordings() {
    return firstValueFrom(this.http.get<{ items: Recording[] }>('/api/livetv/recordings'));
  }

  /** The caller words its own refusals (library unset or closed). */
  record(channelId: number, startsAt: string, options: RecordingOptions) {
    return firstValueFrom(
      this.http.post<Recording>(
        '/api/livetv/recordings',
        { channelId, startsAt, ...options },
        { context: new HttpContext().set(SKIP_ERROR_TOAST, true) },
      ),
    );
  }

  updateRecording(id: number, body: Pick<RecordingOptions, 'padBefore' | 'padAfter'>) {
    return firstValueFrom(this.http.patch<Recording>(`/api/livetv/recordings/${id}`, body));
  }

  stopRecording(id: number) {
    return firstValueFrom(this.http.post<Recording>(`/api/livetv/recordings/${id}/stop`, {}));
  }

  retryRecording(id: number) {
    return firstValueFrom(this.http.post<Recording>(`/api/livetv/recordings/${id}/retry`, {}));
  }

  deleteRecording(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/livetv/recordings/${id}`));
  }

  listRecordingRules() {
    return firstValueFrom(this.http.get<{ items: RecordingRule[] }>('/api/livetv/recording-rules'));
  }

  createRecordingRule(channelId: number, startsAt: string, options: RecordingOptions) {
    return firstValueFrom(
      this.http.post<RecordingRule>(
        '/api/livetv/recording-rules',
        { channelId, startsAt, ...options },
        { context: new HttpContext().set(SKIP_ERROR_TOAST, true) },
      ),
    );
  }

  updateRecordingRule(id: number, body: RecordingOptions) {
    return firstValueFrom(this.http.patch<RecordingRule>(`/api/livetv/recording-rules/${id}`, body));
  }

  deleteRecordingRule(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/livetv/recording-rules/${id}`));
  }

  // ── Admin: sources ──

  listSources() {
    return firstValueFrom(this.http.get<AdminSource[]>('/api/livetv/admin/sources'));
  }

  createSource(body: CreateAdminSourceBody) {
    return firstValueFrom(this.http.post<AdminSource>('/api/livetv/admin/sources', body));
  }

  updateSource(id: number, body: UpdateAdminSourceBody) {
    return firstValueFrom(this.http.patch<AdminSource>(`/api/livetv/admin/sources/${id}`, body));
  }

  deleteSource(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/livetv/admin/sources/${id}`));
  }

  /** A failed test renders inline with its own detail, so the generic toast would be noise. */
  testSource(body: TestSourceBody) {
    return firstValueFrom(
      this.http.post<TestSourceResult>('/api/livetv/admin/sources/test', body, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  syncSource(id: number) {
    return firstValueFrom(
      this.http.post<void>(`/api/livetv/admin/sources/${id}/sync`, {}, { headers: RESPOND_ASYNC }),
    );
  }

  // ── Admin: channels ──

  listAdminChannels(opts: {
    sourceId?: number;
    group?: string;
    enabled?: boolean;
    query?: string;
    page?: number;
    pageSize?: number;
  }) {
    return firstValueFrom(
      this.http.get<AdminChannelsPage>('/api/livetv/admin/channels', { params: queryParams(opts) }),
    );
  }

  bulkUpdateChannels(body: BulkChannelUpdateBody) {
    return firstValueFrom(this.http.patch<void>('/api/livetv/admin/channels/bulk', body));
  }

  mergeChannels(body: MergeChannelsBody) {
    return firstValueFrom(this.http.post<void>('/api/livetv/admin/channels/merge', body));
  }

  updateChannel(id: number, body: UpdateAdminChannelBody) {
    return firstValueFrom(this.http.patch<AdminChannel>(`/api/livetv/admin/channels/${id}`, body));
  }

  // ── Admin: guide ──

  listGuideSources() {
    return firstValueFrom(this.http.get<GuideSource[]>('/api/livetv/admin/guide-sources'));
  }

  createGuideSource(body: CreateGuideSourceBody) {
    return firstValueFrom(this.http.post<GuideSource>('/api/livetv/admin/guide-sources', body));
  }

  updateGuideSource(id: number, body: UpdateGuideSourceBody) {
    return firstValueFrom(
      this.http.patch<GuideSource>(`/api/livetv/admin/guide-sources/${id}`, body),
    );
  }

  deleteGuideSource(id: number) {
    return firstValueFrom(this.http.delete<void>(`/api/livetv/admin/guide-sources/${id}`));
  }

  syncGuideSource(id: number) {
    return firstValueFrom(
      this.http.post<void>(`/api/livetv/admin/guide-sources/${id}/sync`, {}, { headers: RESPOND_ASYNC }),
    );
  }

  getMatchReport() {
    return firstValueFrom(this.http.get<GuideMatchReport>('/api/livetv/admin/guide/match-report'));
  }

  // ── Admin: access ──

  getRestrictedGroups() {
    return firstValueFrom(
      this.http.get<RestrictedGroupsView>('/api/livetv/admin/access/restricted-groups'),
    );
  }

  setRestrictedGroups(groups: string[]) {
    return firstValueFrom(
      this.http.put<string[]>('/api/livetv/admin/access/restricted-groups', { groups }),
    );
  }

  listUserAccess() {
    return firstValueFrom(this.http.get<LiveTvUserAccess[]>('/api/livetv/admin/access/users'));
  }

  setUserGroupGrants(userId: number, groups: string[]) {
    return firstValueFrom(
      this.http.put<SetUserGroupGrantsResult>(`/api/livetv/admin/access/users/${userId}`, {
        groups,
      }),
    );
  }
}
