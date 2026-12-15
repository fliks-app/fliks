import { Component, computed, inject, input, signal, viewChild } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import type { CatalogAlbum, PopularTrack } from '../../core/services/api/music.models';
import { RequestsService } from '../../core/services/api/requests.service';
import { translatePlural } from '../../core/pipes/translate-plural.pipe';
import { AddDialogComponent } from '../../shared/components/add-dialog/add-dialog';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { MediaGridComponent } from '../../shared/components/media-grid/media-grid';
import { PopularTracksComponent } from './popular-tracks.component';
import { SimilarArtistsComponent } from './similar-artists.component';
import { rowState, type RowState } from '../search/music-rows';
import { DISCOGRAPHY_TABS, albumSubtitle, type DiscographyTab, discographyTabs } from './music-utils';

type Group = CatalogAlbum & { versions: number };

/** A provider artist's popular tracks and discography by release type; held albums open in the library, the others in the catalog. */
@Component({
  selector: 'app-discography-view',
  imports: [TranslatePipe, AddDialogComponent, PopularTracksComponent, SimilarArtistsComponent, MediaCardComponent, MediaGridComponent, LucideDynamicIcon],
  templateUrl: './discography-view.component.html',
})
export class DiscographyViewComponent {
  protected readonly icons = icons;

  private readonly requests = inject(RequestsService);
  private readonly translate = inject(TranslateService);
  private readonly addDialog = viewChild(AddDialogComponent);

  readonly albums = input.required<CatalogAlbum[]>();
  readonly popular = input<PopularTrack[]>([]);
  readonly provider = input('musicbrainz');
  /** The MusicBrainz id whose similar artists show below. */
  readonly similarOf = input<string | null>(null);

  protected readonly canRequest = this.requests.canAdd;
  protected readonly auto = computed(() => this.requests.autoKinds().has('album'));
  protected readonly tabs = computed(() => discographyTabs(this.albums(), this.popular()));
  protected readonly filled = computed(() => DISCOGRAPHY_TABS.filter((t) => this.tabs()[t].length));
  private readonly picked = signal<DiscographyTab | null>(null);
  protected readonly tab = computed(() => {
    const p = this.picked();
    return p && this.filled().includes(p) ? p : (this.filled()[0] ?? null);
  });
  protected readonly shown = computed(() => (this.tab() ? this.tabs()[this.tab()!] : []));

  protected pick(t: DiscographyTab): void {
    this.picked.set(t);
  }

  protected albumLabel(a: Group): string | undefined {
    return albumSubtitle(a.year, a.versions > 1 ? translatePlural(this.translate, 'music.version_count', a.versions) : a.disambiguation);
  }

  protected link(a: Group): string[] | null {
    if (a.existingMediaId != null) return ['/albums', '' + a.existingMediaId];
    const id = a.releaseGroupId ?? a.externalId;
    return id ? ['/discover/album', a.provider, id] : null;
  }

  private readonly asked = signal<ReadonlySet<string>>(new Set());
  private pending: string | null = null;
  private key = (a: Group) => a.releaseGroupId ?? a.externalId ?? a.title;

  /** The state of the card: the add glyph logic of the search rows, plus what was just asked here. */
  protected state(a: Group): RowState {
    return this.asked().has(this.key(a)) ? 'pending' : rowState(a);
  }

  protected badge(a: Group): 'library' | 'wanted' | 'absent' {
    const s = this.state(a);
    if (s === 'owned') return 'library';
    return s === 'pending' || s === 'downloading' ? 'wanted' : 'absent';
  }

  protected wantAlbum(a: Group): void {
    const id = a.releaseGroupId ?? a.externalId;
    if (!id || this.addDialog()?.idle === false) return;
    this.pending = this.key(a);
    void this.addDialog()?.add({ kind: 'album', provider: a.provider, externalId: id, title: a.title });
  }

  protected onAdded(): void {
    if (this.pending) this.asked.update((s) => new Set([...s, this.pending!]));
    this.pending = null;
  }
}
