import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { toSignal } from '@angular/core/rxjs-interop';
import { map } from 'rxjs';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { MediaTabsDirective } from '../../shared/directives/media-tabs.directive';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';
import { HorizontalScrollerComponent } from '../../shared/components/horizontal-scroller';
import { PlayShuffleButtonsComponent } from '../../shared/components/play-shuffle-buttons/play-shuffle-buttons';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { MusicApiService } from '../../core/services/api/music-api.service';
import type { Media } from '../../core/services/api/media.service';
import type { ArtistAlbum, ArtistAlbumGroup, Discography, TrackRow } from '../../core/services/api/music.models';
import { ServerVersionService, SERVER_SINCE } from '../../core/services/server-version.service';
import { catalogLink } from '../../core/utils/catalog-link';
import { TranslatePluralPipe, translatePlural } from '../../core/pipes/translate-plural.pipe';
import { FollowToggleComponent } from '../../shared/components/follow-toggle/follow-toggle';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { MediaGridComponent } from '../../shared/components/media-grid/media-grid';
import { MusicDownloadButtonComponent } from '../../shared/components/music-download-button/music-download-button';
import { MetadataEditorService } from '../../core/services/metadata-editor.service';
import { NavbarService } from '../../core/services/navbar.service';
import { CardSkeletonComponent } from '../../shared/components/card-skeleton';
import { PersonHeaderComponent } from '../../shared/components/person-header/person-header';
import { PopularTracksComponent } from './popular-tracks.component';
import { SimilarArtistsComponent } from './similar-artists.component';
import { MusicTracksComponent } from './music-tracks.component';
import { DISCOGRAPHY_TABS, albumSubtitle, type DiscographyTab, discographyTabs, formatHoursMinutes, groupReleases, trackRowRequest } from './music-utils';

type ArtistTab = 'overview' | 'tracks' | 'albums' | 'appears';
const ARTIST_TYPES = ['group', 'orchestra', 'choir', 'character', 'other'];
const TRACK_PAGE = 200;
const TRACK_PAGES = 5;

/** What a person card hands its page (`person-avatar-card`'s `state`). */
export interface HandedPerson {
  id: number;
  name: string;
  avatarUrl: string | null;
}

/** An artist: header, then tabs for the top tracks and albums, every track, the discography by release type and the albums they appear on. */
@Component({
  selector: 'app-artist-page',
  imports: [NgTemplateOutlet, TranslatePipe, TranslatePluralPipe, RouterLink, MediaTabsDirective, TvRowDirective, HorizontalScrollerComponent, PlayShuffleButtonsComponent, MusicTracksComponent, PopularTracksComponent, SimilarArtistsComponent, CardSkeletonComponent, FollowToggleComponent, MusicDownloadButtonComponent, MediaCardComponent, MediaGridComponent, PersonHeaderComponent, LucideDynamicIcon],
  templateUrl: './artist-page.component.html',
})
export class ArtistPageComponent {
  protected readonly icons = icons;

