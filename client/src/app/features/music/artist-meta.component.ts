import { Component, computed, input } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';

const ARTIST_TYPES = ['group', 'orchestra', 'choir', 'character', 'other'];

/** The line under an artist's name, on the library page and the catalog one: type, disambiguation, then what the page adds. */
@Component({
  selector: 'app-artist-meta',
  imports: [TranslatePipe],
  templateUrl: './artist-meta.component.html',
  host: { class: 'contents' },
})
export class ArtistMetaComponent {
  readonly type = input<string | null | undefined>(null);
  readonly disambiguation = input<string | null | undefined>(null);
  protected readonly typeKey = computed(() => {
    const t = this.type()?.toLowerCase();
    return t && ARTIST_TYPES.includes(t) ? `music.artist_type_${t}` : null;
  });
}
