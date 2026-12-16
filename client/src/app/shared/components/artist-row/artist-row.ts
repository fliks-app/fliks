import { Component, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { CachedSrcDirective } from '../../directives/cached-src.directive';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { HorizontalScrollerComponent } from '../horizontal-scroller';

export interface ArtistRowItem {
  key: string;
  title: string;
  cover: string | null;
  personId?: number | null;
  state?: string;
}

/** A scroller of round artist cards; its library link or its catalog mark shows under each card. */
@Component({
  selector: 'app-artist-row',
  imports: [HorizontalScrollerComponent, RouterLink, TranslatePipe, ResolveUrlPipe, CachedSrcDirective],
  templateUrl: './artist-row.html',
})
export class ArtistRowComponent<T extends ArtistRowItem> {
  readonly heading = input.required<string>();
  readonly artists = input.required<T[]>();
  readonly libraryLink = input(true);
  readonly pick = output<T>();
  /** Just before a card opens: its avatar, for the view transition. */
  readonly stamp = output<{ item: T; el: HTMLElement }>();
}
