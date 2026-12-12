import { Component, ElementRef, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { LibrariesApiService } from '../../../core/services/api/libraries-api.service';
import { MusicApiService, type MusicSearchResult } from '../../../core/services/api/music-api.service';
import type { KaraokeRequestSource } from '../../../core/services/api/karaoke.models';
import { DeviceService } from '../../../core/services/device.service';
import { KaraokeRequestsService } from '../../../core/services/karaoke/karaoke-requests.service';
import { preselect } from '../../components/add-dialog/add-plan';
import { musicItems, type MusicItem } from '../../../features/search/music-rows';
import { icons } from '../../icons';

const DEBOUNCE_MS = 300;
const MIN_CHARS = 2;
const LIMIT = 20;

/** Picks a song to sing: library tracks first, then the catalog; one tap sends the request. */
@Component({
  selector: 'app-karaoke-search',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './karaoke-search.html',
})
export class KaraokeSearchComponent {
  protected readonly icons = icons;
  protected readonly requests = inject(KaraokeRequestsService);
  private readonly music = inject(MusicApiService);
  private readonly libraries = inject(LibrariesApiService);
  private readonly translate = inject(TranslateService);
  protected readonly bottom = inject(DeviceService).isTouch;
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');

  protected readonly query = signal('');
  protected readonly result = signal<MusicSearchResult | null>(null);
  protected readonly loading = signal(false);
  protected readonly sending = signal<ReadonlySet<string>>(new Set());
  private timer: ReturnType<typeof setTimeout> | undefined;
  private abort: AbortController | undefined;

  constructor() {
    effect(() => {
      const open = this.requests.searchOpen();
      untracked(() => {
        const el = this.dialog().nativeElement;
        if (open && !el.open) el.showModal();
        else if (!open && el.open) el.close();
      });
    });
  }

  protected rows(): MusicItem[] {
    const r = this.result();
    if (!r) return [];
    return musicItems({ localTracks: r.library.tracks, recordings: r.catalog.recordings, localAlbums: [], albumHits: [], localArtists: [], artistHits: [] }).tracks;
  }

  protected onInput(value: string): void {
    this.query.set(value);
    clearTimeout(this.timer);
    this.abort?.abort();
    if (value.trim().length < MIN_CHARS) {
      this.result.set(null);
      this.loading.set(false);
      return;
    }
    this.loading.set(true);
    this.timer = setTimeout(() => void this.search(value.trim()), DEBOUNCE_MS);
  }

  private async search(q: string): Promise<void> {
    this.abort = new AbortController();
    try {
      this.result.set(await this.music.search(q, { limit: LIMIT, catalog: true }, this.abort.signal));
      this.loading.set(false);
    } catch (e) {
      if ((e as Error).name !== 'AbortError') this.loading.set(false);
    }
  }

  private source(i: MusicItem): KaraokeRequestSource | null {
    if (i.itemId !== null) return { itemId: i.itemId };
    const r = i.recording;
    if (!r) return null;
    return { provider: r.provider, externalId: r.externalId, albumExternalId: r.album.externalId, releaseId: r.release?.externalId, title: r.title, artist: r.artists[0] };
  }

  /** The label of a row's chip: its request while one runs, else whether a library track is prepared. */
  protected chip(i: MusicItem): string {
    const src = this.source(i);
    const active = src ? this.requests.activeFor(src) : undefined;
    if (active) return this.translate.instant(`karaoke.request.state.${active.state}`, { pct: active.progress ?? 0 }) as string;
    if (i.itemId === null) return '';
    const tag = this.result()?.library.tracks.find((t) => t.itemId === i.itemId)?.karaoke;
    return this.translate.instant(tag?.state === 'ready' ? 'karaoke.request.prepared' : 'karaoke.request.not_prepared') as string;
  }

  protected busy(i: MusicItem): boolean {
    const src = this.source(i);
    return this.sending().has(i.key) || (!!src && !!this.requests.activeFor(src));
  }

  protected async pick(i: MusicItem): Promise<void> {
    const src = this.source(i);
    if (!src || this.busy(i)) return;
    this.sending.update((s) => new Set(s).add(i.key));
    try {
      const libraryId = 'itemId' in src ? undefined : preselect(await this.libraries.listMine(), 'album')?.id;
      await this.requests.request(src, libraryId);
    } catch {
      /* the interceptor toasted the refusal */
    } finally {
      this.sending.update((s) => {
        const n = new Set(s);
        n.delete(i.key);
        return n;
      });
    }
  }

  protected close(): void {
    this.requests.searchOpen.set(false);
  }

  protected onClosed(): void {
    clearTimeout(this.timer);
    this.abort?.abort();
    this.requests.searchOpen.set(false);
  }
}
