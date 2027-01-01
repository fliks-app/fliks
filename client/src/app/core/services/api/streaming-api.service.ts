import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext, type HttpErrorResponse } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import type { StemMode } from '../audio-player/stem-mix';
import { PlaybackAccess } from '../playback/playback-access';
import type { PlaybackSource } from '../playback/playback-source';
import { AccountSource } from '../playback/account-source';
import { ServerConfigService } from '../server-config.service';
import { CastService } from '../cast.service';
import { CacheRead, cacheHeaders } from '../../interceptors/cache.interceptor';
import { API_TIMEOUT_MS, SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import {
  BrowserDeviceProfileService,
  DeviceProfile,
} from '../browser-device-profile.service';
import { SseService } from '../sse.service';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import type { MediaType } from '../../enums/media-type.enum';
import type { Media } from './media.service';
import type { CardAcquisition } from '../../acquisition/acquisition-view';
import type { EdlRange } from '../../utils/edl-policy';
import type { PreRollItem } from '@fliks/plugin-ui';
import type { QoeSample } from '../playback-engine/playback-engine';
import type { QoeEvent } from './qoe-api.service';

const SSE_CONNECTION_HEADER = 'X-Fliks-Sse-Connection';

export type PlayMethod = 'DirectPlay' | 'DirectStream' | 'Transcode';

export interface PlaybackInfoResponse {
  /** Answer to `preRollFirst` when pre-roll items come first: only `preRoll` is set, no session is open. */
  deferred?: boolean;
  /** Where playback starts: the `startAt` sent, else the saved resume point, else 0. */
  startAtSeconds: number;
  mediaFileId: number;
  playMethod: PlayMethod;
  playUrl: string;
  /** The burn-in subtitle id the server could not apply: it opened the session without it, so the pick is cleared. */
  burnInDropped?: number;
  contentType: string;
  transcodeReasons: { flag: string; message: string }[];
  videoCopyStream: boolean;
  audioCopyStream: boolean;
  outputVideoCodec: string;
  outputAudioCodec: string;
  outputContainer: string;
  hwAccel: string;
  tonemapping: boolean;
  /** HDR copied through and tone-mapped by this client (desktop mpv on an SDR
   *  display), so no server-side tone-map ran. */
  clientTonemap?: boolean;
  /** Delivered stream is Dolby Vision-presentable (raw DirectPlay, or a
   *  SUPPLEMENTAL-CODECS remux); false on a transcode, which drops DV. */
  dolbyVision?: boolean;
  /** Tone-map mechanism the backend actually runs; null when no tone-mapping
   *  pass runs on this session. */
  tonemapAlgo?:
    | 'vaapi'
    | 'opencl'
    | 'qsv'
    | 'cuda'
    | 'vulkan'
    | 'videotoolbox'
    | 'cpu'
    | null;
  /** Tone-map curve, set for the `cuda`, `opencl`, `vulkan` and `cpu` paths (the LUTs ignore it). */
  tonemapCurve?: 'hable' | 'mobius' | 'reinhard';
  /** Cibles par rung (transcodage). */
  transcodeBitrateByQuality?: Record<
    string,
    {
      videoBitrateBps: number;
      audioBitrateBps: number;
      /** = BANDWIDTH in master.m3u8 for this variant (video + audio). */
      totalBitrateBps: number;
    }
  >;
  /** BANDWIDTH of the remux variant (DirectStream HLS); server and manifest
   *  carry the same value. */
  remuxMasterBandwidthBps?: number;
  /** Rung the session locked in, as one of the `qualities` ids. Optional: an
   *  older backend doesn't send it, and the selector then keeps its own id. */
  quality?: string;
  /** Server-authoritative quality list (device-aware ladder + Original rule). */
  qualities?: {
    id: string;
    label: string;
    height: number;
    width: number;
    totalBitrateBps: number;
    isRemux: boolean;
    lowBandwidth?: boolean;
  }[];
  /** Per-audio-track copy/transcode decision, in `streamInfo.audio` order. The
   *  overlay reads the active track's (the top level describes the picked one). */
  audioTracks?: {
    index: number;
    language?: string;
    codec: string;
    channels?: number;
    copy: boolean;
    outputCodec: string;
    /** Output channel count when transcoded (downmixed to the device/codec
     *  cap); source channels when copied. */
    outputChannels?: number;
    /** Source bitrate for a copy, output target for a transcode. Absent on
     *  an older backend: the overlay shows nothing rather than guess. */
    bitrateBps?: number;
    /** Source sample rate for a copy, output target for a transcode. */
    sampleRate?: number;
    reasonFlags: string[];
    /** Source stream title, when it has one. */
    title?: string;
    /** Same markers as `streamInfo.audio[index].trackMarkers`. */
    trackMarkers?: string[];
  }[];
  source: {
    container: string;
    videoCodec: string;
    videoProfile?: string;
    videoLevel?: number;
    videoBitRate?: number;
    /** ffprobe format.bit_rate (conteneur) quand les flux n’ont pas de bit_rate */
    formatBitRate?: number;
    videoBitDepth?: number;
    width?: number;
    height?: number;
    frameRate?: string;
    audioCodec: string;
    audioChannels?: number;
    audioChannelLayout?: string;
    audioBitRate?: number;
    audioSampleRate?: number;
    audioLanguage?: string;
    durationSeconds?: number;
    hdrFormat?: string;
    colorSpace?: string;
    colorTransfer?: string;
    colorPrimaries?: string;
    crop?: { width: number; height: number; x: number; y: number };
  };
  /** Episode-level skip markers — only present for series episodes. */
  markers?: {
    intro?: { startSeconds: number; endSeconds: number };
    outro?: { startSeconds: number; endSeconds: number };
  };
  /** Embedded chapters from the container (MKV/MP4). */
  chapters?: { startSeconds: number; endSeconds: number; title?: string }[];
  /** `.edl` sidecar ranges on this response's timeline; absent when none or switched off. */
  edl?: EdlRange[];
  /** Plugin-named items to play before the main video. Read at launch only. */
  preRoll?: PreRollItem[];
  /** Server-issued live-session id, sent on every heartbeat and on the `DELETE /api/stream/sessions/:sid` unload signal. */
  sessionId?: string;
  /** Profile hash this session's transcode cache is keyed under, or `null` for DirectPlay; shown on the admin dashboard. */
  profileHash?: string | null;
  /** Audio items only: the parts in playing order, `offsetS` on the item timeline. */
  parts?: ItemPlaybackPart[];
  itemId?: number;
  version?: number;
  /** Audio items only: the sum of the part durations. */
  durationSeconds?: number;
}

export interface ItemPlaybackPart {
  index: number;
  /** Byte-range URL of the part (Direct Play). */
  playUrl: string;
  offsetS: number;
  durationS: number;
  contentType: string;
}

export type LivePlaybackState = 'playing' | 'paused' | 'buffering';

export interface MediaResumeInfo {
  mediaFileId: number;
  episodeId: number | null;
  positionSeconds: number;
  durationSeconds: number;
  seasonNumber?: number;
  episodeNumber?: number;
}

/** The episode a series' Play launches, decided by the server. */
export interface NextUp {
  episodeId: number;
  seasonNumber: number;
  episodeNumber: number;
  episodeTitle: string | null;
  stillUrl: string | null;
  mediaFileId: number;
  resuming: boolean;
}

export interface PlaybackState {
  id: number;
  mediaId: number;
  mediaFileId: number;
  itemId: number;
  episodeId: number | null;
  positionSeconds: number;
  durationSeconds: number;
  completed: boolean;
  lastPlayedAt: string;
  /** Of a text item. */
  progression?: number;
  locator?: Record<string, unknown>;
}

/** Heartbeat response; `sessionLost: true` means the `sid` is unknown to the backend, so re-issue `playback-info` and reload.
 * `state` is present only when the call flushed to the DB (debounced). */
export interface HeartbeatResponse {
  sessionLost?: true;
  /** Another device took the account session: this one stops. */
  superseded?: true;
  state?: PlaybackState;
}

/** A `sessionLost` answer concerns the session its beat carried: it resets that session only, never one adopted while the beat was in flight. */
export function lostCurrentSession(
  response: HeartbeatResponse | null | undefined,
  beatSessionId: string | null | undefined,
  currentSessionId: string | null | undefined,
): boolean {
  // A superseded session was taken by another device: recovering it would take it back.
  return !!response?.sessionLost && !response.superseded && (beatSessionId ?? null) === (currentSessionId ?? null);
}

export interface WatchHistoryItem {
  id: number;
  mediaId: number;
  mediaFileId: number;
  /** The played item: names a track, which `episodeId` cannot. */
  itemId: number;
  episodeId: number | null;
  positionSeconds: number;
  durationSeconds: number;
  progressPercent: number;
  completed: boolean;
  lastPlayedAt: string;
  mediaTitle: string;
  mediaType: MediaType;
  posterUrl: string | null;
  fanartUrl: string | null;
  /** Episode still — null for movies or when TMDB had no still. */
  stillUrl: string | null;
  episodeLabel: string | null;
}

export interface FeaturedItem {
  media: Media;
  reason: 'recommended' | 'recent';
  becauseTitle: string | null;
  /** Null for a kind without seasons or with no episode on disk; absent from an older server. */
  nextUp?: NextUp | null;
}

export interface RecommendationItem {
  media: {
    id: number;
    title: string;
    type: MediaType;
    year: number | null;
    posterUrl: string | null;
    /** Primary fanart, exposed so the home page can include
     *  recommended titles in its background-image pool. */
    fanartUrl: string | null;
    /** Extra fanarts variants — same role as on {@link Media}. */
    additionalFanartUrls: string[];
    genres: string[];
    /** False when requested but not yet downloaded. */
    available: boolean;
  } & Partial<Omit<CardAcquisition, 'id' | 'type'>>;
  becauseTitle: string;
  score: number;
}

export interface ContinueWatchingItem {
  id: number;
  mediaId: number;
  mediaFileId: number;
  itemId: number;
  episodeId: number | null;
  positionSeconds: number;
  durationSeconds: number;
  progressPercent: number;
  lastPlayedAt: string;
  mediaTitle: string;
  mediaType: MediaType;
  posterUrl: string | null;
  fanartUrl: string | null;
  stillUrl: string | null;
  episodeLabel: string | null;
}

/** The server picks the hero carousel's titles; an older one has no carousel at all. */
export const featuredSupported = (version: Pick<ServerVersionService, 'supports'>) => version.supports(SERVER_SINCE.featured);

/** A warm-up its page never claimed (a touch that scrolled) is dropped. */
export const WARM_TTL_MS = 5000;

@Injectable({ providedIn: 'root' })
export class StreamingApiService {
  private readonly http = inject(HttpClient);
  private readonly playback = inject(PlaybackAccess);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly castService = inject(CastService);
  private readonly deviceProfileService = inject(BrowserDeviceProfileService);
  private readonly sse = inject(SseService);
  private readonly serverVersion = inject(ServerVersionService);

  /** Who the requests are made for; `AccountStreamingApi` pins the account. */
  protected get access(): PlaybackSource {
    return this.playback.current();
  }

  private sseConnectionHeaders(): Record<string, string> | undefined {
    const id = this.sse.connectionId();
    return id ? { [SSE_CONNECTION_HEADER]: id } : undefined;
  }

  /** The file-bound token of the `/api/stream/<id>/...` path a URL points at (the server refuses another file's). */
  private tokenFor(path: string): string | null {
    const id = /\/api\/stream\/(\d+)(?:[/?]|$)/.exec(path)?.[1];
    return id ? this.access.tokenFor(+id) : this.access.token;
  }

  /** URL-encoded `key=value&...` in insertion order, skipping undefined and empty
   *  strings (`true` -> `1`); the query builder for every method below. */
  private buildQuery(parts: Record<string, string | number | true | undefined>): string {
    const params = new URLSearchParams();
    for (const [k, v] of Object.entries(parts)) {
      if (v === undefined || v === '') continue;
      params.set(k, v === true ? '1' : String(v));
    }
    return params.toString();
  }

  /** Query string shared by every HLS URL builder below; drops `startQuality`
   *  when `remux` is set (would collapse the copy into a transcode). */
  private hlsQuery(opts: {
    token?: string | null;
    sid?: string;
    remux?: boolean;
    startQuality?: string;
    startAt?: number;
    device?: boolean;
  }): string {
    return this.buildQuery({
      token: opts.token ?? undefined,
      sid: opts.sid,
      remux: opts.remux ? true : undefined,
      startQuality: opts.startQuality && !opts.remux ? opts.startQuality : undefined,
      startAt: opts.startAt,
      device: opts.device ? this.deviceProfileService.getProfile().deviceType : undefined,
    });
  }

  /** Authenticated HLS master playlist URL; `sessionId` bakes `?sid=...` into
   *  every variant/segment URL so fetches route to the exact transcode session. */
  getHlsUrl(
    mediaFileId: number,
    startQuality?: string,
    startAt?: number,
    sessionId?: string,
    token?: string,
  ): string {
    const base = this.serverConfig.isNative
      ? this.serverConfig.resolveUrl(`/api/stream/${mediaFileId}/master.m3u8`)
      : `/api/stream/${mediaFileId}/master.m3u8`;
    const query = this.hlsQuery({ sid: sessionId, startQuality, startAt, device: true });
    return this.access.credentialUrl(base, query, token ?? this.tokenFor(base));
  }

  /** The one URL builder for local (non-Cast) playback: rebuilds the query
   *  with the CURRENT token, since the one baked into `pi.playUrl` goes stale. */
  buildPlayUrl(
    pi: { playMethod: PlayMethod; playUrl: string },
    opts: { sid?: string; startAt?: number; startQuality?: string; token?: string } = {},
  ): string {
    const { path, remux } = this.parsePlayUrlFlags(pi.playUrl);
    const base = this.serverConfig.isNative ? this.serverConfig.resolveUrl(path) : path;
    if (pi.playMethod === 'DirectPlay') {
      return this.withTokenAndSid(base, opts.sid, opts.token);
    }
    const query = this.hlsQuery({
      sid: opts.sid,
      remux,
      startQuality: opts.startQuality,
      startAt: opts.startAt,
      device: true,
    });
    return this.access.credentialUrl(base, query, opts.token ?? this.tokenFor(path));
  }

  /** Path + whether the backend's `playUrl` carries `remux=1`, without its
   *  baked-in token/sid, for the builders above to rebuild the query fresh. */
  private parsePlayUrlFlags(playUrl: string): { path: string; remux: boolean } {
    const qIdx = playUrl.indexOf('?');
    const path = qIdx >= 0 ? playUrl.slice(0, qIdx) : playUrl;
    const query = qIdx >= 0 ? playUrl.slice(qIdx + 1) : '';
    return { path, remux: new URLSearchParams(query).get('remux') === '1' };
  }

  /** Same composition as {@link buildPlayUrl}, absolute through the Cast receiver's stream base and own token; never `device`. */
  buildAbsolutePlayUrl(
    pi: { playMethod: PlayMethod; playUrl: string; contentType?: string },
    castToken: string,
    opts: { sid?: string; startAt?: number; startQuality?: string } = {},
  ): { url: string; contentType: string } {
    const { path, remux } = this.parsePlayUrlFlags(pi.playUrl);
    if (pi.playMethod === 'DirectPlay') {
      const query = this.hlsQuery({ token: castToken, sid: opts.sid });
      return {
        url: query ? `${this.absoluteUrl(path)}?${query}` : this.absoluteUrl(path),
        contentType: pi.contentType || 'video/mp4',
      };
    }
    const query = this.hlsQuery({
      token: castToken,
      sid: opts.sid,
      remux,
      startQuality: opts.startQuality,
      startAt: opts.startAt,
    });
    return {
      url: `${this.absoluteUrl(path)}?${query}`,
      contentType: 'application/x-mpegurl',
    };
  }

  /** Authenticated URL that downloads the raw source file as an attachment.
   *  Browser-only: hands back the untouched container, no sidecar subtitles. */
  getOriginalDownloadUrl(mediaFileId: number): string {
    const base = this.serverConfig.isNative
      ? this.serverConfig.resolveUrl(`/api/stream/${mediaFileId}`)
      : `/api/stream/${mediaFileId}`;
    return this.access.credentialUrl(base, this.buildQuery({ download: true }), this.tokenFor(base));
  }

  /** URL for an "original"-quality download: DirectStream goes through
   *  `buildPlayUrl`, everything else through `getHlsUrl` pinned to `quality`. */
  resolveDownloadUrl(
    mediaFileId: number,
    quality: string,
    pi: Pick<PlaybackInfoResponse, 'playMethod' | 'playUrl' | 'sessionId'>,
    token?: string,
  ): string {
    return pi.playMethod === 'DirectStream'
      ? this.buildPlayUrl(pi, { sid: pi.sessionId, token })
      : this.getHlsUrl(mediaFileId, quality, undefined, pi.sessionId, token);
  }

  /** Token+sid query shared by `buildPlayUrl`'s DirectPlay branch and the
   *  sidecar/thumbnail URL builders below. */
  private withTokenAndSid(base: string, sessionId?: string, token?: string): string {
    return this.access.credentialUrl(base, this.hlsQuery({ sid: sessionId }), token ?? this.tokenFor(base));
  }

  /** Absolute-when-native, token-carrying URL for a `/api/stream` path. */
  private streamUrl(path: string): string {
    const base = this.serverConfig.isNative
      ? this.serverConfig.resolveUrl(path)
      : path;
    return this.withTokenAndSid(base);
  }

  /** Build authenticated subtitle URL */
  getSubtitleUrl(mediaFileId: number, subtitleId: number): string {
    return this.streamUrl(`/api/stream/${mediaFileId}/subtitles/${subtitleId}`);
  }

  /** Build authenticated thumbnail sprite image URL */
  getThumbnailSpriteUrl(mediaFileId: number): string {
    return this.streamUrl(`/api/stream/${mediaFileId}/thumbnails/sprite.jpg`);
  }

  /** Build authenticated thumbnail sprite metadata URL */
  getThumbnailMetadataUrl(mediaFileId: number): string {
    return this.streamUrl(`/api/stream/${mediaFileId}/thumbnails/sprite.json`);
  }

  /** Build authenticated embedded subtitle URL */
  getEmbeddedSubtitleUrl(mediaFileId: number, streamIndex: number): string {
    return this.streamUrl(
      `/api/stream/${mediaFileId}/subtitles/embedded/${streamIndex}`,
    );
  }

  /** The stored file, original format kept — the URL above is a VTT conversion. */
  getSubtitleDownloadUrl(mediaFileId: number, subtitleId: number): string {
    return this.streamUrl(
      `/api/stream/${mediaFileId}/subtitles/${subtitleId}/download`,
    );
  }

  /** The extracted WebVTT, the only form a stream in the container has. */
  getEmbeddedSubtitleDownloadUrl(
    mediaFileId: number,
    streamIndex: number,
  ): string {
    return this.streamUrl(
      `/api/stream/${mediaFileId}/subtitles/embedded/${streamIndex}/download`,
    );
  }

  /** URLs absolues pour pistes Cast : base issue de cast-info (reloadCastStream). */
  absoluteUrl(path: string): string {
    if (/^https?:\/\//i.test(path)) return path;
    const base = this.castService.castStreamBaseUrl();
    let out: string;
    if (base) out = `${base}${path}`;
    else if (this.serverConfig.isNative) out = this.serverConfig.resolveUrl(path);
    else out = `${window.location.origin}${path}`;
    return out;
  }

  private appendToken(url: string, token: string): string {
    return `${url}${url.includes('?') ? '&' : '?'}token=${encodeURIComponent(token)}`;
  }

  getAbsoluteSubtitleUrl(mediaFileId: number, subtitleId: number, castToken: string): string {
    return this.appendToken(this.absoluteUrl(`/api/stream/${mediaFileId}/subtitles/${subtitleId}`), castToken);
  }

  getAbsoluteEmbeddedSubtitleUrl(mediaFileId: number, streamIndex: number, castToken: string): string {
    return this.appendToken(this.absoluteUrl(`/api/stream/${mediaFileId}/subtitles/embedded/${streamIndex}`), castToken);
  }

  getHwAccelInfo() {
    return firstValueFrom(
      this.http.get<{ hwAccel: string }>('/api/stream/info/hw-accel'),
    );
  }

  /** Asks the backend how to play this file; `startQuality`/`startAt` let it pre-spawn ffmpeg at the right variant. */
  getPlaybackInfo(
    mediaFileId: number,
    deviceProfile: DeviceProfile,
    burnInSubtitleId?: number,
    audioStreamIndex?: number,
    startQuality?: string,
    startAt?: number,
    download?: boolean,
    opts?: { skipErrorToast?: boolean; replaces?: string; preRollFirst?: boolean; timeoutMs?: number },
  ): Promise<PlaybackInfoResponse> {
    const context = this.access.context().set(SKIP_ERROR_TOAST, !!opts?.skipErrorToast);
    if (opts?.timeoutMs) context.set(API_TIMEOUT_MS, opts.timeoutMs);
    const query = this.buildQuery({
      token: this.access.token ?? undefined,
      burnInSubtitleId: burnInSubtitleId || undefined,
      audioStreamIndex: audioStreamIndex ?? undefined,
      startQuality: startQuality || undefined,
      startAt: startAt ?? undefined,
      download: download ? true : undefined,
      replaces: opts?.replaces,
      preRollFirst: opts?.preRollFirst ? true : undefined,
    });
    return firstValueFrom(
      this.http.post<PlaybackInfoResponse>(
        `/api/stream/${mediaFileId}/playback-info${query ? `?${query}` : ''}`,
        deviceProfile,
        {
          headers: this.sseConnectionHeaders(),
          context,
        },
      ),
    );
  }

  /** Opens the session of an audio item (`POST /api/items/:id/playback-info`): its parts, or one HLS timeline. */
  getItemPlaybackInfo(
    itemId: number,
    deviceProfile: DeviceProfile,
    opts: { startAt?: number; version?: number; pitchSemitones?: number } = {},
  ): Promise<PlaybackInfoResponse> {
    const query = this.buildQuery({
      token: this.access.token ?? undefined,
      startAt: opts.startAt ?? undefined,
      version: opts.version ?? undefined,
      pitchSemitones: opts.pitchSemitones || undefined,
    });
    return firstValueFrom(
      this.http.post<PlaybackInfoResponse>(
        `/api/items/${itemId}/playback-info${query ? `?${query}` : ''}`,
        deviceProfile,
        { headers: this.sseConnectionHeaders(), context: this.access.context() },
      ),
    );
  }

  /** `.edl` ranges on the container timeline (original-file downloads). */
  async getKeyframes(mediaFileId: number): Promise<number[]> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.keyframes))) return [];
    const res = await firstValueFrom(
      this.http.get<{ keyframes: number[] }>(`/api/stream/${mediaFileId}/keyframes`, {
        context: this.access.context().set(SKIP_ERROR_TOAST, true),
      }),
    );
    return res.keyframes ?? [];
  }

  /** False on a server older than the timeline route. */
  hasTimeline(): Promise<boolean> {
    return this.serverVersion.supportsWhenKnown(SERVER_SINCE.downloadTimeline);
  }

  /** Markers and chapters of one file; ask `hasTimeline` first. */
  getTimeline(mediaFileId: number): Promise<Pick<PlaybackInfoResponse, 'markers' | 'chapters'>> {
    return firstValueFrom(
      this.http.get<Pick<PlaybackInfoResponse, 'markers' | 'chapters'>>(`/api/stream/${mediaFileId}/timeline`, {
        context: this.access.context().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  /** False when the server has no seek previews of this file. */
  async hasThumbnails(mediaFileId: number): Promise<boolean> {
    try {
      await firstValueFrom(
        this.http.get(this.getThumbnailMetadataUrl(mediaFileId), {
          context: this.access.context().set(SKIP_ERROR_TOAST, true),
        }),
      );
      return true;
    } catch (e) {
      if ((e as HttpErrorResponse).status === 404) return false;
      throw e;
    }
  }

  async getEdl(mediaFileId: number): Promise<EdlRange[]> {
    const res = await firstValueFrom(
      this.http.get<{ ranges: EdlRange[] }>(`/api/stream/${mediaFileId}/edl`),
    );
    return res.ranges ?? [];
  }

  postQoeEvents(sessionId: string, events: QoeEvent[], playbackId?: string) {
    return firstValueFrom(
      this.http.post<void>(`/api/playback/sessions/${encodeURIComponent(sessionId)}/events`, { events, playbackId, sentAt: Date.now() }),
    );
  }

  /** `fetch` url and init for an authenticated request. `keepalive` lets it outlive a page unload. */
  private authedRequest(
    path: string,
    method: 'GET' | 'POST' | 'PUT' | 'DELETE',
    keepalive = true,
    source: PlaybackSource = this.access,
  ): { url: string; init: RequestInit } {
    const auth = source.requestAuth();
    return {
      url: this.serverConfig.isNative ? this.serverConfig.resolveUrl(path) : path,
      init: { ...auth, headers: { 'Content-Type': 'application/json', ...auth.headers }, keepalive, method },
    };
  }

  /** `n` random bytes from the data plane to time the link; the user's own credential, no media. */
  speedTestRequest(bytes: number) {
    return this.authedRequest(`/api/speedtest?bytes=${bytes}`, 'GET', false);
  }

  qoeEventsRequest(sessionId: string) {
    return this.authedRequest(`/api/playback/sessions/${encodeURIComponent(sessionId)}/events`, 'POST');
  }

  /** Resume-point write for a page going away; carries no sid so it cannot revive the session the stop ends. */
  positionRequest(mediaId: number, source?: PlaybackSource) {
    return this.authedRequest(`/api/playback/media/${mediaId}/state`, 'PUT', true, source);
  }

  /** The stop of a page going away, where an HttpClient request would be cancelled. */
  stopSessionRequest(sessionId: string, source?: PlaybackSource) {
    return this.authedRequest(`/api/stream/sessions/${encodeURIComponent(sessionId)}`, 'DELETE', true, source);
  }

  /** `source`: who opened the session, when the players may have switched since. */
  stopSession(sessionId: string, source: PlaybackSource = this.access) {
    return firstValueFrom(
      this.http.delete(`/api/stream/sessions/${encodeURIComponent(sessionId)}`, { context: source.context() }),
    );
  }

  /** The old sid must not outlive the next open as a sibling that splits onto a cold job: the server retires it
   *  inside `playback-info` when it can (`replaces`), else it is stopped first. */
  async retireSession(sid: string | undefined): Promise<{ replaces?: string }> {
    if (!sid) return {};
    if (this.access.hasFeature('sessionReplaces')) return { replaces: sid };
    await this.stopSession(sid).catch(() => {});
    return {};
  }

  /** Playback reads a card's touch started, handed once to the page it opens: a later reload reads afresh. */
  private readonly warmed = new Map<string, { read: Promise<unknown>; landed?: { value: unknown } }>();

  private warmedOr<T>(url: string): Promise<T> {
    const warm = this.warmed.get(url);
    if (warm) {
      this.warmed.delete(url);
      return warm.read as Promise<T>;
    }
    return firstValueFrom(this.http.get<T>(url));
  }

  private playbackUrls(mediaId: number, series: boolean): string[] {
    const base = `/api/playback/media/${mediaId}`;
    if (!series) return [base];
    const urls = [base, `${base}/watched-episodes`, `${base}/episode-progress`];
    return this.serverVersion.supports(SERVER_SINCE.nextUp) ? [...urls, `${base}/next-up`] : urls;
  }

  /** The warmed reads, once all have landed, taken without waiting; null while one is in flight. */
  landedPlaybackState(
    mediaId: number,
    series: boolean,
  ): { resume: MediaResumeInfo | null; watchedIds?: number[]; progress?: Record<number, number>; nextUp?: NextUp | null } | null {
    const urls = this.playbackUrls(mediaId, series);
    const landed = urls.map((url) => this.warmed.get(url)?.landed);
    if (landed.some((l) => !l)) return null;
    urls.forEach((url) => this.warmed.delete(url));
    const [resume, watchedIds, progress, nextUp] = landed.map((l) => l!.value);
    return series
      ? {
          resume: resume as MediaResumeInfo | null,
          watchedIds: watchedIds as number[],
          progress: progress as Record<number, number>,
          nextUp: (nextUp as NextUp | null | undefined) ?? null,
        }
      : { resume: resume as MediaResumeInfo | null };
  }

  /** Starts what a detail page reads first, so it lands before the page's view transition captures it. */
  warmPlaybackState(mediaId: number, series: boolean): void {
    for (const url of this.playbackUrls(mediaId, series)) {
      if (this.warmed.has(url)) continue;
      const entry: { read: Promise<unknown>; landed?: { value: unknown } } = { read: firstValueFrom(this.http.get(url)) };
      entry.read.then((value) => (entry.landed = { value }), () => undefined);
      this.warmed.set(url, entry);
      setTimeout(() => this.warmed.get(url) === entry && this.warmed.delete(url), WARM_TTL_MS);
    }
  }

  /** The episode a series' Play launches; null when none is on disk or the server predates it. */
  async getNextUp(mediaId: number): Promise<NextUp | null> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.nextUp))) return null;
    return this.warmedOr<NextUp | null>(`/api/playback/media/${mediaId}/next-up`).catch(() => null);
  }

  getWatchedEpisodeIds(mediaId: number) {
    return this.warmedOr<number[]>(`/api/playback/media/${mediaId}/watched-episodes`);
  }

  getEpisodeProgress(mediaId: number) {
    return this.warmedOr<Record<number, number>>(`/api/playback/media/${mediaId}/episode-progress`);
  }

  getMediaResumeInfo(mediaId: number) {
    return this.warmedOr<MediaResumeInfo | null>(`/api/playback/media/${mediaId}`);
  }

  getPlaybackState(mediaId: number, episodeId?: number, itemId?: number, opts?: { silent?: boolean }) {
    const params = new URLSearchParams();
    if (episodeId) params.set('episodeId', String(episodeId));
    if (itemId) params.set('itemId', String(itemId));
    const q = params.toString();
    const query = q ? `?${q}` : '';
    return firstValueFrom(
      this.http.get<PlaybackState | null>(`/api/playback/media/${mediaId}/state${query}`, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, !!opts?.silent),
      }),
    );
  }

  updatePlaybackState(
    mediaId: number,
    body: {
      positionSeconds: number;
      durationSeconds: number;
      mediaFileId: number;
      episodeId?: number;
      /** Names an item directly (a book edition); `episodeId` is then not read. */
      itemId?: number;
      /** A text beat: whole-book progress 0..1 and the locator it stands at. */
      progression?: number;
      locator?: Record<string, unknown>;
      /** Epoch ms of an offline replay; the server keeps a newer row over it. */
      playedAt?: number;
      // Live-session heartbeat fields, present once `getPlaybackInfo` returned a `sessionId`; the backend tolerates their absence.
      sessionId?: string;
      state?: LivePlaybackState;
      quality?: string | null;
      audioTrackIndex?: number | null;
      subtitleTrackIndex?: number | null;
      // Remote-control fields: the caller stamps its own truth, never this service.
      volume?: number;
      muted?: boolean;
      playbackRate?: number;
      stemMode?: StemMode;
      vocalLevel?: number;
      pitch?: number;
      stemsAvailable?: boolean;
      karaokeStage?: boolean;
      karaokeHold?: boolean;
      canShiftKey?: boolean;
      hasNext?: boolean;
      lastCmdId?: string;
      lastCmdRefused?: string;
      /** An audio playback's queue, sent when it changes and on the first beat. */
      queue?: { itemIds: number[]; index: number; shuffle: boolean; repeat: 'off' | 'all' | 'one'; fadeOut: number };
      /** The Cast receiver this playback plays on: the account session shows it as the owner. */
      castDevice?: string;
      qoe?: QoeSample;
    },
  ) {
    // Every caller handles a failed write; a refused beat would toast on each tick.
    const context = new HttpContext().set(SKIP_ERROR_TOAST, true);
    // A black-holed link must not hang a replay awaited before an item opens, nor the next beat.
    context.set(API_TIMEOUT_MS, 15_000);
    return firstValueFrom(
      this.http.put<HeartbeatResponse | null>(`/api/playback/media/${mediaId}/state`, body, {
        headers: this.sseConnectionHeaders(),
        context,
      }),
    );
  }

  getContinueWatching(libraryId?: number, opts: CacheRead = {}) {
    const reqOpts: { params?: { libraryId: string }; headers?: { [k: string]: string } } = {};
    if (libraryId) reqOpts.params = { libraryId: String(libraryId) };
    reqOpts.headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<ContinueWatchingItem[]>(
        '/api/playback/continue-watching',
        reqOpts,
      ),
    );
  }

  getRecommendations(
    opts: CacheRead & { libraryId?: number; limit?: number } = {},
  ) {
    const params: Record<string, string> = {};
    if (opts.libraryId) params['libraryId'] = String(opts.libraryId);
    if (opts.limit) params['limit'] = String(opts.limit);
    const reqOpts: {
      params?: Record<string, string>;
      headers?: { [k: string]: string };
    } = {};
    if (Object.keys(params).length) reqOpts.params = params;
    reqOpts.headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<RecommendationItem[]>(
        '/api/playback/recommendations',
        reqOpts,
      ),
    );
  }

  /** The hero carousel picks: available recommendations, then the newest unwatched additions. None from an older server. */
  async getFeatured(opts: CacheRead & { libraryId?: number; limit?: number } = {}): Promise<FeaturedItem[]> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.featured))) return [];
    const params: Record<string, string> = {};
    if (opts.libraryId) params['libraryId'] = String(opts.libraryId);
    if (opts.limit) params['limit'] = String(opts.limit);
    return firstValueFrom(
      this.http.get<FeaturedItem[]>('/api/home/featured', { params, headers: cacheHeaders(opts) }),
    );
  }

  /** Persist a "remove from recommendations" gesture. Idempotent. */
  dismissRecommendation(mediaId: number) {
    return firstValueFrom(
      this.http.post<void>(`/api/playback/recommendations/${mediaId}/dismiss`, {}),
    );
  }

  countDismissedRecommendations() {
    return firstValueFrom(
      this.http.get<{ count: number }>('/api/playback/recommendations/dismissed/count'),
    );
  }

  /** Wipes every dismissal for the current user. Returns the number removed. */
  resetDismissedRecommendations() {
    return firstValueFrom(
      this.http.delete<{ removed: number }>('/api/playback/recommendations/dismissed'),
    );
  }

  getHistory(page = 1, limit = 25, opts: CacheRead = {}, kinds: readonly MediaType[] = []) {
    const params: Record<string, string> = { page: String(page), limit: String(limit) };
    if (kinds.length) params['kinds'] = kinds.join(',');
    const reqOpts: {
      params: Record<string, string>;
      headers?: { [k: string]: string };
    } = { params };
    reqOpts.headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<{ data: WatchHistoryItem[]; total: number }>('/api/playback/history', reqOpts),
    );
  }

  deletePlaybackState(mediaId: number, episodeId?: number, itemId?: number) {
    const q = new URLSearchParams();
    if (episodeId) q.set('episodeId', String(episodeId));
    if (itemId) q.set('itemId', String(itemId));
    const params = q.size ? `?${q}` : '';
    return firstValueFrom(
      this.http.delete<void>(`/api/playback/media/${mediaId}/state${params}`),
    );
  }

  getWatchedMediaIds(opts: CacheRead = {}): Promise<number[]> {
    const headers = cacheHeaders(opts);
    return firstValueFrom(
      this.http.get<number[]>('/api/playback/watched-ids', headers ? { headers } : {}),
    );
  }

  toggleWatched(mediaId: number, mediaFileId?: number, episodeId?: number, itemId?: number) {
    return firstValueFrom(
      this.http.post<PlaybackState>(`/api/playback/media/${mediaId}/toggle-watched`, { mediaFileId, episodeId, itemId }),
    );
  }

  /** Marks every episode of a series (un)watched in one request; callers refresh the episode watched list after. */
  toggleSeriesWatched(mediaId: number, watched: boolean) {
    return firstValueFrom(
      this.http.post<{ watched: boolean }>(
        `/api/playback/media/${mediaId}/toggle-series-watched`,
        { watched },
      ),
    );
  }

  toggleSeasonWatched(mediaId: number, seasonId: number, watched: boolean) {
    return firstValueFrom(
      this.http.post<{ watched: boolean }>(
        `/api/playback/media/${mediaId}/seasons/${seasonId}/toggle-watched`,
        { watched },
      ),
    );
  }

  hideFromContinueWatching(mediaId: number) {
    return firstValueFrom(
      this.http.delete<void>(`/api/playback/hide/${mediaId}`),
    );
  }

  getDownloadQualities(mediaFileId: number) {
    return firstValueFrom(
      this.http.get<DownloadQuality[]>(`/api/stream/info/qualities/${mediaFileId}`),
    );
  }

  /** HDR to SDR tone-mapping algorithms the server can run; keeps the admin dropdown from offering ones that fail at session time. */
  getTonemapAlgos() {
    return firstValueFrom(
      this.http.get<{ available: string[] }>('/api/stream/info/tonemap-algos'),
    );
  }

  /** GPU render nodes the server detected, with label and accel kind; lets a multi-GPU host pin transcoding. */
  /** Resolved tuning values for the admin form: the saved setting when there
   *  is one, otherwise what the env vars / host resolve to. */
  getEffectiveSettings() {
    return firstValueFrom(
      this.http.get<{
        tonemapAlgo: string;
        gpuRenderNode: string;
        tonemapCurve: string;
        cacheMaxGb: number;
        cacheTtlHours: number;
        ffmpegSlots: number | null;
        ffmpegSlotsAuto: number | null;
        /** Whether this host's ffmpeg build can pause a run mid-stream. */
        pauseCapability: 'stdin' | 'signal' | 'none';
      }>('/api/stream/info/effective-settings'),
    );
  }

  getGpus() {
    return firstValueFrom(
      this.http.get<{ gpus: { renderNode: string; label: string; kind: string; accel: string }[]; defaultNode: string }>(
        '/api/stream/info/gpus',
      ),
    );
  }
}

export interface DownloadQuality {
  key: string;
  label: string;
  estimatedSize: number;
}

/** The streaming API with the account's credentials whatever the players read: what downloads use.
 *  Declared here: a subclass in its own file can be evaluated before its base in an import cycle. */
@Injectable({ providedIn: 'root' })
export class AccountStreamingApi extends StreamingApiService {
  private readonly account = inject(AccountSource);

  protected override get access(): PlaybackSource {
    return this.account;
  }
}
