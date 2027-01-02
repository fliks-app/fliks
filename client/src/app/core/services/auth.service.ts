import { Injectable, Injector, signal, computed, inject, untracked } from '@angular/core';
import { HttpClient, HttpContext, HttpErrorResponse } from '@angular/common/http';
import { Location } from '@angular/common';
import { sameOriginPath } from '../utils/same-origin';
import { isPublicShareUrl } from '../utils/app-urls';
import { PushService } from './push.service';
import { DownloadManagerService } from './download-manager.service';
import { Router } from '@angular/router';
import type { MediaType } from '../enums/media-type.enum';
import { TranslateService } from '@ngx-translate/core';
import { Observable, catchError, firstValueFrom, map, of, tap, timeout } from 'rxjs';
import { ServerConfigService } from './server-config.service';
import { currentTargetId } from './remote-target-id';
import { ServerCacheService } from './server-cache.service';
import {
  ACTIVE_SESSION_STORAGE_KEY,
  SessionStoreService,
  sessionKey,
  type SessionTokens,
} from './session-store.service';
import { IS_STANDALONE_BUNDLE, restartApp } from '../utils/standalone-bundle';
import { NATIVE_AUDIO } from '../plugins/audio-player.plugin';
import { holdsPermission } from '../permissions';
import { grantSatisfies, parsePluginGrant } from '../utils/plugin-grant';
import { API_TIMEOUT_MS, SKIP_ERROR_TOAST } from '../interceptors/error.interceptor';
import { TvService } from './tv.service';
import { jwtTimes } from '../utils/jwt';
import { createPasskey, getPasskey, passkeyDeviceName, passkeysSupported } from '../utils/webauthn';
import { Passkey, PasskeysApiService } from './api/passkeys-api.service';
import {
  NO_OIDC,
  OidcError,
  hasPending,
  oidcPlatform,
  newPkce,
  noteOidcFailure,
  noteOidcLaunch,
  clearOidcLaunch,
  recentOidcFailure,
  lastProvider,
  rememberProvider,
  savePending,
  takePending,
  OIDC_TTL_MS,
  type OidcInfo,
  type OidcPlatform,
  type OidcReturn,
  type PendingOidc,
} from './oidc';

export interface User {
  id: number;
  username: string;
  email: string | null;
  role: string | null;
  roleId: number | null;
  isAdmin: boolean;
  permissions: string[];
  avatar: string | null;
  /** Admin-set: when true the route guard pins the user on /forced-password-change. */
  requirePasswordChange: boolean;
  /** Per-user library display order (library ids, first to last). */
  libraryOrder: number[];
  /** Per-user libraries hidden from the home page and sidebar. */
  hiddenLibraryIds: number[];
  /** Home zones of every device; null keeps each device its own, absent from an older server. */
  homeLayout?: { key: string; visible: boolean }[] | null;
  /** Social profile discoverability. */
  profileVisibility: ProfileVisibility;
  /** Expose derived top-genres on the public profile. */
  shareTastes: boolean;
  /** Expose personal recommendations on the public profile. */
  shareRecommendations: boolean;
  /** Expose recently-watched on the public profile. */
  shareWatchHistory: boolean;
  /** Expose liked content on the public profile. */
  shareLikes: boolean;
  /** Expose activity statistics on the public profile. */
  shareStats: boolean;
  /** Opt out of the whole social layer (undiscoverable + can't use sharing). */
  shareDisabled: boolean;
  /** Rights to share with members and by public link. */
  canShareMembers?: boolean;
  canSharePublic?: boolean;
  /** Apply the `.edl` sidecar (cuts, commercial skips, mutes) during playback. */
  edlEnabled: boolean;
  edlAutoSkipCommercials?: boolean;
  /** Mask what would spoil an episode not yet watched. */
  hideSpoilers: boolean;
  /** Blur unwatched episode stills and the episode backdrop. */
  spoilerHideStills: boolean;
  /** Blur unwatched episode synopses. */
  spoilerHideOverviews: boolean;
  /** Replace unwatched episode names with their number. */
  spoilerHideTitles: boolean;
  /** Account playback session shared across devices; absent from an older server. */
  sessionSync?: boolean;
  /** Kinds the session covers; null = every kind. */
  sessionKinds?: MediaType[] | null;
  /** Push categories this account muted, on every device. */
  pushMuted?: string[];
  /** Show the what's-new popup after an update. */
  whatsNewEnabled?: boolean;
  /** Newest client version whose notes the account has seen; null shows no notes. */
  whatsNewSeen?: string | null;
}

/** Public = instant follow + shared content; private = follow on approval. */
export type ProfileVisibility = 'public' | 'private';

/** A fresh /auth/me, login or register response: `features` rides along but
 *  is split off before the user touches storage (see `adoptLiveUser`). */
type LiveUser = User & { features?: string[] };

interface LoginResponse {
  user: LiveUser;
  accessToken?: string;
  refreshToken?: string;
  /** UNIX seconds. */
  accessTokenExpiresAt?: number;
  refreshTokenExpiresAt?: number;
}

interface TokenPairResponse {
  accessToken: string;
  refreshToken: string;
  accessTokenExpiresAt: number;
  refreshTokenExpiresAt: number;
}

/** Lightweight user fields exposed by GET /auth/users-public for the picker. */
export interface PublicUserSummary {
  id: number;
  username: string;
  avatar: string | null;
}

export type PairingStatus = 'pending' | 'approved' | 'denied' | 'expired';

export interface PairingStatusResponse {
  status: PairingStatus;
  accessToken?: string;
  refreshToken?: string;
  accessTokenExpiresAt?: number;
  refreshTokenExpiresAt?: number;
}

export interface PairingLookup {
  pairingId: string;
  deviceName: string;
  systemName?: string;
  clientIp?: string | null;
  requestedAt: string;
}

export interface PendingRequest {
  pairingId: string;
  deviceId: string;
  /** Display label, already composed by the requester ("Application macOS 26"). */
  deviceName: string;
  /** Real host OS name+version ("macOS 26"), resolved natively by the requester. */
  systemName?: string;
  /** Opened by an older app that never shows the code: it cannot be approved by code. */
  legacyClient?: boolean;
  requestedAt: string;
  expiresAt: string;
}

/** Why a resume ended: signed in, credentials refused, or server unreachable. */
export type ResumeOutcome = 'resumed' | 'expired' | 'unreachable';

/** The backend reports token expiries as UNIX seconds; the store keeps ms, and
 *  null for "unknown" — anything non-positive would read as expired in 1970. */
function secondsToMs(seconds: number | undefined): number | null {
  return typeof seconds === 'number' && seconds > 0 ? seconds * 1000 : null;
}