  private readonly api = inject(MusicApiService);
  private readonly player = inject(AudioPlayerService);
  private readonly navbar = inject(NavbarService);
  private readonly editor = inject(MetadataEditorService);
  private readonly router = inject(Router);
  private readonly serverVersion = inject(ServerVersionService);
  protected readonly id = toSignal(inject(ActivatedRoute).paramMap.pipe(map((p) => Number(p.get('id')))), { initialValue: 0 });
  protected readonly data = signal<Discography | null>(null);
  protected readonly loading = signal(true);
  protected readonly failed = signal(false);
  /** The card's name and avatar, handed over router state so the header is there when the transition captures. */
  private readonly handed: HandedPerson | null =
    (this.router.getCurrentNavigation()?.extras.state ?? history.state)?.person ?? null;
  protected readonly head = computed(() => {
    const d = this.data();
    if (d?.artist.id === this.id()) return { name: d.artist.name, avatarUrl: d.artist.imageUrl, biography: d.artist.biography };
    const h = this.handed;
    return h?.id === this.id() ? { name: h.name, avatarUrl: h.avatarUrl, biography: null } : null;
  });
  protected readonly skeletonCards = Array.from({ length: 12 }, (_, i) => i);
  protected readonly popularSkeleton = [0, 1, 2, 3, 4];
  /** An older server still lists the provider's albums the library lacks. */
  private readonly held = computed<ArtistAlbum[]>(() => (this.data()?.albums ?? []).filter((a) => a.owned && a.mediaId != null));
  protected readonly tabs = computed(() => discographyTabs(this.held(), this.data()?.popular ?? []));
  protected readonly filled = computed(() => DISCOGRAPHY_TABS.filter((t) => this.tabs()[t].length));
  private readonly picked = signal<DiscographyTab | null>(null);
  protected readonly tab = computed(() => {
    const p = this.picked();
    return p && this.filled().includes(p) ? p : (this.filled()[0] ?? null);
  });
  protected readonly albums = computed(() => (this.tab() ? this.tabs()[this.tab()!] : []));
  /** The albums as cards: each carries the media fields its status reads, the same as the library's. */
  private static cards(albums: (ArtistAlbum & { versions: number })[]) {
    return albums.map((album) => ({
      album,
      media: {
        id: album.mediaId!,
        type: 'album',
        title: album.title,
        year: album.year ?? 0,
        posterUrl: album.posterUrl,
        releaseDate: album.releaseDate ?? undefined,
        monitored: album.monitored,
        monitoring: album.monitoring ?? undefined,
        episodeStats: {
          totalEpisodes: album.trackCount,
          downloadedEpisodes: album.ownedTrackCount,
          missingMonitored: album.missingMonitored ?? 0,
        },
      } as Media,
    }));
  }
  protected readonly cards = computed(() => ArtistPageComponent.cards(this.albums()));
  protected readonly allCards = computed(() => ArtistPageComponent.cards(groupReleases(this.held())));
  protected readonly appearsCards = computed(() =>
    ArtistPageComponent.cards(groupReleases((this.data()?.appearsOn ?? []).filter((a) => a.mediaId != null))),
  );
  private readonly translate = inject(TranslateService);
  /** The year, then the version count of a grouped card, else the release's own label. */
  protected albumLabel(a: ArtistAlbumGroup): string | undefined {
    return albumSubtitle(a.year, a.versions > 1 ? translatePlural(this.translate, 'music.version_count', a.versions) : a.disambiguation);
  }
  /** The one link to the full discography of the catalog, on a server that has it. */
  protected readonly catalog = computed(() => {
    const a = this.data()?.artist;
    return a && this.serverVersion.supports(SERVER_SINCE.catalogPages) ? catalogLink('artist', a.externalIds) : null;
  });
  protected readonly mbid = computed(() => this.data()?.artist.externalIds?.find((e) => e.provider === 'musicbrainz')?.value ?? null);
  protected readonly typeKey = computed(() => {
    const t = this.data()?.artist.artistType?.toLowerCase();
    return t && ARTIST_TYPES.includes(t) ? `music.artist_type_${t}` : null;
  });
  protected readonly stats = computed(() => this.data()?.stats ?? null);
  protected readonly duration = computed(() => formatHoursMinutes(this.stats()?.durationSeconds ?? 0));
  private readonly tabsSupported = computed(() => this.serverVersion.supports(SERVER_SINCE.artistTabs));
  private readonly pickedTab = signal<ArtistTab | null>(null);
  protected readonly pageTabs = computed<ArtistTab[]>(() => {
    const d = this.data();
    if (!d) return [];
    const has = {
      tracks: this.tabsSupported() && (this.stats()?.trackCount ?? 0) > 0,
      albums: this.filled().length > 0,
      appears: this.tabsSupported() && this.appearsCards().length > 0,
    };
    const out: ArtistTab[] = [];
    if (d.popular.length || has.albums || has.appears) out.push('overview');
    if (has.tracks) out.push('tracks');
    if (has.albums) out.push('albums');
    if (has.appears) out.push('appears');
    return out;
  });
  protected readonly pageTab = computed(() => {
    const p = this.pickedTab();
    return p && this.pageTabs().includes(p) ? p : (this.pageTabs()[0] ?? null);
  });
  protected readonly canSeeAllTracks = computed(() => this.pageTabs().includes('tracks'));
  protected readonly rowCards = (cards: { album: ArtistAlbum }[]) => cards.slice(0, 12);

  /** Every track of the artist the library holds, by album. */
  private async allTracks(): Promise<TrackRow[]> {
    const rows: TrackRow[] = [];
    for (let page = 1; page <= TRACK_PAGES; page++) {
      const r = await this.api.tracks({ personId: this.id(), sortBy: 'album', page, limit: TRACK_PAGE });
      rows.push(...r);
      if (r.length < TRACK_PAGE) break;
    }
    return rows;
  }
  protected readonly trackRequests = () => this.allTracks().then((rows) => rows.map(trackRowRequest));

  protected async play(): Promise<void> {
    await this.player.playTracks(await this.trackRequests());
  }

  protected shuffled(): void {
    if (this.player.shuffle()) void this.play();
  }

  protected pickTab(t: ArtistTab): void {
    this.pickedTab.set(t);
  }

  constructor() {
    this.navbar.useBackButton();
    effect(() => {
      const id = this.id();
      untracked(() => {
        this.picked.set(null);
        this.pickedTab.set(null);
        void this.load(id);
      });
    });
    let seen = this.editor.saved();
    effect(() => {
      const n = this.editor.saved();
      if (n === seen) return;
      seen = n;
      untracked(() => void this.load(this.id()));
    });
    effect(() => {
      const name = this.data()?.artist.name;
      if (name) this.navbar.setPageTitle(name);
    });
  }

  protected pick(t: DiscographyTab): void {
    this.picked.set(t);
  }

  protected readonly canEdit = this.editor.canEdit;

  protected edit(): void {
    const a = this.data()?.artist;
    if (a) this.editor.open({ kind: 'person', person: { id: a.id, name: a.name, avatarUrl: a.imageUrl, biography: a.biography } });
  }

  protected retry(): void {
    void this.load(this.id());
  }

  private async load(id: number): Promise<void> {
    this.loading.set(true);
    this.failed.set(false);
    try {
      const d = await this.api.discography(id);
      if (id === this.id()) this.data.set(d);
    } catch {
      if (id === this.id()) this.failed.set(true);
    } finally {
      if (id === this.id()) this.loading.set(false);
    }
  }
}
