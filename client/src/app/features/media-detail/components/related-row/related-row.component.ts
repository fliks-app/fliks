import { Component, input } from '@angular/core';
import type { RelatedMedia } from '../../../../core/services/api/media.service';
import { HorizontalScrollerComponent } from '../../../../shared/components/horizontal-scroller';
import { MediaCardComponent } from '../../../../shared/components/media-card/media-card';
import { CardAcquisitionPipe } from '../../../../core/pipes/card-acquisition.pipe';

/** A poster row of titles of one kind (similar titles, a collection), `activeId` highlighted. */
@Component({
  selector: 'app-related-row',
  imports: [HorizontalScrollerComponent, MediaCardComponent, CardAcquisitionPipe],
  templateUrl: './related-row.component.html',
})
export class RelatedRowComponent {
  readonly items = input.required<RelatedMedia[]>();
  readonly route = input.required<'movies' | 'series'>();
  readonly activeId = input<number | null>(null);
  protected readonly key = (item: { id: number }) => item.id;
}