const SIGN_IN_RETURN_KEY = 'fliks.signInReturn';

@Injectable({ providedIn: 'root' })
export class AuthService {
  private readonly http = inject(HttpClient);
  private readonly router = inject(Router);
  private readonly injector = inject(Injector);
  private readonly serverConfig = inject(ServerConfigService);
  private readonly serverCache = inject(ServerCacheService);
  private readonly sessions = inject(SessionStoreService);
  private readonly tv = inject(TvService);
  private readonly passkeysApi = inject(PasskeysApiService);
  private readonly nativeAudio = inject(NATIVE_AUDIO);

  /** Web authenticates with one origin-wide cookie, read by the backend BEFORE
   *  the Bearer header: only the active session is signed in at a time. */
  private readonly cookieAuth = !IS_STANDALONE_BUNDLE;

  private readonly _user = signal<User | null>(null);
  /** Live-only: set from a fresh /auth/me, login or register response, never
   *  from a stored session, so a downgraded server is never sent a stale flag. */
  private readonly _serverFeatures = signal<string[]>([]);
  private _accessToken: string | null = null;
  private _refreshToken: string | null = null;
  private _tokenVersion = 0;
  /** In-flight refresh request shared across concurrent 401s so we only
   *  rotate once even when 10 parallel calls all fail at the same time. */
  private _refreshInFlight: Promise<boolean> | null = null;
  /** Stream JWTs, one per media file (the server binds each to the file it was minted for). Latest minted feeds
   *  the non-file URLs; see ensureStreamToken() for the lifecycle. */
  private _streamToken = signal<string | null>(null);
  private _streamTokens = new Map<number, { token: string; expiresAt: number }>();
  private _streamTokensInFlight = new Map<number, Promise<string | null>>();
  private readonly _sessionEpoch = signal(0);
  private readonly _oidc = signal<OidcInfo>(NO_OIDC);
  private readonly _oidcBusy = signal(false);
  /** Numbers the sign-in attempts, so a replaced one neither frees the buttons nor counts as a failure. */
  private oidcRun = 0;
  /** A sign-in is in flight: the SSO buttons wait, so two starts cannot overlap. */
  readonly oidcBusy = this._oidcBusy.asReadonly();

  /** Providers whose button this shell can complete: none on a TV or a shell without an auth bridge. */
  readonly ssoProviders = computed(() =>
    oidcPlatform() && !this.tv.isTv() ? this._oidc().providers : [],
  );
  readonly passwordLogin = computed(() => this._oidc().passwordLogin);
  readonly passwordReset = computed(() => !!this._oidc().passwordReset);
  /** The server offers passkeys (the account page still lists existing ones when it does not). */
  readonly passkeysEnabled = computed(() => !!this._oidc().passkeys);
  /** Where a passkey ceremony can run: in the page (web at the public origin), through the auth sheet (shells), or nowhere. */
  readonly passkeyMode = computed<'page' | 'handoff' | null>(() => {
    const info = this._oidc();
    if (!info.passkeys || this.tv.isTv()) return null;
    if (this.cookieAuth) return passkeysSupported() && info.origin === location.origin ? 'page' : null;
    return oidcPlatform() ? 'handoff' : null;
  });
  readonly userPicker = computed(() => this._oidc().userPicker !== false);
  /** The page was reached through another host name than `public_url`: a link started here could not come back to it. */
  readonly ssoOtherOrigin = computed(() => {
    const origin = this._oidc().origin;
    return this.cookieAuth && !!origin && origin !== location.origin;
  });

  constructor() {
    // Another tab switched account, so the cookie under this one changed too:
    // its requests now authenticate as someone else. Restart to match.
    if (typeof window !== 'undefined' && this.cookieAuth) {
      window.addEventListener('storage', (e) => {
        if (e.key !== ACTIVE_SESSION_STORAGE_KEY) return;
        const user = this._user();
        if (!user) return;
        if (e.newValue !== sessionKey(this.serverConfig.serverUrl(), user.id)) {
          restartApp();
        }
      });
    }
  }

  get accessToken(): string | null {
    return this._accessToken;
  }

  /** Within a minute of its `exp`, to absorb clock skew. False when there is
   *  no readable JWT: the server then decides. */
  accessTokenExpired(): boolean {
    const exp = jwtTimes(this._accessToken)?.expiresAt;
    return exp !== undefined && exp < Date.now() + 60_000;
  }

  /** A request sent now would only come back 401. */
  get needsRenewal(): boolean {
    return this.serverConfig.isNative && !!this._refreshToken && !this.clockOff && this.accessTokenExpired();
  }
  /** A token fresh from the server read as expired: the device clock is wrong, so the 401 decides. */
  private clockOff = false;

  get refreshToken(): string | null {
    return this._refreshToken;
  }

  /** The stream token minted for `mediaFileId` while it is still valid; the access token never rides in a URL. */
  playbackTokenFor(mediaFileId: number): string | null {
    const t = this._streamTokens.get(mediaFileId);
    return t && t.expiresAt > Date.now() ? t.token : null;
  }

  /** For URL query params of routes that are not bound to a file (cross-origin `<img>`, session calls): the latest stream token. */
  get playbackToken(): string | null {
    return this._streamToken();
  }

  readonly user = this._user.asReadonly();
  readonly isAuthenticated = computed(() => !!this._user());
  /** Bumped on every session change (login, resume, switch, logout); session-bound services watch it to rebind. */
  readonly sessionEpoch = this._sessionEpoch.asReadonly();
  /** Opted out of the social layer: social UI is hidden and the backend rejects the actions. */
  readonly sharingDisabled = computed(() => !!this._user()?.shareDisabled);

  /** Accounts that can be signed into on the active server without a password,
   *  newest first. */
  readonly resumableSessions = computed(() =>
    this.sessions.forServer(this.serverConfig.serverUrl()),
  );

  /** Servers with at least one resumable session, for the server list. */
  readonly serversWithSession = computed<ReadonlySet<string>>(
    () => new Set(this.sessions.sessions().map((s) => s.serverUrl)),
  );

  /** Whether the connected server advertises a capability flag. False until
   *  a live response confirms it. */
  hasServerFeature(feature: string): boolean {
    return this._serverFeatures().includes(feature);
  }

  /** Split a live response's `features` out before the rest touches storage. */
  private adoptLiveUser(user: LiveUser): User {
    const { features, ...rest } = user;
    this._serverFeatures.set(features ?? []);
    return rest;
  }

  /** Check if the current user has a specific permission. */
  hasPermission(perm: string): boolean {
    const u = this._user();
    if (u?.isAdmin) return true;
    const held = u?.permissions ?? [];
    if (holdsPermission(held, perm)) return true;
    // A plugin permission can be granted whole or for one action, so the strings need not match.
    const wanted = parsePluginGrant(perm);
    return !!wanted && held.some((grant) => grantSatisfies(grant, wanted));
  }

