import { Component, effect, inject, input, signal } from '@angular/core';
import { Router } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ToastService } from '../../core/services/toast.service';
import { MusicApiService } from '../../core/services/api/music-api.service';
import type { SimilarArtist } from '../../core/services/api/music.models';
import { ArtistRowComponent, type ArtistRowItem } from '../../shared/components/artist-row/artist-row';

interface Item extends ArtistRowItem {
  artist: SimilarArtist;
}

/** Artists close to a MusicBrainz artist; nothing shows while there are none. */
@Component({
  selector: 'app-similar-artists',
  imports: [ArtistRowComponent, TranslatePipe],
  templateUrl: './similar-artists.component.html',
})
export class SimilarArtistsComponent {
  private readonly api = inject(MusicApiService);
  private readonly router = inject(Router);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  readonly mbid = input.required<string>();
  protected readonly items = signal<Item[]>([]);

  constructor() {
    effect((onCleanup) => {
      const mbid = this.mbid();
      let live = true;
      onCleanup(() => (live = false));
      this.items.set([]);
      this.api.similarArtists(mbid).then(
        (list) => live && this.items.set(list.map((artist) => ({ artist, key: `${artist.provider}:${artist.externalId}`, title: artist.name, cover: artist.imageUrl, personId: artist.personId }))),
        () => undefined,
      );
    });
  }

  protected async open(a: SimilarArtist): Promise<void> {
    if (a.personId != null) return void this.router.navigate(['/artists', a.personId]);
    let { provider, externalId } = a;
    if (a.resolve) {
      try {
        ({ provider, externalId } = await this.api.resolve({ kind: 'artist', provider, externalId, title: a.name }));
      } catch {
        this.toast.error(this.translate.instant('search.not_in_catalog'));
        return;
      }
    }
    void this.router.navigate(['/discover/artist', provider, externalId]);
  }
}
