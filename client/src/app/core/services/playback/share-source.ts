import { HttpClient, HttpContext, HttpErrorResponse, type HttpEvent, type HttpHandlerFn, type HttpRequest } from '@angular/common/http';
import { Injectable, Injector, computed, inject, signal } from '@angular/core';
import { type Observable, catchError, firstValueFrom, throwError } from 'rxjs';
import { PlaybackAccess } from './playback-access';
import type { MediaType } from '../../enums/media-type.enum';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { audiobookFinished, resumeAt, videoFinished } from '../../utils/player.utils';
import type { SubtitleRowLike } from '../../utils/subtitle-tracks';
import type { HeartbeatResponse, PlaybackState } from '../api/streaming-api.service';
import { ServerConfigService } from '../server-config.service';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import { StorageScopeService } from '../storage-scope.service';
import { PLAYBACK_SOURCE, type PlaybackAllows, type PlaybackMedia, type PlaybackSource, type PositionWrite } from './playback-source';
import type { ShareInfo, ShareTitle } from './share.models';

const NONE: PlaybackAllows = { history: false, downloads: false, remote: false, sync: false, qoe: false, queue: false, marks: false, library: false };
const SESSION_KEY = 'share.session';
const POSITIONS_KEY = 'share.positions';
/** A stream token this close to its end is minted again. */
const RENEW_MS = 5 * 60_000;

/** Why a share stopped answering. */
export type ShareRefusal = 'stopped' | 'full';

interface Opened {
  token: string;
  expiresAt: number;
  features?: string[];
  share: ShareInfo;
}

/** Kept for the tab, so a reload stays the same guest and does not count twice. */
interface ShareSession extends Opened {
  /** The link token or member share id it was opened with. */
  via: string;
  /** Names this guest on a Cast session. */
  owner: number;
  /** The server and account that opened it: another one opens it again. */
  scope: string;
}

type Positions = Record<string, PlaybackState>;

/** A share opened by a link or by a member. */
@Injectable({ providedIn: 'root' })
export class ShareSource implements PlaybackSource {
  private readonly injector = inject(Injector);

  private get http(): HttpClient {
    return this.injector.get(HttpClient);
  }

  private readonly _session = signal<ShareSession | null>(readJson<ShareSession>(() => sessionStorage, SESSION_KEY));
  readonly session = this._session.asReadonly();
  private readonly _refused = signal<ShareRefusal | null>(null);
  readonly refused = this._refused.asReadonly();

  /** Latest complete titles, by media id: file owners and subtitles are read from them. */
  private readonly titles = new Map<number, ShareTitle>();
  private readonly streamTokens = new Map<number, { token: string; expiresAt: number }>();

  readonly allows = signal(NONE).asReadonly();
  readonly playerPath = '/share/watch';
  readonly nativeAudio = false;
  readonly sendsToken = true;
  readonly token = null;

  keepsPlaying(): boolean {
    return false;
  }

  /** Negative, so it is no account: released senders only leave a session alone when the owner is a number. */
  get castOwner(): number | undefined {
    const s = this._session();
    return s ? -s.owner : undefined;
  }

  hasFeature(feature: string): boolean {
    return !!this._session()?.features?.includes(feature);
  }

  /** Keeps the link, so the address can be opened again. */
  detailUrl(mediaId: number, _kind: MediaType): string {
    const via = this.via;
    return `/share?mediaId=${mediaId}${via && !via.startsWith('member:') ? `#${via}` : ''}`;
  }

  context(): HttpContext {
    return new HttpContext().set(PLAYBACK_SOURCE, this);
  }

  /** The share token as Bearer, no account refresh; a URL under `/cred` already names its own. */
  intercept(req: HttpRequest<unknown>, next: HttpHandlerFn): Observable<HttpEvent<unknown>> {
    const token = this._session()?.token;
    const sent = token && !req.url.includes('/cred/') ? req.clone({ setHeaders: { Authorization: `Bearer ${token}` } }) : req;
    return next(sent).pipe(
      catchError((err: unknown) => {
        if (token && err instanceof HttpErrorResponse) this.noteRefusal(err);
        return throwError(() => err);
      }),
    );
  }

  private noteRefusal(err: HttpErrorResponse): void {
    const code = (err.error as { code?: string } | null)?.code;
    if (err.status === 401) this.drop();
    else if (code === 'share_stopped') this._refused.set('stopped');
    else if (code === 'share_at_capacity') this._refused.set('full');
  }