  /** Convenience: true if the user has settings.access permission. */
  readonly canAccessSettings = computed(() => {
    const u = this._user();
    return u?.isAdmin || u?.permissions?.includes('settings.access') || false;
  });

  /** Convenience: true if the user can manage users. */
  readonly canManageUsers = computed(() => {
    const u = this._user();
    return u?.isAdmin || u?.permissions?.includes('users.manage') || false;
  });

  /** Token bound to the one file being cast + base URL serveur, juste avant le chargement Cast. */
  async getCastInfo(mediaFileId: number): Promise<{ token: string; streamBaseUrl: string }> {
    return firstValueFrom(
      this.http.post<{ token: string; streamBaseUrl: string }>(
        '/api/auth/cast-info',
        { mediaFileId },
      ),
    );
  }

  /** `quiet`: the caller shows the failure itself, so no error toast. */
  async login(username: string, password: string, quiet = false): Promise<LoginResponse> {
    // Wipe any cached data from a previous session BEFORE the auth round-trip,
    // so the new login starts on a clean slate.
    await this.serverCache.clearAll();
    const res = await firstValueFrom(
      this.http.post<LoginResponse>('/api/auth/login', { username, password }, { context: new HttpContext().set(SKIP_ERROR_TOAST, quiet) }),
    );
    await this.finishLogin(res);
    rememberProvider(this.serverConfig.serverUrl(), res.user.id, null);
    return res;
  }

  /** What every successful login does with its `LoginBody`. */
  private async finishLogin(res: LoginResponse): Promise<void> {
    const user = this.adoptLiveUser(res.user);
    await this.startSession(user, {
      accessToken: res.accessToken ?? null,
      refreshToken: res.refreshToken ?? '',
      refreshExpiresAt: secondsToMs(res.refreshTokenExpiresAt),
    });
    // Fire-and-forget: awaiting could block the login spinner if the Preferences write stalls.
    const activeUrl = this.serverConfig.serverUrl();
    if (activeUrl) {
      void this.serverConfig.addOrTouchKnownServer(activeUrl, {
        username: res.user.username,
      });
    }
  }

  // ── OpenID Connect ──

  /** The providers and login policy of the server; an older server (404) has none. */
  async oidcInfo(): Promise<OidcInfo> {
    try {
      const info = await firstValueFrom(
        this.http.get<OidcInfo>('/api/auth/oidc', { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }),
      );
      this._oidc.set(info);
      return info;
    } catch {
      this._oidc.set(NO_OIDC);
      return NO_OIDC;
    }
  }

  /** Sends the browser to the provider. When the page was reached through another host name than
   *  `public_url`, it moves there first: the callback returns to that origin, where the verifier must live. */
  async oidcSignIn(providerId: number, opts: { link?: boolean; currentPassword?: string; silent?: boolean; expectUserId?: number } = {}): Promise<void> {
    const { origin } = this._oidc().providers.length ? this._oidc() : await this.oidcInfo();
    if (this.cookieAuth && origin && origin !== location.origin && !opts.link) {
      location.assign(`${origin}/login?sso=${providerId}`);
      return;
    }
    await this.oidcBegin(providerId, opts);
  }

  async oidcBegin(providerId: number, opts: { link?: boolean; currentPassword?: string; silent?: boolean; expectUserId?: number } = {}): Promise<void> {
    await this.guarded((run) =>
      this.handoff(
        async (a) => {
          const { authorizeUrl, state } = await firstValueFrom(
            this.http.post<{ authorizeUrl: string; state: string }>(
              `/api/auth/oidc/${providerId}/start`,
              {
                ...a,
                ...(opts.link ? { link: true, currentPassword: opts.currentPassword || undefined } : {}),
                ...(opts.silent ? { prompt: 'none' } : {}),
                ...(opts.silent && opts.expectUserId !== undefined ? { expectUserId: opts.expectUserId } : {}),
              },
              { context: new HttpContext().set(SKIP_ERROR_TOAST, !!opts.silent || !!opts.link) },
            ),
          );
          return { state, url: authorizeUrl };
        },
        { providerId, link: !!opts.link, silent: !!opts.silent },
        run,
      ),
    );
  }

  /** Runs one sign-in at a time; a replaced attempt does not free the buttons of the newer one. */
  private async guarded(fn: (run: number) => Promise<void>): Promise<void> {
    if (this._oidcBusy()) return;
    this._oidcBusy.set(true);
    const run = ++this.oidcRun;
    try {
      await fn(run);
    } finally {
      if (run === this.oidcRun) this._oidcBusy.set(false);
    }
  }

  private async resolveReturnTo(platform: OidcPlatform): Promise<string> {
    if (typeof platform.returnTo === 'string') return platform.returnTo;
    return platform.returnTo(() => {
      const t = this.injector.get(TranslateService);
      const page = (prefix: string) => ({ title: t.instant(`oidc.loopback.${prefix}title`), message: t.instant(`oidc.loopback.${prefix}message`) });
      return { done: page(''), failed: page('failed_') };
    });
  }

  /** Signs in with a passkey: in the page (resolves true) or through the auth sheet (resolves false; `/oidc/complete`
   *  finishes it). `conditional` runs the browser-autofill request, whose start is quiet. */
  async passkeySignIn(conditional?: AbortSignal): Promise<boolean> {
    if (this.passkeyMode() === 'handoff') {
      await this.guarded((run) =>
        this.handoff(
          (a) => this.passkeysApi.loginStart(false, a).then((r) => ({ state: r.state, url: r.url! })),
          { providerId: 0, link: false, silent: false, kind: 'passkey-login' },
          run,
        ),
      );
      return false;
    }
    let signedIn = false;
    const page = async () => {
      const { state, publicKey } = await this.passkeysApi.loginStart(!!conditional);
      const credential = await getPasskey(publicKey, conditional ? { mediation: 'conditional', signal: conditional } : {});
      await this.serverCache.clearAll();
      const res = await this.passkeysApi.finish<LoginResponse>(state, credential);
      await this.finishLogin(this.rememberPasskey(res));
      signedIn = true;
    };
    if (conditional) await page();
    else await this.guarded(page);
    return signedIn;
  }

  private rememberPasskey(res: LoginResponse): LoginResponse {
    rememberProvider(this.serverConfig.serverUrl(), res.user.id, null);
    return res;
  }

