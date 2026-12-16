import { Component, input, output } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { PersonAvatarCardComponent } from '../person-avatar-card/person-avatar-card';
import { HorizontalScrollerComponent } from '../horizontal-scroller';

export interface ArtistRowItem {
  key: string;
  title: string;
  cover: string | null;
  personId?: number | null;
  state?: string;
}

/** A scroller of the usual round artist cards; a mark under each says whether the library holds it. */
@Component({
  selector: 'app-artist-row',
  imports: [HorizontalScrollerComponent, PersonAvatarCardComponent, TranslatePipe],
  templateUrl: './artist-row.html',
})
export class ArtistRowComponent<T extends ArtistRowItem> {
  readonly heading = input.required<string>();
  readonly artists = input.required<T[]>();
  readonly libraryLink = input(true);
  readonly pick = output<T>();
  /** The name of the page an artist opens, so the avatar morphs into it. */
  readonly posterName = input<(a: T) => string | null>(() => null);
}
