import { Component, input } from '@angular/core';
import { MediaType } from '../../../core/enums/media-type.enum';
import { RequestPosterComponent } from './request-poster';

/** A list card for one title: dimmed fanart behind the text on phones, the poster beside it from `sm`.
 *  Content goes in the body; an element marked `corner` is pinned top-right on phones. */
@Component({
  selector: 'app-media-row-card',
  imports: [RequestPosterComponent],
  templateUrl: './media-row-card.html',
  host: {
    class:
      'relative card bg-panel shadow-md border border-panel-edge grid grid-cols-1 sm:grid-cols-[auto_1fr] items-stretch overflow-hidden rounded-box',
  },
})
export class MediaRowCardComponent {
  readonly mediaType = input.required<MediaType>();
  readonly title = input('');
  readonly poster = input<string | null>(null);
  readonly fanart = input<string | null>(null);
  /** Lets the art be looked up from the provider when the title has none of its own yet. */
  readonly provider = input<string | null>(null);
  readonly externalId = input<string | null>(null);
}