  clearRefusal(): void {
    this._refused.set(null);
  }

  /** The server no longer takes the token: what it was opened with stays, to open it again. */
  private drop(): void {
    const s = this._session();
    if (s) this.store({ ...s, token: '', expiresAt: 0 });
  }

  readonly lost = computed(() => this._session()?.expiresAt === 0);

  get via(): string | undefined {
    return this._session()?.via;
  }

  // ── Opening ──

  private get scope(): string {
    return this.injector.get(StorageScopeService).scope();
  }

  /** Whether the stored session still serves `via`; with no `via`, whatever it was opened with. */
  holds(via?: string): boolean {
    const s = this._session();
    return !!s && s.expiresAt > Date.now() && s.scope === this.scope && (via === undefined || s.via === via);
  }

  /** `via` is a link token or `member:<share id>`. */
  openVia(via: string, password?: string): Promise<void> {
    return via.startsWith('member:') ? this.openAsMember(Number(via.slice(7))) : this.openLink(via, password);
  }

  async openLink(link: string, password?: string): Promise<void> {
    await this.open(link, '/api/share/open', { token: link, ...(password ? { password } : {}) }, this.context());
  }

  /** A member opens with their account, then plays with the share token like anyone. */
  async openAsMember(shareId: number): Promise<void> {
    // An app can outrun its server. A link is a page of the server itself.
    const server = this.injector.get(ServerVersionService);
    if (!(await server.supportsWhenKnown(SERVER_SINCE.shares))) throw new Error('shares unsupported');
    await this.open(`member:${shareId}`, `/api/shares/${shareId}/open`, {}, new HttpContext());
  }

  private async open(via: string, url: string, body: object, context: HttpContext): Promise<void> {
    // Another share takes the place of one that may still be playing.
    const access = this.injector.get(PlaybackAccess);
    if (access.current() === this && via !== this.via) await access.stopAll();
    this.forget();
    const res = await firstValueFrom(this.http.post<Opened>(url, body, { context: context.set(SKIP_ERROR_TOAST, true) }));
    this.store({ ...res, via, owner: Math.ceil(Math.random() * 1e9), scope: this.scope });
  }

  private store(session: ShareSession | null): void {
    this._session.set(session);
    writeJson(() => sessionStorage, SESSION_KEY, session);
  }

  private forget(): void {
    this.store(null);
    this._refused.set(null);
    this.titles.clear();
    this.streamTokens.clear();
  }

  // ── Content ──

  private options() {
    return { context: this.context().set(SKIP_ERROR_TOAST, true) };
  }

  /** Every title of the share, header fields only. */
  content(): Promise<{ share: ShareInfo; titles: ShareTitle[] }> {
    return firstValueFrom(this.http.get<{ share: ShareInfo; titles: ShareTitle[] }>('/api/share/content', this.options()));
  }

  async media(mediaId: number): Promise<ShareTitle & PlaybackMedia> {
    const res = await firstValueFrom(this.http.get<{ titles: ShareTitle[] }>(`/api/share/content?mediaId=${mediaId}`, this.options()));
    const title = res.titles[0];
    if (!title) throw new Error(`media ${mediaId} is not in the share`);
    this.titles.set(mediaId, title);
    return title;
  }

  async fileOwner(mediaFileId: number): Promise<{ mediaId: number; episodeId: number | null }> {
    for (const t of this.titles.values()) {
      const file = t.files?.find((f) => f.id === mediaFileId);
      if (file) return { mediaId: t.id, episodeId: file.episodeId };
    }
    throw new Error(`file ${mediaFileId} is not in the share`);
  }

  async subtitles(mediaId: number): Promise<SubtitleRowLike[]> {
    const title = this.titles.get(mediaId) ?? (await this.media(mediaId));
    return (title.files ?? []).flatMap((f) => f.subtitles.map((s) => ({ ...s, mediaFileId: f.id })));
  }

  async edl(): Promise<[]> {
    return [];
  }

  // ── Credentials ──

  tokenFor(mediaFileId: number): string | null {
    const held = this.streamTokens.get(mediaFileId);
    return held && held.expiresAt > Date.now() ? held.token : null;
  }

  async ensureStreamToken(mediaFileId: number): Promise<string | null> {
    const held = this.streamTokens.get(mediaFileId);
    if (held && held.expiresAt - Date.now() > RENEW_MS) return held.token;
    const minted = await firstValueFrom(
      this.http.post<{ streamToken: string; expiresAt: number }>('/api/share/stream-token', { mediaFileId }, this.options()),
    ).catch(() => null);
    if (!minted) return null;
    this.streamTokens.set(mediaFileId, { token: minted.streamToken, expiresAt: minted.expiresAt });
    return minted.streamToken;
  }

