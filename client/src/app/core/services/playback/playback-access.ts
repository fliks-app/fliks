import { Injectable, Injector, inject, signal } from '@angular/core';
import type { CacheRead } from '../../interceptors/cache.interceptor';
import { withExternal, type SubtitleRowLike } from '../../utils/subtitle-tracks';
import { Media, MediaService } from '../api/media.service';
import { StreamingApiService } from '../api/streaming-api.service';
import { SubtitlesApiService } from '../api/subtitles-api.service';
import { AuthService } from '../auth.service';
import { ServerConfigService } from '../server-config.service';
import { StorageScopeService } from '../storage-scope.service';

type Season = NonNullable<Media['seasons']>[number];
type Episode = NonNullable<Season['episodes']>[number];
type File = NonNullable<Media['files']>[number];

/** The part of `Media` the player, its queue and Cast read. */
export type PlaybackMedia = Pick<Media, 'id' | 'type' | 'title' | 'posterUrl' | 'fanartUrl' | 'logoUrl'> & {
  seasons?: (Pick<Season, 'seasonNumber'> & {
    episodes?: Pick<Episode, 'id' | 'episodeNumber' | 'endEpisodeNumber' | 'title' | 'stillUrl'>[];
  })[];
  files?: Pick<File, 'id' | 'episodeId' | 'streamInfo'>[];
  metadata?: { originalLanguage?: string | null } | null;
};

/** What the viewer may do besides playing. */
export interface PlaybackAllows {
  /** Server-side progress kept offline and replayed later. */
  history: boolean;
  downloads: boolean;
  /** Sending playback to another device. */
  remote: boolean;
  /** The account's single playback session. */
  sync: boolean;
  /** Playback quality reports and the speed test. */
  qoe: boolean;
  /** The account queue chaining after the playing item. */
  queue: boolean;
  /** Bookmarks, highlights and notes. */
  marks: boolean;
}

const ACCOUNT: PlaybackAllows = { history: true, downloads: true, remote: true, sync: true, qoe: true, queue: true, marks: true };

/** Who is playing: its credentials, data and rights. Today that is the signed-in account. */
@Injectable({ providedIn: 'root' })
export class PlaybackAccess {
  // Everything is resolved on use: `StreamingApiService` reads this service, and it stays cheap to inject.
  private readonly injector = inject(Injector);

  readonly allows = signal(ACCOUNT).asReadonly();

  /** Resource URLs name a token: a standalone bundle's cross-origin requests carry no cookie. */
  get sendsToken(): boolean {
    return this.injector.get(ServerConfigService).isNative;
  }

  /** Keeps what this player stores on the device apart from another one's. */
  storageSuffix(): string {
    return this.injector.get(StorageScopeService).suffix();
  }

  canPersist(): boolean {
    return this.injector.get(StorageScopeService).canPersist();
  }

  /** The latest stream token, for URLs not bound to a file. */
  get token(): string | null {
    return this.injector.get(AuthService).playbackToken;
  }

  tokenFor(mediaFileId: number): string | null {
    return this.injector.get(AuthService).playbackTokenFor(mediaFileId);
  }

  ensureStreamToken(mediaFileId: number): Promise<string | null> {
    return this.injector.get(AuthService).ensureStreamToken(mediaFileId);
  }

  /** For the native side's beat, which runs with the WebView suspended. */
  async backgroundToken(mediaFileId: number): Promise<string | null> {
    return (await this.ensureStreamToken(mediaFileId)) ?? this.injector.get(AuthService).accessToken;
  }

  castInfo(mediaFileId: number): Promise<{ token: string; streamBaseUrl: string }> {
    return this.injector.get(AuthService).getCastInfo(mediaFileId);
  }

  /** What a `fetch` carries: the bearer token on standalone bundles, the cookie on web. */
  requestAuth(): { headers: Record<string, string>; credentials?: RequestCredentials } {
    if (!this.sendsToken) return { headers: {}, credentials: 'include' };
    const token = this.injector.get(AuthService).accessToken;
    return { headers: token ? { Authorization: `Bearer ${token}` } : {} };
  }

  /** A stream URL carrying `token`, ahead of the rest of its `query`. */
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

  async subtitles(mediaId: number, read?: CacheRead): Promise<SubtitleRowLike[]> {
    return (await this.injector.get(SubtitlesApiService).getForMedia(mediaId, read)).map(withExternal);
  }

  edl(mediaFileId: number) {
    return this.injector.get(StreamingApiService).getEdl(mediaFileId);
  }

  readPosition(mediaId: number, episodeId?: number, itemId?: number) {
    return this.injector.get(StreamingApiService).getPlaybackState(mediaId, episodeId, itemId, { silent: true });
  }

  writePosition(mediaId: number, payload: Parameters<StreamingApiService['updatePlaybackState']>[1]) {
    return this.injector.get(StreamingApiService).updatePlaybackState(mediaId, payload);
  }

  /** The position write of a page going away. */
  positionRequest(mediaId: number) {
    return this.injector.get(StreamingApiService).positionRequest(mediaId);
  }

  /** Where the native side writes the position itself. */
  positionUrl(mediaId: number): string {
    return this.injector.get(ServerConfigService).resolveUrl(`/api/playback/media/${mediaId}/state`);
  }
}
