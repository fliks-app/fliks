import { HttpContext } from '@angular/common/http';
import { Injectable, Injector, inject, signal } from '@angular/core';
import type { CacheRead } from '../../interceptors/cache.interceptor';
import type { SubtitleRowLike } from '../../utils/subtitle-tracks';
import { MediaService } from '../api/media.service';
import { StreamingApiService } from '../api/streaming-api.service';
import { SubtitlesApiService } from '../api/subtitles-api.service';
import type { MediaType } from '../../enums/media-type.enum';
import { kindOf } from '../../media-kinds';
import { AuthService } from '../auth.service';
import { ServerConfigService } from '../server-config.service';
import { StorageScopeService } from '../storage-scope.service';
import { PLAYBACK_SOURCE, type PlaybackAllows, type PlaybackMedia, type PlaybackSource, type PositionWrite } from './playback-source';

const ALL: PlaybackAllows = { history: true, downloads: true, remote: true, sync: true, qoe: true, queue: true, marks: true, library: true };

/** The signed-in account. */
@Injectable({ providedIn: 'root' })
export class AccountSource implements PlaybackSource {
  // Everything is resolved on use: `StreamingApiService` reads this source, and it stays cheap to inject.
  private readonly injector = inject(Injector);

  private get auth(): AuthService {
    return this.injector.get(AuthService);
  }

  private get streaming(): StreamingApiService {
    return this.injector.get(StreamingApiService);
  }

  readonly allows = signal(ALL).asReadonly();
  readonly playerPath = '/watch';
  readonly nativeAudio = true;

  get sendsToken(): boolean {
    return this.injector.get(ServerConfigService).isNative;
  }

  keepsPlaying(): boolean {
    return !!this.auth.user();
  }

  get castOwner(): number | undefined {
    return this.auth.user()?.id;
  }

  hasFeature(feature: string): boolean {
    return this.auth.hasServerFeature(feature);
  }

  startAt(_mediaId: number, _id?: number): undefined {
    return undefined;
  }

  detailUrl(mediaId: number, kind: MediaType, episodeId?: number): string {
    const { segment, hasSeasons } = kindOf(kind);
    return episodeId && hasSeasons ? `/${segment}/${mediaId}/episode/${episodeId}` : `/${segment}/${mediaId}`;
  }

  context(): HttpContext {
    return new HttpContext().set(PLAYBACK_SOURCE, this);
  }

  storageSuffix(): string {
    return this.injector.get(StorageScopeService).suffix();
  }

  canPersist(): boolean {
    return this.injector.get(StorageScopeService).canPersist();
  }

  get token(): string | null {
    return this.auth.playbackToken;
  }

  tokenFor(mediaFileId: number): string | null {
    return this.auth.playbackTokenFor(mediaFileId);
  }

  ensureStreamToken(mediaFileId: number): Promise<string | null> {
    return this.auth.ensureStreamToken(mediaFileId);
  }

  castInfo(mediaFileId: number): Promise<{ token: string; streamBaseUrl: string }> {
    return this.auth.getCastInfo(mediaFileId);
  }

  /** The bearer token on standalone bundles, the cookie on web. */
  requestAuth(): { headers: Record<string, string>; credentials?: RequestCredentials } {
    if (!this.sendsToken) return { headers: {}, credentials: 'include' };
    const token = this.auth.accessToken;
    return { headers: token ? { Authorization: `Bearer ${token}` } : {} };
  }

  credentialUrl(url: string, query: string, token: string | null): string {
    const all = [token ? new URLSearchParams({ token }).toString() : '', query].filter(Boolean).join('&');
    return all ? `${url}?${all}` : url;
  }

  media(mediaId: number, opts?: { silent?: boolean }): Promise<PlaybackMedia> {
    const api = this.injector.get(MediaService);
    return opts ? api.getOne(mediaId, opts) : api.getOne(mediaId);
  }

  fileOwner(mediaFileId: number): Promise<{ mediaId: number; episodeId: number | null }> {
    return this.injector.get(MediaService).getFileOwner(mediaFileId);
  }

  subtitles(mediaId: number, read?: CacheRead): Promise<SubtitleRowLike[]> {
    return this.injector.get(SubtitlesApiService).getForMedia(mediaId, read);
  }

  edl(mediaFileId: number) {
    return this.streaming.getEdl(mediaFileId);
  }

  readPosition(mediaId: number, episodeId?: number, itemId?: number) {
    return this.streaming.getPlaybackState(mediaId, episodeId, itemId, { silent: true });
  }

  writePosition(mediaId: number, payload: PositionWrite) {
    return this.streaming.updatePlaybackState(mediaId, payload);
  }

  writePositionOnExit(mediaId: number, payload: PositionWrite): Promise<boolean> {
    const { url, init } = this.streaming.positionRequest(mediaId, this);
    return fetch(url, { ...init, body: JSON.stringify(payload) }).then(
      (r) => r.ok,
      () => false,
    );
  }

  backgroundBeat<B>(mediaId: number, mediaFileId: number, body: B) {
    return {
      url: this.injector.get(ServerConfigService).resolveUrl(`/api/playback/media/${mediaId}/state`),
      body,
      // Runs with the WebView suspended: an expired stream token still leaves the access token.
      token: async () => (await this.ensureStreamToken(mediaFileId)) ?? this.auth.accessToken,
    };
  }
}