  /** Adds a passkey: in the page (resolves with it) or through the auth sheet (resolves null; `/oidc/complete` reports it).
   *  Every failure is thrown untoasted for the caller. */
  async passkeyRegister(currentPassword?: string): Promise<Passkey | null> {
    if (this.passkeyMode() === 'handoff') {
      await this.guarded((run) =>
        this.handoff(
          (a) => this.passkeysApi.registerStart(currentPassword, a.returnTo).then((r) => ({ state: r.state, url: r.url! })),
          { providerId: 0, link: false, silent: false, kind: 'passkey-register' },
          run,
        ),
      );
      return null;
    }
    const { state, publicKey } = await this.passkeysApi.registerStart(currentPassword);
    const name = passkeyDeviceName(this.injector.get(TranslateService).instant('passkey.default_name'));
    return this.passkeysApi.finish<Passkey>(state, await createPasskey(publicKey), { name, quiet: true });
  }

  /** The handoff every shell uses: the server returns a URL for the system sheet, the callback comes back to `/oidc/complete`. */
  private async handoff(
    start: (a: { returnTo: string; challenge: string }) => Promise<{ state: string; url: string }>,
    pending: Pick<PendingOidc, 'providerId' | 'link' | 'silent' | 'kind'>,
    run: number,
  ): Promise<void> {
    const platform = oidcPlatform();
    if (!platform) throw new OidcError('unavailable');
    const { verifier, challenge } = await newPkce();
    const returnTo = await this.resolveReturnTo(platform);
    const { state, url } = await start({ returnTo, challenge }).catch((err) => {
      platform.abort?.();
      throw err;
    });
    savePending({ ...pending, serverUrl: this.serverConfig.serverUrl(), state, verifier, expiresAt: Date.now() + OIDC_TTL_MS });
    noteOidcLaunch();
    const waiting = platform.open(url, state);
    // The user may close the provider tab: free the buttons so a new click replaces this wait.
    this._oidcBusy.set(false);
    const query = await waiting.catch((err) => {
      takePending(state);
      throw err;
    });
    if (query) {
      await this.router.navigateByUrl(`/oidc/complete?${query}`);
    } else if (run === this.oidcRun && hasPending(state)) {
      takePending(state);
      noteOidcFailure();
    }
  }

  /** The provider's answer, from the callback fragment or a shell's auth sheet: signs in (or links)
   *  when this client started `state`, refuses it otherwise. */
  async oidcReturned(
    back: OidcReturn,
    state?: string,
  ): Promise<{ ok: true; pending: PendingOidc } | { ok: false; kind: string; pending: PendingOidc | null }> {
    clearOidcLaunch();
    const key = 'error' in back ? state : back.state;
    const pending = key ? takePending(key) : null;
    if ('error' in back) {
      noteOidcFailure();
      return { ok: false, kind: back.error, pending };
    }
    if (!pending || pending.serverUrl !== this.serverConfig.serverUrl()) {
      noteOidcFailure();
      return { ok: false, kind: 'expired', pending: null };
    }
    try {
      await this.oidcComplete(back.code, pending);
      return { ok: true, pending };
    } catch (err) {
      noteOidcFailure();
      const body = (err as { error?: { error?: unknown; key?: unknown } })?.error;
      // A passkey refusal carries its translation key; an SSO one its error kind.
      const kind = pending.kind ? body?.key : body?.error;
      return { ok: false, kind: typeof kind === 'string' ? kind : pending.kind ? 'passkey.failed' : 'idp', pending };
    }
  }

  private async oidcComplete(code: string, pending: PendingOidc): Promise<void> {
    const body = { state: pending.state, code, verifier: pending.verifier };
    const context = new HttpContext().set(SKIP_ERROR_TOAST, true);
    if (pending.link) {
      await firstValueFrom(this.http.post<void>('/api/auth/oidc/exchange', body, { context }));
      await this.refreshUser();
      return;
    }
    if (pending.kind === 'passkey-register') return;
    if (pending.kind === 'passkey-login') {
      await this.serverCache.clearAll();
      const res = await this.passkeysApi.exchange<LoginResponse>(body);
      await this.finishLogin(this.rememberPasskey(res));
      return;
    }
    await this.serverCache.clearAll();
    const res = await firstValueFrom(this.http.post<LoginResponse>('/api/auth/oidc/exchange', body, { context }));
    await this.finishLogin(res);
    rememberProvider(this.serverConfig.serverUrl(), res.user.id, pending.providerId);
  }

  /** Starts the configured provider at once (after `oidcInfo()`); false when something says to show the login page instead. */
  oidcAutoLaunch(suppressed: boolean): boolean {
    if (suppressed || this.tv.isTv() || !oidcPlatform() || recentOidcFailure()) return false;
    const info = this._oidc();
    const id = info.autoLaunch;
    if (id === null || !info.providers.some((p) => p.id === id)) return false;
    this.oidcSignIn(id).catch(() => noteOidcFailure());
    return true;
  }

  /** The provider to re-run silently after its 30-day session cap ended this one. */
  private async silentRerunProvider(err: unknown): Promise<{ providerId: number; userId: number } | null> {
    const e = err instanceof HttpErrorResponse ? err : null;
    const message = (e?.error as { message?: unknown } | null)?.message;
    if (e?.status !== 401 || message !== 'Refresh token expired') return null;
    if (this.tv.isTv() || !oidcPlatform() || recentOidcFailure()) return null;
    const userId = this.sessions.active()?.user.id;
    if (userId === undefined) return null;
    // The verifier lives in the origin that started the flow, which must be the one the callback returns to.
    const { origin } = this._oidc().providers.length ? this._oidc() : await this.oidcInfo();
    if (this.cookieAuth && origin && origin !== location.origin) return null;
    const providerId = lastProvider(this.serverConfig.serverUrl(), userId);
    return providerId === null ? null : { providerId, userId };
  }

  /** The provider's logout page for a session that came from one with end-session enabled. */
  private async oidcEndSessionUrl(): Promise<string | null> {
    if (!this.cookieAuth) return null;
    try {
      const res = await firstValueFrom(
        this.http.post<{ url?: string } | null>('/api/auth/oidc/end-session', {}, {
          context: new HttpContext().set(SKIP_ERROR_TOAST, true),
        }),
      );
      return res?.url ?? null;
    } catch {
      return null;
    }
  }

  /** Pre-login user picker — see PublicUserSummary. */
  listUsersPublic(): Promise<PublicUserSummary[]> {
    return firstValueFrom(this.http.get<PublicUserSummary[]>('/api/auth/users-public'));
  }

  /** True while the server has no account at all; an older server has no such route and answers 404 (false, no toast). */
  async setupRequired(): Promise<boolean> {
    return (await this.setupStatus()).required;
  }

