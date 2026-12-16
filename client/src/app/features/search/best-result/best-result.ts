import { Component, ElementRef, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { MediaService, type Media } from '../../../core/services/api/media.service';
import { MusicApiService } from '../../../core/services/api/music-api.service';
import type { Discography } from '../../../core/services/api/music.models';
import { MusicDownloadsService } from '../../../core/services/music-downloads.service';
import { asAlbumMedia } from '../../media-detail/album/album-media';
import { formatDuration } from '../../music/music-utils';
import { HitStateComponent } from '../hit-state/hit-state';
import { stampCover } from '../cover-stamp';
import { partialOf, type MusicItem } from '../music-rows';

const ROW_REM = 1.75;
const MAX_ROWS = 6;

/** The hit a query names exactly, above the lists; its extra fetch never holds the lists back. */
@Component({
  selector: 'app-best-result',
  imports: [TranslatePipe, TranslatePluralPipe, LucideDynamicIcon, HitStateComponent],
  templateUrl: './best-result.html',
})
export class BestResultComponent {
  protected readonly icons = icons;
  protected readonly formatTime = formatDuration;
  private readonly mediaApi = inject(MediaService);
  private readonly musicApi = inject(MusicApiService);
  private readonly downloads = inject(MusicDownloadsService);
  private readonly player = inject(AudioPlayerService);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  readonly item = input.required<MusicItem>();
  readonly canAct = input(false);
  readonly auto = input(false);
  readonly add = output<MusicItem>();
  /** The item to open, carrying the album the card loaded. */
  readonly open = output<MusicItem>();

  protected readonly media = signal<Media | null>(null);
  protected readonly disco = signal<Discography | null>(null);
  protected readonly loading = signal(false);

  protected readonly tracks = computed(() => asAlbumMedia(this.media())?.album.tracks.filter((t) => !t.orphaned) ?? []);
  /** The counts of the album the card shows: the loaded tracks over what the search knew. */
  protected readonly counts = computed(() => {
    const t = this.tracks();
    const i = this.item();
    return t.length ? { kind: 'album' as const, trackCount: t.length, ownedTrackCount: t.filter((x) => x.hasFile).length } : { kind: 'album' as const, trackCount: i.trackCount, ownedTrackCount: i.ownedTrackCount };
  });
  protected readonly partial = computed(() => partialOf(this.counts()));
  protected readonly owned = computed(() => this.counts().ownedTrackCount ?? 0);
  /** The same height before and after the tracks load. */
  protected readonly listRem = computed(() => Math.min(this.tracks().length || this.item().trackCount || MAX_ROWS, MAX_ROWS) * ROW_REM);
  protected readonly showTracks = computed(() => this.item().kind === 'album' && this.item().mediaId != null);
  protected readonly canAdd = computed(() => this.item().state !== 'owned');
  protected readonly trackIsOwned = computed(() => this.item().state === 'owned' && this.item().itemId != null);
  protected readonly duration = computed(() => formatDuration(this.item().durationSeconds));

  constructor() {
    effect(() => {
      const i = this.item();
      untracked(() => void this.load(i));
    });
  }

  private async load(i: MusicItem): Promise<void> {
    this.media.set(null);
    this.disco.set(null);
    const stale = () => this.item().key !== i.key;
    const artist = i.kind === 'artist' && i.personId != null;
    if (!artist && i.mediaId == null) return;
    this.loading.set(true);
    try {
      if (artist) {
        const d = await this.musicApi.discography(i.personId!);
        if (!stale()) this.disco.set(d);
      } else {
        const m = await this.mediaApi.getOne(i.mediaId!, { silent: true });
        if (!stale()) this.media.set(m);
      }
    } catch {
      // the card shows what the search knew
    } finally {
      if (!stale()) this.loading.set(false);
    }
  }

  protected openItem(): void {
    stampCover(this.host.nativeElement.querySelector<HTMLElement>('[data-cover]'), this.item());
    const m = this.media();
    this.open.emit(m ? { ...this.item(), media: m } : this.item());
  }

  protected async play(): Promise<void> {
    const i = this.item();
    if (i.mediaId == null) return;
    const queue = await this.downloads.albumTracks(i.mediaId);
    const at = i.itemId == null ? 0 : queue.findIndex((t) => t.itemId === i.itemId);
    if (at >= 0) await this.player.playTracks(queue, at);
  }

  protected async enqueue(): Promise<void> {
    const i = this.item();
    if (i.mediaId == null) return;
    const t = (await this.downloads.albumTracks(i.mediaId)).find((x) => x.itemId === i.itemId);
    if (t) this.player.enqueueTracks([t], 'last');
  }
}
