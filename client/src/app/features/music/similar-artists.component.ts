import { Component, computed, effect, inject, input, signal } from '@angular/core';
import { Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { MusicResolveService } from './music-resolve.service';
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
  private readonly resolver = inject(MusicResolveService);

  readonly mbid = input.required<string>();
  private readonly list = signal<Item[]>([]);
  protected readonly items = computed(() => this.list().map((i) => (this.resolver.pending().has(i.key) ? { ...i, state: 'pending' } : i)));

  constructor() {
    effect((onCleanup) => {
      const mbid = this.mbid();
      let live = true;
      onCleanup(() => (live = false));
      this.list.set([]);
      this.api.similarArtists(mbid).then(
        (list) => live && this.list.set(list.map((artist) => ({ artist, key: `${artist.provider}:${artist.externalId}`, title: artist.name, cover: artist.imageUrl, personId: artist.personId }))),
        () => undefined,
      );
    });
  }

  protected async open(a: SimilarArtist): Promise<void> {
    if (a.personId != null) return void this.router.navigate(['/artists', a.personId]);
    let { provider, externalId } = a;
    if (a.resolve) {
      const r = await this.resolver.resolve(`${provider}:${externalId}`, { kind: 'artist', provider, externalId, title: a.name });
      if (!r) return;
      ({ provider, externalId } = r);
    }
    void this.router.navigate(['/discover/artist', provider, externalId]);
  }
}