  async setupStatus(): Promise<{ required: boolean; codeRequired?: boolean }> {
    try {
      return await firstValueFrom(
        this.http.get<{ required: boolean; codeRequired?: boolean }>('/api/auth/setup', {
          context: new HttpContext().set(SKIP_ERROR_TOAST, true),
        }),
      );
    } catch {
      return { required: false };
    }
  }

  async createFirstAdmin(username: string, password: string, code?: string): Promise<void> {
    await firstValueFrom(this.http.post('/api/auth/setup', { username, password, code }));
    await this.login(username, password);
  }

  /** Signs in on a server the app does not use yet, creating its first account with `setup`, and approves `code` there.
   *  The session in use stays: this one waits among the stored ones. */
  async joinServer(
    url: string,
    account: { username: string; password: string; setup?: string },
    code: string,
  ): Promise<void> {
    const { username, password, setup } = account;
    const context = new HttpContext().set(SKIP_ERROR_TOAST, true);
    if (setup) {
      try {
        await firstValueFrom(this.http.post(`${url}/api/auth/setup`, { username, password, code: setup }, { context }));
      } catch (err) {
        // 409: created by an earlier try whose answer was lost.
        if (!(err instanceof HttpErrorResponse && err.status === 409)) throw err;
      }
    }
    const res = await firstValueFrom(
      this.http.post<LoginResponse>(`${url}/api/auth/login`, { username, password }, { context }),
    );
    const signedIn = { context, headers: { Authorization: `Bearer ${res.accessToken}` } };
    const { pairingId } = await firstValueFrom(
      this.http.post<PairingLookup>(`${url}/api/auth/pairing/lookup`, { code }, signedIn),
    );
    await firstValueFrom(this.http.post<void>(`${url}/api/auth/pairing/approve`, { code, pairingId }, signedIn));
    const { features: _, ...user } = res.user;
    await this.sessions.save({
      serverUrl: url,
      user,
      accessToken: res.accessToken ?? null,
      refreshToken: res.refreshToken ?? '',
      refreshExpiresAt: secondsToMs(res.refreshTokenExpiresAt),
      lastUsedAt: Date.now(),
    });
    await this.serverConfig.addOrTouchKnownServer(url, { username });
  }

  // ── Pairing (quick connect) ──

  pairingRequest(
    userId: number | null,
    deviceId: string,
    deviceName: string,
    systemName?: string,
  ): Promise<{ pairingId: string; code: string; expiresIn: number }> {
    return firstValueFrom(
      this.http.post<{ pairingId: string; code: string; expiresIn: number }>(
        '/api/auth/pairing/request',
        { ...(userId ? { userId } : {}), deviceName, systemName },
        { headers: { 'X-Device-Id': deviceId, 'X-Fliks-Pairing-Code': '1' } },
      ),
    );
  }

  pairingStatus(pairingId: string, deviceId: string): Promise<PairingStatusResponse> {
    return firstValueFrom(
      this.http.get<PairingStatusResponse>('/api/auth/pairing/status', {
        params: { pairingId },
        headers: { 'X-Device-Id': deviceId },
      }),
    );
  }

