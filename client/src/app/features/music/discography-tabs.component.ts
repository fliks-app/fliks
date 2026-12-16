import { Component, input } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import type { DiscographyChips, DiscographyTab } from './music-utils';

const LABELS: Record<DiscographyTab, string> = {
  all: 'music.tab_all',
  albums: 'music.tab_albums',
  singles: 'music.tab_singles_eps',
  compilations: 'music.tab_compilations',
  other: 'music.tab_live_other',
};

/** The kind chips over an artist's discography, on the library page and the catalog one. */
@Component({
  selector: 'app-discography-tabs',
  imports: [TranslatePipe],
  templateUrl: './discography-tabs.component.html',
})
export class DiscographyTabsComponent {
  readonly picker = input.required<DiscographyChips>();
  protected readonly labels = LABELS;
}