  castInfo(mediaFileId: number): Promise<{ token: string; streamBaseUrl: string }> {
    return firstValueFrom(this.http.post<{ token: string; streamBaseUrl: string }>('/api/share/cast-info', { mediaFileId }, this.options()));
  }

  requestAuth(): { headers: Record<string, string>; credentials?: RequestCredentials } {
    const token = this._session()?.token;
    return { headers: token ? { Authorization: `Bearer ${token}` } : {}, credentials: 'omit' };
  }

  /** In the path: a signed-in browser's account cookie would win over `?token=`. */
  credentialUrl(url: string, query: string, token: string | null): string {
    const path = token ? url.replace('/api/', `/cred/${token}/api/`) : url;
    return query ? `${path}?${query}` : path;
  }

  // ── Storage and position, all in the browser ──

  storageSuffix(): string {
    return 'share';
  }

  canPersist(): boolean {
    return true;
  }

  startAt(mediaId: number, id?: number): number {
    const s = this.stored(mediaId, id);
    return s ? resumeAt(s.positionSeconds, s.durationSeconds, s.completed) : 0;
  }

  private get positionsKey(): string {
    return `${POSITIONS_KEY}:${this.injector.get(ServerConfigService).serverUrl()}`;
  }

  private stored(mediaId: number, id?: number): PlaybackState | null {
    return readJson<Positions>(() => localStorage, this.positionsKey)?.[`${mediaId}:${id ?? 0}`] ?? null;
  }

  async readPosition(mediaId: number, episodeId?: number, itemId?: number): Promise<PlaybackState | null> {
    return this.stored(mediaId, itemId ?? episodeId);
  }

  private keep(mediaId: number, p: PositionWrite): void {
    const id = p.itemId ?? p.episodeId;
    const all = readJson<Positions>(() => localStorage, this.positionsKey) ?? {};
    const finished = p.itemId != null ? audiobookFinished : videoFinished;
    all[`${mediaId}:${id ?? 0}`] = {
      id: 0,
      mediaId,
      mediaFileId: p.mediaFileId,
      itemId: p.itemId ?? 0,
      episodeId: p.episodeId ?? null,
      positionSeconds: p.positionSeconds,
      durationSeconds: p.durationSeconds,
      completed: finished(p.positionSeconds, p.durationSeconds),
      lastPlayedAt: new Date().toISOString(),
      progression: p.progression,
      locator: p.locator,
    };
    writeJson(() => localStorage, this.positionsKey, all);
  }

  /** The browser keeps the position; the server only hears that the session lives. */
  async writePosition(mediaId: number, p: PositionWrite): Promise<HeartbeatResponse | null> {
    this.keep(mediaId, p);
    if (!p.sessionId) return null;
    return firstValueFrom(
      this.http.put<HeartbeatResponse>(
        `/api/share/sessions/${encodeURIComponent(p.sessionId)}/beat`,
        { positionSeconds: p.positionSeconds, state: p.state },
        this.options(),
      ),
    );
  }

  writePositionOnExit(mediaId: number, p: PositionWrite): Promise<boolean> {
    this.keep(mediaId, p);
    if (!p.sessionId) return Promise.resolve(true);
    const auth = this.requestAuth();
    const url = this.injector.get(ServerConfigService).resolveUrl(`/api/share/sessions/${encodeURIComponent(p.sessionId)}/beat`);
    return fetch(url, {
      ...auth,
      method: 'PUT',
      keepalive: true,
      headers: { ...auth.headers, 'Content-Type': 'application/json' },
      body: JSON.stringify({ positionSeconds: p.positionSeconds, state: p.state }),
    }).then(
      (r) => r.ok,
      () => false,
    );
  }

  backgroundBeat(): null {
    return null;
  }
}

/** Storage can be refused (private mode, quota): the share then just forgets. */
function readJson<T>(store: () => Storage, key: string): T | null {
  try {
    return JSON.parse(store().getItem(key) ?? 'null') as T | null;
  } catch {
    return null;
  }
}

function writeJson(store: () => Storage, key: string, value: unknown): void {
  try {
    if (value === null) store().removeItem(key);
    else store().setItem(key, JSON.stringify(value));
  } catch {
    /* refused */
  }
}