  pairingCancel(pairingId: string, deviceId: string): Promise<void> {
    return firstValueFrom(
      this.http.post<void>(`/api/auth/pairing/${pairingId}/cancel`, {}, {
        headers: { 'X-Device-Id': deviceId },
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  pairingPending(): Promise<PendingRequest[]> {
    return firstValueFrom(this.http.get<PendingRequest[]>('/api/auth/pairing/pending', { context: new HttpContext().set(SKIP_ERROR_TOAST, true) }));
  }

  pairingLookup(code: string): Promise<PairingLookup> {
    return firstValueFrom(
      this.http.post<PairingLookup>('/api/auth/pairing/lookup', { code }, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  /** `userId` signs the device in for that account (administrators only). */
  pairingApprove(code: string, pairingId?: string, userId?: number): Promise<void> {
    return firstValueFrom(
      this.http.post<void>('/api/auth/pairing/approve', { code, pairingId, userId }, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
  }

  pairingDeny(pairingId: string): Promise<void> {
    return firstValueFrom(
      this.http.post<void>(`/api/auth/pairing/${pairingId}/deny`, {}),
    );
  }

  /** Mirrors the post-success branch of `login()` so storage and `/auth/me` hydration are identical. */
  async loginWithToken(
    accessToken: string,
    refreshToken?: string,
    refreshTokenExpiresAt?: number,
  ): Promise<void> {
    await this.serverCache.clearAll();
    // The interceptor reads these for the /auth/me below; startSession then
    // makes them the stored session.
    this.adoptSessionTokens(accessToken, refreshToken ?? null);
    this.clockOff = this.accessTokenExpired();
    const raw = await firstValueFrom(this.http.get<LiveUser>('/api/auth/me'));
    const user = this.adoptLiveUser(raw);
    await this.startSession(user, {
      accessToken,
      refreshToken: refreshToken ?? '',
      refreshExpiresAt: secondsToMs(refreshTokenExpiresAt),
    });
    const activeUrl = this.serverConfig.serverUrl();
    if (activeUrl) {
      await this.serverConfig.addOrTouchKnownServer(activeUrl, {
        username: user.username,
      });
    }
  }

  // ---- Switching account / server without logging out ----

  /** Stored tokens are adopted as-is and rotated lazily on 401: a rotation whose new pair never reaches storage reads as theft and revokes every session.
   * Web rotates up-front since its cookie still belongs to the account being left. */
  async resumeSession(userId: number): Promise<ResumeOutcome> {
    const serverUrl = this.serverConfig.serverUrl();
    const stored = this.sessions.get(serverUrl, userId);
    if (!stored) return 'expired';

    this.clearInMemorySession();
    await this.serverCache.clearAll();
    await this.sessions.setActive(serverUrl, userId);
    this.adoptSessionTokens(stored.accessToken, stored.refreshToken, stored.tokenVersion);
    // Instant: the stored profile renders the app while /auth/me confirms it.
    this._user.set(stored.user);
    this._sessionEpoch.update((n) => n + 1);

    if (this.cookieAuth && !(await this.refreshAccessToken())) {
      // A rejected session is already gone; a network failure keeps it.
      const alive = !!this.sessions.get(serverUrl, userId);
      this.clearInMemorySession();
      return alive ? 'unreachable' : 'expired';
    }

    try {
      const raw = await firstValueFrom(this.http.get<LiveUser>('/api/auth/me'));
      // The server may answer as somebody else — a cookie that outlived its
      // account, a token that never belonged to this one.
      if (raw.id !== userId) {
        noteLogout('resume: /auth/me answered as another user');
        await this.sessions.remove(serverUrl, userId);
        this.clearInMemorySession();
        return 'expired';
      }
      const user = this.adoptLiveUser(raw);
      this._user.set(user);
      await this.sessions.updateUser(serverUrl, userId, user);
      return 'resumed';
    } catch (err) {
      const status = err instanceof HttpErrorResponse ? err.status : 0;
      if (status === 401 || status === 403) {
        noteLogout('resume: /auth/me refused', err);
        await this.sessions.remove(serverUrl, userId);
        this.clearInMemorySession();
        return 'expired';
      }
      // Offline or server down: keep the session and stay on the stored
      // profile, so downloaded media remains reachable.
      return 'resumed';
    }
  }

  /** Leave the current account without logging it out: its session stays
   *  stored, and the picker offers it back in one tap. */
  async beginUserSwitch(): Promise<void> {
    if (this.cookieAuth) {
      // An empty body clears the cookie and revokes nothing: still resumable.
      try {
        await firstValueFrom(
          this.http.post('/api/auth/logout', { targetId: currentTargetId() }),
        );
      } catch {
        /* best effort — the cookie expires on its own */
      }
    }
    await this.sessions.clearActive();
    this.clearInMemorySession();
    await this.serverCache.clearAll();
  }

  /** The app restarts: URLs resolved against the previous origin live on in DOM bindings, the player, cast and SSE. */
  async switchToServer(url: string): Promise<void> {
    await this.serverConfig.save(url);
    const canonical = this.serverConfig.serverUrl();
    await this.serverConfig.addOrTouchKnownServer(canonical);
    const resumable = this.sessions.forServer(canonical)[0] ?? null;
    if (resumable) {
      await this.sessions.setActive(resumable.serverUrl, resumable.user.id);
    } else {
      await this.sessions.clearActive();
    }
    this.clearInMemorySession();
    await this.serverCache.clearAll();
    await this.stopNativeAudio();
    restartApp();
  }

  /** Resolves true when usable credentials are in place (fresh or adopted from another tab): a "retry the request now" signal, the token lands on {@link accessToken}.
   * Single-flight; a server rejection drops the session, network/5xx keeps the tokens. */
  async refreshAccessToken(): Promise<boolean> {
    if (this._refreshInFlight) return this._refreshInFlight;
    if (!this._refreshToken) return false;
    this._refreshInFlight = this.runRefresh().finally(() => {
      this._refreshInFlight = null;
    });
    return this._refreshInFlight;
  }

  /** Rotation invalidates the presented token, so racing tabs would replay a rotated one and the server revokes every session; Web Locks serialise tabs.
   * Native/TV run one webview and rely on {@link _refreshInFlight}. */
  private async runRefresh(): Promise<boolean> {
    const versionAtStart = this._tokenVersion;
    const lockMgr =
      typeof navigator !== 'undefined' ? navigator.locks : undefined;
    if (this.cookieAuth && lockMgr) {
      return lockMgr.request('fliks-token-refresh', () =>
        this.rotateOrAdopt(versionAtStart),
      );
    }
    return this.rotateOrAdopt(versionAtStart);
  }

  /** If another tab already rotated while we waited for the lock, adopt its token instead of replaying a revoked one. */
  private async rotateOrAdopt(versionAtStart: number): Promise<boolean> {
    const stored = await this.readStoredRefreshToken();
    if (this.cookieAuth && stored.token && stored.version > versionAtStart) {
      this.adoptRefreshToken(stored);
      return true;
    }
    // Memory wins unless storage holds a strictly newer rotation.
    if (stored.token && stored.version > this._tokenVersion) {
      return this.doRefresh(stored.token, stored.version);
    }
    return this.doRefresh(this._refreshToken ?? stored.token, this._tokenVersion);
  }

  private adoptRefreshToken(stored: { token: string | null; version: number }): void {
    this._refreshToken = stored.token;
    this._tokenVersion = stored.version;
  }

  private async doRefresh(refresh: string | null, sentVersion: number): Promise<boolean> {
    if (!refresh) return false;
    // Captured before the round-trip: the rotated pair belongs to THIS session,
    // and the user may switch account or server while we are in flight.
    const target = this.sessions.active();
    const epoch = untracked(this._sessionEpoch);
    if (target && target.serverUrl !== this.serverConfig.serverUrl()) {
      // Sending this token would hand one server's credential to another host.
      return false;
    }
    try {
      const res = await firstValueFrom(
        // Never the user's own action: the request or event stream it serves reports the failure.
        this.http.post<TokenPairResponse>('/api/auth/refresh', { refreshToken: refresh }, {
          // Requests wait on it: a dead link must not hold them for ever.
          context: new HttpContext().set(SKIP_ERROR_TOAST, true).set(API_TIMEOUT_MS, 15_000),
        }),
      );
      // Persisted first, with nothing awaited in between: the presented token
      // is already revoked server-side, so the new pair must not be lost.
      if (target) {
        await this.sessions.updateTokens(target.serverUrl, target.user.id, {
          accessToken: this.cookieAuth ? null : res.accessToken,
          refreshToken: res.refreshToken,
          refreshExpiresAt: secondsToMs(res.refreshTokenExpiresAt),
        });
      }
      // Another session took over: installing the pair here would authenticate this screen as that account.
      if (untracked(this._sessionEpoch) !== epoch) return false;
      this._accessToken = res.accessToken;
      this.clockOff = this.accessTokenExpired();
      this._refreshToken = res.refreshToken;
      this._tokenVersion = this.sessions.active()?.tokenVersion ?? this._tokenVersion + 1;
      return true;
    } catch (err) {
      const status = err instanceof HttpErrorResponse ? err.status : 0;
      // 4xx is a server rejection; 0 or 5xx is transient, so keep the tokens.
      if (status < 400 || status >= 500) return false;
      if (untracked(this._sessionEpoch) !== epoch) {
        // The refused credentials belong to a session we have already left.
        noteLogout('refresh refused for a session already left', err);
        if (target) await this.sessions.remove(target.serverUrl, target.user.id);
        return false;
      }
      // Another tab may have rotated meanwhile: then our token was merely
      // stale, not dead — adopt the new one and let the caller retry.
      // The native shell persists its rotation a moment after the server accepts it: allow it ~2 s.
      let stored = await this.readStoredRefreshToken();
      for (let i = 0; i < 5 && !(stored.token && stored.version > sentVersion) && err instanceof HttpErrorResponse && err.status === 401; i++) {
        await new Promise((r) => setTimeout(r, 400));
        stored = await this.readStoredRefreshToken();
      }
      if (stored.token && stored.version > sentVersion) {
        this.adoptRefreshToken(stored);
        if (!this.cookieAuth) {
          this._accessToken = this.sessions.active()?.accessToken ?? this._accessToken;
        }
        return true;
      }
      const rerun = await this.silentRerunProvider(err);
      await this.dropActiveSession('refresh refused', err, false);
      if (rerun) this.oidcBegin(rerun.providerId, { silent: true, expectUserId: rerun.userId }).catch(() => noteOidcFailure());
      return false;
    }
  }

  /** Mints (or reuses while more than 30 min of life remain) the token for one media file. Playback URLs bake it
   *  at `engine.load()`, so a stream outlives it only within the server TTL; heartbeats call this to keep later
   *  URLs fresh. Single-flight per file. */
  async ensureStreamToken(mediaFileId: number): Promise<string | null> {
    const minRemaining = 30 * 60 * 1000;
    const cached = this._streamTokens.get(mediaFileId);
    if (cached && cached.expiresAt - Date.now() > minRemaining) {
      this._streamToken.set(cached.token);
      return cached.token;
    }
    const inFlight = this._streamTokensInFlight.get(mediaFileId);
    if (inFlight) return inFlight;
    const epoch = this._sessionEpoch();
    const minted = (async () => {
      try {
        const mint = () =>
          firstValueFrom(
            // Every caller handles a null token; a toast would land over the player's own error card.
            this.http.post<{ streamToken: string; expiresAt: number }>(
              '/api/auth/stream-token',
              { mediaFileId },
              { context: new HttpContext().set(SKIP_ERROR_TOAST, true) },
            // Single-flight: a mint left pending by a dead link would hold every later caller.
            ).pipe(timeout(15_000)),
          );
        // One retry rides out a server blip; a second failure returns null.
        const res = await mint().catch(async () => {
          await new Promise((r) => setTimeout(r, 500));
          return mint();
        });
        // A token of an ended session must not outlive it.
        if (epoch !== this._sessionEpoch()) return null;
        this._streamTokens.set(mediaFileId, { token: res.streamToken, expiresAt: res.expiresAt });
        this._streamToken.set(res.streamToken);
        return res.streamToken;
      } catch {
        return null;
      } finally {
        this._streamTokensInFlight.delete(mediaFileId);
      }
    })();
    this._streamTokensInFlight.set(mediaFileId, minted);
    return minted;
  }

  /** A days-long token for one file's offline download: the engine data plane only, ended by sign-out. The server meters the download here, so a quota or policy refusal rejects with its coded error. The caller keeps it with the task; null for a server without the route (404), whose downloads carry the session token. */
  async mintDownloadToken(mediaFileId: number): Promise<{ token: string; expiresAt: number } | null> {
    const epoch = this._sessionEpoch();
    const res = await firstValueFrom(
      this.http.post<{ downloadToken: string; expiresAt: number }>('/api/auth/download-token', { mediaFileId }),
    ).catch((err: unknown) => {
      if (err instanceof HttpErrorResponse && err.status === 404) return null;
      throw err;
    });
    if (epoch !== this._sessionEpoch()) throw new Error('session ended while minting a download token');
    return res && { token: res.downloadToken, expiresAt: res.expiresAt };
  }

  /** A single-use ticket for the events stream (valid 30 s); null only for a server without the route (404), any other failure rejects. */
  mintEventTicket(): Promise<string | null> {
    return firstValueFrom(
      this.http.post<{ ticket: string }>('/api/system/events/ticket', {}, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    ).then(
      (r) => r.ticket,
      (err: unknown) => {
        if (err instanceof HttpErrorResponse && err.status === 404) return null;
        throw err;
      },
    );
  }

  /** Mails a reset link in `locale`; the answer never says whether the account exists. */
  async requestPasswordReset(login: string, locale: string): Promise<void> {
    await firstValueFrom(
      this.http.post(
        '/api/auth/password-reset',
        { login, locale },
        { context: new HttpContext().set(SKIP_ERROR_TOAST, true) },
      ),
    );
  }

  async confirmPasswordReset(token: string, password: string): Promise<void> {
    await firstValueFrom(
      this.http.post(
        '/api/auth/password-reset/confirm',
        { token, password },
        { context: new HttpContext().set(SKIP_ERROR_TOAST, true) },
      ),
    );
  }

  register(username: string, password: string, email?: string) {
    return firstValueFrom(
      this.http.post<LiveUser>('/api/auth/register', { username, password, email }),
    );
  }

  /** Hydrate la session au démarrage depuis le stockage, puis /auth/me. */
  async hydrateFromServer(): Promise<void> {
    if (this._user()) return;
    const snapshot = this.loadPersistedSession();
    if (snapshot) this._user.set(snapshot);
    try {
      const raw = await firstValueFrom(this.http.get<LiveUser>('/api/auth/me'));
      const user = this.adoptLiveUser(raw);
      this._user.set(user);
      await this.rememberUser(user);
    } catch {
      // Offline: keep the stored profile so downloads stay reachable; dead credentials are dropped by the interceptor.
    }
  }

  /** Re-fetches /auth/me even when cached, e.g. after the backend clears requirePasswordChange. */
  async refreshUser(): Promise<void> {
    try {
      const raw = await firstValueFrom(this.http.get<LiveUser>('/api/auth/me'));
      const user = this.adoptLiveUser(raw);
      this._user.set(user);
      await this.rememberUser(user);
    } catch {
      // Keep the previous user — refresh is best-effort.
    }
  }

  /** Locally merge fields into the current user after a self-update, so signal
   *  consumers react without a round-trip to /auth/me. */
  patchUser(partial: Partial<User>): void {
    this._user.update((u) => (u ? { ...u, ...partial } : u));
    const user = this._user();
    if (user) void this.rememberUser(user);
  }

  /** Pour le garde de route : session stockée sinon cookie web. */
  ensureAuthenticated(): Observable<boolean> {
    if (this._user()) return of(true);

    // A stored session is enough to render: adopt its profile now and validate
    // in the background, so a cold (or offline) start doesn't block on network.
    const snapshot = this.loadPersistedSession();
    if (snapshot) {
      this._user.set(snapshot);
      this.validateSessionInBackground();
      return of(true);
    }

    return this.http.get<LiveUser>('/api/auth/me').pipe(
      tap((raw) => {
        const u = this.adoptLiveUser(raw);
        this._user.set(u);
        void this.rememberUser(u);
      }),
      map(() => true),
      catchError(() => {
        this._user.set(null);
        return of(false);
      }),
    );
  }

  /** A rejection that survived the interceptor's rotation means dead credentials; network errors are ignored to stay usable offline. */
  private validateSessionInBackground(): void {
    this.http.get<LiveUser>('/api/auth/me').subscribe({
      next: (raw) => {
        const user = this.adoptLiveUser(raw);
        this._user.set(user);
        void this.rememberUser(user);
      },
      error: (err: unknown) => {
        const status = (err as { status?: number })?.status ?? 0;
        if (status === 401 || status === 403) void this.dropActiveSession('/auth/me refused', err, false);
      },
    });
  }

  /** Where the next sign-in lands instead of the home page (kept across the provider's redirect). */
  returnAfterSignIn(url: string): void {
    try {
      sessionStorage.setItem(SIGN_IN_RETURN_KEY, url);
    } catch {
      // storage unavailable: the sign-in lands on the home page
    }
  }

  takeSignInReturn(): string {
    try {
      const url = sessionStorage.getItem(SIGN_IN_RETURN_KEY);
      sessionStorage.removeItem(SIGN_IN_RETURN_KEY);
      return sameOriginPath(url) ?? '/';
    } catch {
      return '/';
    }
  }

  async logout(opts: { keepDownloads?: boolean } = {}): Promise<void> {
    // Lazy: PushService reads this service. The server session is still valid here, so its row can be deleted.
    await this.injector.get(PushService).release().catch(() => undefined);
    if (!opts.keepDownloads) await this.deleteDownloads();
    const refresh = this._refreshToken;
    const endSessionUrl = await this.oidcEndSessionUrl();
    try {
      await firstValueFrom(
        this.http.post('/api/auth/logout', {
          ...(refresh ? { refreshToken: refresh } : {}),
          // Names the device signing out, so the server leaves this account's
          // other devices registered as remote targets.
          targetId: currentTargetId(),
        }),
      );
    } finally {
      const userId = this.sessions.active()?.user.id;
      if (userId !== undefined) rememberProvider(this.serverConfig.serverUrl(), userId, null);
      await this.dropActiveSession('user logout', undefined, false);
      if (endSessionUrl) location.assign(endSessionUrl);
    }
  }

  // ---- Session state ----

  /** Install a session as the signed-in one: memory, storage, active pointer. */
  private async startSession(user: User, tokens: SessionTokens): Promise<void> {
    this.adoptSessionTokens(tokens.accessToken, tokens.refreshToken || null);
    this._user.set(user);
    if (tokens.refreshToken) {
      const serverUrl = this.serverConfig.serverUrl();
      await this.sessions.save({
        serverUrl,
        user,
        // Web rides the httpOnly cookie; a second copy would add exposure only.
        accessToken: this.cookieAuth ? null : tokens.accessToken,
        refreshToken: tokens.refreshToken,
        refreshExpiresAt: tokens.refreshExpiresAt,
        lastUsedAt: Date.now(),
      });
      await this.sessions.setActive(serverUrl, user.id);
      this._tokenVersion = this.sessions.get(serverUrl, user.id)?.tokenVersion ?? 0;
    } else {
      // Nothing to resume later, so nothing may stay flagged as signed in.
      await this.sessions.clearActive();
    }
    this._sessionEpoch.update((n) => n + 1);
  }

  /** A sign-out the user asks for deletes the account's downloads, files and server sessions included. Lazy: DownloadManagerService reads this service. */
  private async deleteDownloads(): Promise<void> {
    try {
      await this.injector.get(DownloadManagerService).deleteAll();
    } catch {
      /* best effort: sign-out goes on */
    }
  }

  /** Forget the signed-in session locally and send the user back to the picker. Used by logout and by a terminal
   *  credential rejection; downloads stay, scoped to the account that made them. */
  private async dropActiveSession(reason: string, err?: unknown, autoLaunch = true): Promise<void> {
    noteLogout(reason, err);
    const active = this.sessions.active();
    if (active) await this.sessions.remove(active.serverUrl, active.user.id);
    this.clearInMemorySession();
    await this.serverCache.clearAll();
    // A visitor of a share needs no account: a dead session must not throw them off the page.
    if (isPublicShareUrl(this.injector.get(Location).path())) return;
    void this.router.navigate(['/select-user'], {
      replaceUrl: true,
      queryParams: autoLaunch ? undefined : { autoLaunch: 0 },
    });
  }

  private adoptSessionTokens(
    accessToken: string | null,
    refreshToken: string | null,
    version = 0,
  ): void {
    this._accessToken = accessToken;
    this._refreshToken = refreshToken;
    this._tokenVersion = version;
    this.resetStreamToken();
  }

  /** Drop everything session-bound from memory, leaving stored sessions alone. */
  private clearInMemorySession(): void {
    void this.stopNativeAudio();
    this._refreshInFlight = null;
    this._streamTokensInFlight.clear();
    this.adoptSessionTokens(null, null);
    this._user.set(null);
    this._serverFeatures.set([]);
    this._sessionEpoch.update((n) => n + 1);
  }

  /** The native player outlives the WebView and holds the queue of the account being left. */
  private stopNativeAudio(): Promise<void> {
    return this.nativeAudio?.stop().catch(() => undefined) ?? Promise.resolve();
  }

  /** The stream token authenticates playback URLs as one account — it must
   *  never outlive the session that minted it. */
  private resetStreamToken(): void {
    this._streamToken.set(null);
    this._streamTokens.clear();
  }

  /** Adopt the stored session into memory and return its profile. Synchronous
   *  and idempotent: the store is loaded before bootstrap, so guards can use it. */
  loadPersistedSession(): User | null {
    const active = this.sessions.active();
    if (!active) return null;
    if (!this._refreshToken) {
      this.adoptSessionTokens(active.accessToken, active.refreshToken, active.tokenVersion);
    }
    return active.user;
  }

  /** Keep the stored profile in step with the server. */
  private async rememberUser(user: User): Promise<void> {
    const active = this.sessions.active();
    if (active) {
      await this.sessions.updateUser(active.serverUrl, active.user.id, user);
    }
  }

  /** Freshest persisted token. Re-read from storage on web, where another tab
   *  may have rotated it while we waited for the lock. */
  private async readStoredRefreshToken(): Promise<{ token: string | null; version: number }> {
    await this.sessions.load();
    const active = this.sessions.active();
    return { token: active?.refreshToken ?? null, version: active?.tokenVersion ?? 0 };
  }
}

const LAST_LOGOUT_KEY = 'fliks.lastLogout';

/** Why this device last lost its session: console for the desktop log, storage for native where the console is unreadable. */
function noteLogout(reason: string, err?: unknown): void {
  const http = err instanceof HttpErrorResponse ? err : null;
  const entry = {
    at: new Date().toISOString(),
    reason,
    status: http?.status,
    message: (http?.error as { message?: unknown } | null)?.message ?? http?.statusText,
    url: http?.url?.replace(/\?.*$/, ''),
  };
  console.warn('[auth] session dropped', JSON.stringify(entry));
  try {
    localStorage.setItem(LAST_LOGOUT_KEY, JSON.stringify(entry));
  } catch {
    /* storage unavailable: the console line still records it */
  }
}
