import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';
import { KaraokeApiService } from '../api/karaoke-api.service';
import type { KaraokeRequest, KaraokeRequestSource } from '../api/karaoke.models';
import { LibrariesApiService } from '../api/libraries-api.service';
import { MusicApiService } from '../api/music-api.service';
import { RequestsService } from '../api/requests.service';
import { AudioPlayerService } from '../audio-player/audio-player.service';
import { AuthService } from '../auth.service';
import { sameItem } from '../party/party-item';
import { preselect } from '../../../shared/components/add-dialog/add-plan';
import { PartyService } from '../party/party.service';
import { SseService } from '../sse.service';
import { ToastService } from '../toast.service';
import { KaraokeService } from './karaoke.service';

const LOCAL_KEY = 'karaoke.requests.local';
const UP_NEXT = 3;
const ENDED = new Set<KaraokeRequest['state']>(['ready', 'failed', 'cancelled']);
const ACTIVE = new Set<KaraokeRequest['state']>(['searching', 'approval', 'downloading', 'preparing']);

/** Sing requests of the signed-in user, or of the joined party: one gesture adds a song and queues it once ready. */
@Injectable({ providedIn: 'root' })
export class KaraokeRequestsService {
  private readonly api = inject(KaraokeApiService);
  private readonly music = inject(MusicApiService);
  private readonly libraries = inject(LibrariesApiService);
  private readonly requestsApi = inject(RequestsService);
  private readonly player = inject(AudioPlayerService);
  private readonly auth = inject(AuthService);
  private readonly party = inject(PartyService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly karaoke = inject(KaraokeService);
  private readonly serverVersion = inject(ServerVersionService);

  readonly list = signal<KaraokeRequest[]>([]);
  /** The search sheet, opened from the stage and the queue panel. */
  readonly searchOpen = signal(false);
  readonly enabled = computed(() => !!this.karaoke.status()?.enabled && this.serverVersion.supports(SERVER_SINCE.karaokeRequests));
  /** The party the requests belong to, null when singing alone. */
  readonly partyId = computed(() => (this.party.active() ? (this.party.party()?.id ?? null) : null));
  /** Requests of this scope still on their way to the queue. */
  readonly pending = computed(() => this.list().filter((r) => ACTIVE.has(r.state) && r.partyId === this.partyId()));
  /** The next programme rows on the party's display, then the requests still on their way, with their singers. */
  readonly upNext = computed(() => {
    const queued: { title: string; singer: string; request?: KaraokeRequest }[] = [];
    if (this.party.active() && this.party.isHost()) {
      const rows = this.party.programme();
      const now = this.party.item();
      const at = now ? rows.findIndex((r) => sameItem(r, now)) : -1;
      queued.push(
        ...rows
          .slice(at + 1)
          .filter((r) => !r.hidden)
          .slice(0, UP_NEXT)
          .map((r) => ({ title: r.title, singer: this.party.userName(r.addedBy) })),
      );
    }
    return [...queued, ...this.pending().slice(0, UP_NEXT).map((r) => ({ title: r.title, singer: this.party.active() ? r.by.username : '', request: r }))];
  });
  readonly canApprove = computed(() => this.auth.hasPermission('requests.manage'));
  private loaded = false;
  private scope = this.partyId();

  constructor() {
    if (this.stored().length) void this.refresh();
    effect(() => {
      const scope = this.partyId();
      untracked(() => {
        if (scope === this.scope) return;
        this.scope = scope;
        if (this.loaded) void this.refresh();
      });
    });
    inject(SseService).karaokeEvents.subscribe((e) => {
      if (e.type === 'sse.connected') {
        if (this.loaded || this.stored().length) void this.refresh();
      } else if (e.type === 'karaoke.request_changed') {
        this.upsert(e as unknown as KaraokeRequest, true);
      }
    });
  }

  openSearch(): void {
    this.searchOpen.set(true);
  }

  /** Reads the requests of the scope, then queues the solo songs that got ready while nobody listened. */
  async refresh(): Promise<void> {
    this.loaded = true;
    const scope = this.partyId();
    try {
      const rows = await this.api.requests(scope ?? undefined);
      if (scope !== this.partyId()) return;
      const ended = new Map(this.list().filter((r) => ENDED.has(r.state)).map((r) => [r.id, r]));
      this.list.set(rows.map((r) => (ended.has(r.id) && !ENDED.has(r.state) ? ended.get(r.id)! : r)));
      for (const r of this.list()) if (r.state === 'ready') this.queueOwn(r);
    } catch {
      /* the next event or open reads again */
    }
  }

  /** A catalog song goes to the user's preferred album library. */
  async request(source: KaraokeRequestSource): Promise<KaraokeRequest> {
    const partyId = this.partyId() ?? undefined;
    const libraryId = 'itemId' in source ? undefined : preselect(await this.libraries.listMine(), 'album')?.id;
    const row = await this.api.createRequest({ ...source, partyId, libraryId });
    if (partyId === undefined) this.remember(row.id, true);
    this.upsert(row, true);
    return row;
  }

  /** A fresh request of the same source: the old row stays as it ended. */
  retry(row: KaraokeRequest): Promise<KaraokeRequest> {
    return this.request(row.source);
  }

  async cancel(row: KaraokeRequest): Promise<void> {
    await this.api.cancelRequest(row.id);
    this.upsert({ ...row, state: 'cancelled' }, false);
  }

  async approve(row: KaraokeRequest): Promise<void> {
    if (row.approvalId !== null) await this.requestsApi.approve(row.approvalId, {});
  }

  /** The state word, with the percentage once the server reports one. */
  stateLabel(r: KaraokeRequest): string {
    const word = this.translate.instant(`karaoke.request.state.${r.state}`) as string;
    return r.progress !== null && (r.state === 'downloading' || r.state === 'preparing') ? `${word} ${r.progress} %` : word;
  }

  canCancel(r: KaraokeRequest): boolean {
    return r.by.userId === this.auth.user()?.id;
  }

  /** The request a search hit is already covered by. */
  activeFor(source: KaraokeRequestSource): KaraokeRequest | undefined {
    return this.pending().find((r) => ('itemId' in source ? r.itemId === source.itemId : 'itemId' in r.source ? false : r.source.provider === source.provider && r.source.externalId === source.externalId));
  }

  private upsert(row: KaraokeRequest, announce: boolean): void {
    const prev = this.list().find((r) => r.id === row.id);
    if (prev && ENDED.has(prev.state) && !ENDED.has(row.state)) {
      if (prev.state === 'ready') this.queueOwn(prev);
      return;
    }
    this.list.update((l) => (prev ? l.map((r) => (r.id === row.id ? row : r)) : [...l, row]));
    if (announce && prev?.state !== row.state && row.by.userId === this.auth.user()?.id) this.onEnded(row);
  }

  private onEnded(row: KaraokeRequest): void {
    if (row.state === 'ready') {
      const warning = row.warning ? this.words(`karaoke.request.warning.${row.warning}`) : '';
      const ready = this.translate.instant('karaoke.request.ready', { title: row.title }) as string;
      if (warning) this.toast.warning(`${ready} ${warning}`);
      else this.toast.success(ready);
      this.queueOwn(row);
    } else if (row.state === 'failed') {
      this.remember(row.id, false);
      const code = row.error ?? 'failed';
      const text = this.words(code.startsWith('party.') ? code : `karaoke.request.error.${code}`) || this.words('karaoke.request.error.failed');
      this.toast.warning(`${row.title}: ${text}`, 8000, { label: this.translate.instant('karaoke.request.retry') as string, run: () => void this.retry(row) });
    }
  }

  private words(key: string): string {
    const t = this.translate.instant(key) as string;
    return t === key ? '' : t;
  }

  /** Without a party the creating device queues the track itself, once. */
  private queueOwn(row: KaraokeRequest): void {
    if (this.remember(row.id, false) && row.itemId !== null) void this.music.trackRequests([row.itemId]).then((t) => this.player.enqueueTracks(t, 'last'));
  }

  private stored(): number[] {
    try {
      return JSON.parse(sessionStorage.getItem(LOCAL_KEY) ?? '[]') as number[];
    } catch {
      return [];
    }
  }

  /** Ids created on this device without a party, kept for the tab's life; returns whether `id` was one. */
  private remember(id: number, add: boolean): boolean {
    let ids = this.stored();
    const had = ids.includes(id);
    if (add === had) return had;
    ids = add ? [...ids, id] : ids.filter((i) => i !== id);
    try {
      sessionStorage.setItem(LOCAL_KEY, JSON.stringify(ids));
    } catch {
      /* storage unavailable: the queue step is skipped */
    }
    return had;
  }
}
