import { Component, computed, effect, inject, input, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { AddToPlaylistService } from '../../core/services/add-to-playlist.service';
import { CardActionsService, type CardAction } from '../../core/services/card-actions.service';
import { PartyService } from '../../core/services/party/party.service';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { MusicApiService } from '../../core/services/api/music-api.service';
import type { TrackRow, TracksQuery } from '../../core/services/api/music.models';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { artistLine, formatDuration, toTrackRequest } from './music-utils';
import { PagedList } from './paged-list';
import { TrackLineComponent } from './track-line.component';
import { RowSkeletonComponent } from '../../shared/components/row-skeleton/row-skeleton';

const PAGE = 50;
type Sort = NonNullable<TracksQuery['sortBy']>;

/** Every track of a library, searchable and sortable; a click plays the list from that track. */
@Component({
  selector: 'app-music-tracks',
  imports: [RowSkeletonComponent, FormsModule, TranslatePipe, TvSelectDirective, TrackLineComponent, LucideDynamicIcon],
  templateUrl: './music-tracks.component.html',
  host: { class: 'block' },
})
export class MusicTracksComponent {
  protected readonly icons = icons;

  readonly libraryId = input<number | undefined>(undefined);

  private readonly api = inject(MusicApiService);
  private readonly player = inject(AudioPlayerService);
  private readonly cardActions = inject(CardActionsService);
  private readonly playlists = inject(AddToPlaylistService);
  private readonly party = inject(PartyService);
  private readonly router = inject(Router);
  private readonly translate = inject(TranslateService);
  protected readonly query = signal('');
  protected readonly sortBy = signal<Sort>('title');
  protected readonly filter = signal<'' | 'favourite' | 'missing' | 'monitored'>('');
  protected readonly sorts: Sort[] = ['title', 'album', 'added', 'played'];
  protected readonly fmt = formatDuration;
  protected readonly line = artistLine;
  protected readonly list: PagedList<TrackRow> = new PagedList<TrackRow>((page) => {
    const sortBy = this.sortBy();
    return this.api.tracks({
      libraryId: this.libraryId(),
      q: this.query() || undefined,
      favourite: this.filter() === 'favourite',
      sortBy,
      sortOrder: sortBy === 'title' || sortBy === 'album' ? 'asc' : 'desc',
      page,
      after: page > 1 && sortBy === 'title' ? this.list.rows().at(-1)?.itemId : undefined,
      limit: PAGE,
    });
  }, PAGE);

  /** Missing and monitored narrow the loaded pages: `/api/tracks` has no such filter yet. */
  protected readonly rows = computed(() => {
    const f = this.filter();
    return this.list.rows().filter((r) => (f === 'missing' ? !r.hasFile : f === 'monitored' ? r.monitored : true));
  });

  constructor() {
    effect((onCleanup) => {
      this.libraryId();
      this.sortBy();
      this.filter();
      const q = this.query();
      const t = setTimeout(() => untracked(() => void this.list.load()), q ? 300 : 0);
      onCleanup(() => clearTimeout(t));
    });
  }

  private request(r: TrackRow) {
    return toTrackRequest(r, { mediaId: r.mediaId, title: r.albumTitle, coverUrl: r.posterUrl, artists: '', albumGain: null, albumPeak: null });
  }

  /** The row's actions in the panel the album page's track rows use. */
  protected openMenu(r: TrackRow, anchor: HTMLElement): void {
    const own = (key: string, icon: string, run: () => void, disabled = false): CardAction => ({
      label: this.translate.instant(key), icon, run, disabled, section: 'track',
    });
    const turns = this.party.active() && this.party.party()?.rotation && !this.party.isHost();
    const actions: CardAction[] = [
      ...(turns ? [] : [own('music.play_next', 'list-start', () => this.player.enqueueTracks([this.request(r)], 'next'), !r.hasFile)]),
      own('music.add_to_queue', 'list-end', () => this.player.enqueueTracks([this.request(r)], 'last'), !r.hasFile),
      own('playlists.add_to_playlist_title', 'list-plus', () => this.playlists.open({ itemId: r.itemId }), !r.hasFile),
      own('music.open_album', 'disc-3', () => void this.router.navigate(['/albums', r.mediaId])),
    ];
    this.cardActions.register({ actions, anchor, placement: 'button', title: r.title, subtitle: this.line(r.artists), imageUrl: r.posterUrl, imageAspect: 'square' });
    this.cardActions.show();
  }

  protected play(index: number): Promise<void> {
    const rows = this.rows();
    const playable = rows.filter((r) => r.hasFile);
    const start = playable.indexOf(rows[index]!);
    return this.player.playTracks(
      playable.map((r) =>
        toTrackRequest(r, { mediaId: r.mediaId, title: r.albumTitle, coverUrl: r.posterUrl, artists: '', albumGain: null, albumPeak: null }),
      ),
      Math.max(0, start),
    );
  }
}
