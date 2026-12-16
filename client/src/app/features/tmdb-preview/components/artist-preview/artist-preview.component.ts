import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { MusicApiService } from '../../../../core/services/api/music-api.service';
import type { ArtistCard, ArtistDiscography } from '../../../../core/services/api/music.models';
import { FollowToggleComponent } from '../../../../shared/components/follow-toggle/follow-toggle';
import { PersonHeaderComponent } from '../../../../shared/components/person-header/person-header';
import { DiscographyViewComponent } from '../../../music/discography-view.component';
import { SimilarArtistsComponent } from '../../../music/similar-artists.component';
import { musicbrainzId } from '../../../../core/utils/catalog-link';
import { previewPosterName } from '../../../../shared/utils/view-transition';
import { PREVIEW_HOST, type PreviewSeed } from '../../preview-host';
import { keepRouteFresh } from '../../../../core/services/keep-route-fresh';

/** The catalog page of an artist a provider knows: the card first, then the discography in its own request; reading it writes nothing. */
@Component({
  selector: 'app-artist-preview',
  imports: [RouterLink, TranslatePipe, FollowToggleComponent, PersonHeaderComponent, DiscographyViewComponent, SimilarArtistsComponent],
  templateUrl: './artist-preview.component.html',
})
export class ArtistPreviewComponent implements OnInit {
  private readonly host = inject(PREVIEW_HOST);
  private readonly music = inject(MusicApiService);
  /** Back from an album page: the marks may have changed (an album requested there). */
  private readonly routeFresh = keepRouteFresh({ refresh: () => void this.loadDiscography() });

  readonly provider = input.required<string>();
  readonly externalId = input.required<string>();
  readonly seed = input<PreviewSeed | null>(null);

  protected readonly posterTransitionName = computed(() => previewPosterName('artist', this.provider(), this.externalId()));
  protected readonly page = signal<ArtistCard | null>(null);
  protected readonly failed = signal(false);
  protected readonly discography = signal<ArtistDiscography | null>(null);
  protected readonly discographyFailed = signal(false);
  protected readonly head = computed(() => {
    const a = this.page()?.artist;
    const s = this.seed();
    return a
      ? { name: a.name, avatarUrl: a.imageUrl, biography: a.biography }
      : s
        ? { name: s.title, avatarUrl: s.posterUrl, biography: null }
        : null;
  });
  protected readonly mbid = computed(() => {
    const a = this.page()?.artist;
    return a ? musicbrainzId([{ provider: a.provider, value: a.externalId }]) : null;
  });
  protected readonly subtitle = computed(() => {
    const a = this.page()?.artist;
    return [a?.artistType, a?.disambiguation].filter(Boolean).join(' · ');
  });
  /** The library person is created only when the user follows. */
  protected readonly resolve = async (): Promise<number> => {
    const a = this.page()!.artist;
    return (await this.music.resolveArtist({ provider: a.provider, externalId: a.externalId })).id;
  };

  protected onResolved(personId: number): void {
    this.page.update((p) => (p ? { ...p, artist: { ...p.artist, personId } } : p));
  }

  ngOnInit(): void {
    const s = this.seed();
    if (s) this.host.setTitle(s.title);
    void this.load();
    void this.loadDiscography();
  }

  protected async load(): Promise<void> {
    this.failed.set(false);
    try {
      const p = await this.music.artistCard(this.provider(), this.externalId());
      this.page.set(p);
      this.host.setTitle(p.artist.name);
    } catch {
      this.failed.set(true);
    }
  }

  protected async loadDiscography(): Promise<void> {
    this.discographyFailed.set(false);
    try {
      this.discography.set(await this.music.artistDiscography(this.provider(), this.externalId()));
    } catch {
      if (!this.discography()) this.discographyFailed.set(true);
    }
  }
}
