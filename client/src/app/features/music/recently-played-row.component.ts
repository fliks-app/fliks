import { Component, input } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { MediaLinkPipe } from '../../core/pipes/media-link.pipe';
import type { Media } from '../../core/services/api/media.service';
import type { AlbumListInfo } from '../../core/services/api/music.models';
import { HorizontalScrollerComponent } from '../../shared/components/horizontal-scroller';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { artistLine } from './music-utils';

export type AlbumRow = Media & { album?: AlbumListInfo };

/** The albums the viewer played last. */
@Component({
  selector: 'app-recently-played-row',
  imports: [TranslatePipe, MediaLinkPipe, HorizontalScrollerComponent, MediaCardComponent],
  templateUrl: './recently-played-row.component.html',
})
export class RecentlyPlayedRowComponent {
  readonly albums = input.required<AlbumRow[]>();

  protected artists(m: AlbumRow): string | undefined {
    return m.album ? artistLine(m.album.artists.map((a) => ({ name: a.name, creditedName: null, joinPhrase: null }))) : undefined;
  }
}
