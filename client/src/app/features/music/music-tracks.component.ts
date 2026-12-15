import { LoadMoreDirective } from '../../shared/directives/load-more.directive';
import { Component, effect, inject, input, linkedSignal, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../core/pipes/translate-plural.pipe';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { AddToPlaylistService } from '../../core/services/add-to-playlist.service';
import { CardActionsService, type CardAction } from '../../core/services/card-actions.service';
import { PartyService } from '../../core/services/party/party.service';
import { Router } from '@angular/router';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { MusicApiService } from '../../core/services/api/music-api.service';
import type { TrackRow, TracksQuery } from '../../core/services/api/music.models';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { artistLine, formatDuration, trackAction, trackMenuRows, trackRowRequest } from './music-utils';
import { PagedList } from './paged-list';
import { TrackLineComponent } from './track-line.component';
import { RowSkeletonComponent } from '../../shared/components/row-skeleton/row-skeleton';

const PAGE = 50;
type Sort = NonNullable<TracksQuery['sortBy']>;

/** Every track of a library or of one artist, searchable and sortable; a click plays the list from that track. */
@Component({
  selector: 'app-music-tracks',
  imports: [LoadMoreDirective, RowSkeletonComponent, FormsModule, TranslatePipe, TranslatePluralPipe, ResolveUrlPipe, CachedSrcDirective, TvSelectDirective, TrackLineComponent, LucideDynamicIcon],
  templateUrl: './music-tracks.component.html',
  host: { class: 'block' },
})
export class MusicTracksComponent {
  protected readonly icons = icons;

  readonly libraryId = input<number | undefined>(undefined);
  readonly personId = input<number | undefined>(undefined);
  readonly defaultSort = input<Sort>('title');

  private readonly api = inject(MusicApiService);
  private readonly player = inject(AudioPlayerService);
  private readonly cardActions = inject(CardActionsService);
  private readonly playlists = inject(AddToPlaylistService);
  private readonly party = inject(PartyService);
  private readonly router = inject(Router);
  protected readonly query = signal('');
  protected readonly sortBy = linkedSignal<Sort>(() => this.defaultSort());
  protected readonly filter = signal<'' | 'favourite' | 'missing' | 'monitored'>('');
  protected readonly sorts: Sort[] = ['popularity', 'plays', 'title', 'album', 'added', 'played'];
  protected readonly fmt = formatDuration;
  protected readonly line = artistLine;
  protected readonly list: PagedList<TrackRow> = new PagedList<TrackRow>((page) => {
    const sortBy = this.sortBy();
    return this.api.tracks({
      libraryId: this.libraryId(),
      personId: this.personId(),
      q: this.query() || undefined,
      favourite: this.filter() === 'favourite',
      missing: this.filter() === 'missing',
      monitored: this.filter() === 'monitored' ? true : undefined,
      sortBy,
      sortOrder: sortBy === 'title' || sortBy === 'album' ? 'asc' : 'desc',
      page,
      after: page > 1 && sortBy === 'title' ? this.list.rows().at(-1)?.itemId : undefined,
      limit: PAGE,
    });
  }, PAGE);

  constructor() {
    effect((onCleanup) => {
      this.libraryId();
      this.personId();
      this.sortBy();
      this.filter();
      const q = this.query();
      const t = setTimeout(() => untracked(() => void this.list.load()), q ? 300 : 0);
      onCleanup(() => clearTimeout(t));
    });
  }

  /** The row's actions in the panel the album page's track rows use. */
  protected openMenu(r: TrackRow, anchor: HTMLElement): void {
    const actions: CardAction[] = [
      ...trackMenuRows(r, {
        canPlayNext: this.party.canPlayNext(),
        enqueue: (where) => this.player.enqueueTracks([trackRowRequest(r)], where),
        addToPlaylist: () => this.playlists.open({ itemId: r.itemId }),
      }),
      trackAction('music.open_album', 'disc-3', () => void this.router.navigate(['/albums', r.mediaId])),
    ];
    this.cardActions.register({ actions, anchor, placement: 'button', title: r.title, subtitle: this.line(r.artists), imageUrl: r.posterUrl, imageAspect: 'square' });
    this.cardActions.show();
  }

  protected play(index: number): Promise<void> {
    const rows = this.list.rows();
    const playable = rows.filter((r) => r.hasFile);
    return this.player.playTracks(playable.map(trackRowRequest), Math.max(0, playable.indexOf(rows[index]!)));
  }
}
