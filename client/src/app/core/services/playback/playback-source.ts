import type { HttpContext, HttpEvent, HttpHandlerFn, HttpRequest } from '@angular/common/http';
import { HttpContextToken } from '@angular/common/http';
import type { Signal } from '@angular/core';
import type { Observable } from 'rxjs';
import type { MediaType } from '../../enums/media-type.enum';
import type { CacheRead } from '../../interceptors/cache.interceptor';
import type { SubtitleRowLike } from '../../utils/subtitle-tracks';
import type { Media } from '../api/media.service';
import type { HeartbeatResponse, PlaybackState, StreamingApiService } from '../api/streaming-api.service';
import type { EdlRange } from '../../utils/edl-policy';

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
  /** The viewer's library around what plays: likes, playlists, reports, parties, karaoke, edits, detail pages. */
  library: boolean;
}

export type PositionWrite = Parameters<StreamingApiService['updatePlaybackState']>[1];

/** Who is playing: its credentials, data and rights. The signed-in account, or a share. */
export interface PlaybackSource {
  readonly allows: Signal<PlaybackAllows>;
  /** Resource URLs name a token: a standalone bundle's cross-origin requests carry no cookie. */
  readonly sendsToken: boolean;
  /** The video player's route, which a file id completes. */
  readonly playerPath: string;
  /** Music and audiobooks may play through the app shell's native player. */
  readonly nativeAudio: boolean;
  /** A video on a receiver may go on once its page is left. */
  keepsPlaying(): boolean;
  /** Names the sender of a Cast session, so another one only remote-controls it. */
  readonly castOwner: number | undefined;
  hasFeature(feature: string): boolean;
  /** The page of a title, where its player exits to. */
  detailUrl(mediaId: number, kind: MediaType, episodeId?: number): string;
  /** What an `HttpClient` request of this source carries. */
  context(): HttpContext;
  /** Sends its requests its own way; without it they are the account's. */
  intercept?(req: HttpRequest<unknown>, next: HttpHandlerFn): Observable<HttpEvent<unknown>>;

  /** Keeps what this player stores on the device apart from another one's. */
  storageSuffix(): string;
  canPersist(): boolean;

  /** The latest stream token, for URLs not bound to a file. */
  readonly token: string | null;
  tokenFor(mediaFileId: number): string | null;
  ensureStreamToken(mediaFileId: number): Promise<string | null>;
  castInfo(mediaFileId: number): Promise<{ token: string; streamBaseUrl: string }>;
  /** What a `fetch` carries. */
  requestAuth(): { headers: Record<string, string>; credentials?: RequestCredentials };
  /** A stream URL carrying `token`, ahead of the rest of its `query`. */
  credentialUrl(url: string, query: string, token: string | null): string;

  media(mediaId: number, opts?: { silent?: boolean }): Promise<PlaybackMedia>;
  fileOwner(mediaFileId: number): Promise<{ mediaId: number; episodeId: number | null }>;
  subtitles(mediaId: number, read?: CacheRead): Promise<SubtitleRowLike[]>;
  edl(mediaFileId: number): Promise<EdlRange[]>;

  /** Where an item starts when nothing says; undefined: the server answers it with the playback info. */
  startAt(mediaId: number, id?: number): number | undefined;
  readPosition(mediaId: number, episodeId?: number, itemId?: number): Promise<PlaybackState | null>;
  writePosition(mediaId: number, payload: PositionWrite): Promise<HeartbeatResponse | null>;
  /** The position write of a page going away; resolves false when it was refused. */
  writePositionOnExit(mediaId: number, payload: PositionWrite): Promise<boolean>;
  /** What the native side writes itself while the WebView is suspended; null: it writes nothing. */
  backgroundBeat<B>(mediaId: number, mediaFileId: number, body: B): { url: string; body: B; token: () => Promise<string | null> } | null;
}

/** The source a request is made for; null: the signed-in account. */
export const PLAYBACK_SOURCE = new HttpContextToken<PlaybackSource | null>(() => null);
