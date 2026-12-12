import { Injectable, computed, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { KaraokeApiService } from '../api/karaoke-api.service';
import type { KaraokeRequest, KaraokeRequestSource } from '../api/karaoke.models';
import { MusicApiService } from '../api/music-api.service';
import { RequestsService } from '../api/requests.service';
import { AudioPlayerService } from '../audio-player/audio-player.service';
import { AuthService } from '../auth.service';
import { sameItem } from '../party/party-item';
import { PartyService } from '../party/party.service';
import { SseService } from '../sse.service';
import { ToastService } from '../toast.service';
import { KaraokeService } from './karaoke.service';

const LOCAL_KEY = 'karaoke.requests.local';
const UP_NEXT = 3;
const ACTIVE = new Set<KaraokeRequest['state']>(['searching', 'approval', 'downloading', 'preparing']);

/** Sing requests of the signed-in user, or of the joined party: one gesture adds a song and queues it once ready. */
@Injectable({ providedIn: 'root' })
export class KaraokeRequestsService {
  private readonly api = inject(KaraokeApiService);
  private readonly music = inject(MusicApiService);
  private readonly requestsApi = inject(RequestsService);
  private readonly player = inject(AudioPlayerService);
  private readonly auth = inject(AuthService);
  private readonly party = inject(PartyService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly karaoke = inject(KaraokeService);

  readonly list = signal<KaraokeRequest[]>([]);
  /** The search sheet, opened from the stage and the queue panel. */
  readonly searchOpen = signal(false);
  readonly enabled = computed(() => !!this.karaoke.status()?.enabled);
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
    return [...queued, ...this.pending().map((r) => ({ title: r.title, singer: this.party.active() ? r.by.username : '', request: r }))];
  });
  readonly canApprove = computed(() => this.auth.hasPermission('requests.manage'));
  private loaded = false;

  constructor() {
    inject(SseService).karaokeEvents.subscribe((e) => {
      if (e.type === 'sse.connected') {
        if (this.loaded) void this.refresh();
      } else if (e.type === 'karaoke.request_changed') {
        this.upsert(e as unknown as KaraokeRequest, true);
      }
    });
  }

  openSearch(): void {
    this.searchOpen.set(true);
  }

  /** Reads the requests of the scope, on stage or party open. */
  async refresh(): Promise<void> {
    this.loaded = true;
    try {
      this.list.set(await this.api.requests(this.partyId() ?? undefined));
    } catch {
      /* the next event or open reads again */
    }
  }

  async request(source: KaraokeRequestSource, libraryId?: number): Promise<KaraokeRequest> {
    const partyId = this.partyId() ?? undefined;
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

  /** The request a search hit is already covered by. */
  activeFor(source: KaraokeRequestSource): KaraokeRequest | undefined {
    return this.pending().find((r) => ('itemId' in source ? r.itemId === source.itemId : 'itemId' in r.source ? false : r.source.provider === source.provider && r.source.externalId === source.externalId));
  }

  private upsert(row: KaraokeRequest, announce: boolean): void {
    const prev = this.list().find((r) => r.id === row.id);
    this.list.update((l) => (prev ? l.map((r) => (r.id === row.id ? row : r)) : [...l, row]));
    if (announce && prev?.state !== row.state && row.by.userId === this.auth.user()?.id) this.onEnded(row);
  }

  private onEnded(row: KaraokeRequest): void {
    if (row.state === 'ready') {
      const warning = row.warning ? this.words(`karaoke.request.warning.${row.warning}`) : '';
      const ready = this.translate.instant('karaoke.request.ready', { title: row.title }) as string;
      if (warning) this.toast.warning(`${ready} ${warning}`);
      else this.toast.success(ready);
      if (this.remember(row.id, false) && row.itemId !== null) void this.queueLocally(row.itemId);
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

  /** Without a party the creating device queues the track itself. */
  private async queueLocally(itemId: number): Promise<void> {
    this.player.enqueueTracks(await this.music.trackRequests([itemId]), 'last');
  }

  /** Ids created on this device without a party, kept for the tab's life; returns whether `id` was one. */
  private remember(id: number, add: boolean): boolean {
    let ids: number[] = [];
    try {
      ids = JSON.parse(sessionStorage.getItem(LOCAL_KEY) ?? '[]') as number[];
    } catch {
      /* corrupt or unavailable: starts empty */
    }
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
