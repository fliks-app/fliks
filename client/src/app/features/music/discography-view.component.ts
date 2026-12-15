import { Component, computed, inject, input, signal, viewChild } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import type { CatalogAlbum, PopularTrack } from '../../core/services/api/music.models';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { RequestsService } from '../../core/services/api/requests.service';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { translatePlural } from '../../core/pipes/translate-plural.pipe';
import { AddDialogComponent } from '../../shared/components/add-dialog/add-dialog';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { MediaGridComponent } from '../../shared/components/media-grid/media-grid';
import { TrackLineComponent } from './track-line.component';
import { DISCOGRAPHY_TABS, albumSubtitle, type DiscographyTab, discographyTabs, trackRowRequest } from './music-utils';

type Group = CatalogAlbum & { versions: number };

/** A provider artist's popular tracks and discography by release type; held albums open in the library, the others in the catalog. */
@Component({
  selector: 'app-discography-view',
  imports: [NgTemplateOutlet, TranslatePipe, ResolveUrlPipe, CachedSrcDirective, AddDialogComponent, TrackLineComponent, MediaCardComponent, MediaGridComponent, LucideDynamicIcon],
  templateUrl: './discography-view.component.html',
})
export class DiscographyViewComponent {
  protected readonly icons = icons;

  private readonly player = inject(AudioPlayerService);
  private readonly requests = inject(RequestsService);
  private readonly translate = inject(TranslateService);
  private readonly addDialog = viewChild(AddDialogComponent);

  readonly albums = input.required<CatalogAlbum[]>();
  readonly popular = input<PopularTrack[]>([]);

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
  protected readonly popularShown = signal(5);
  protected readonly popularRows = computed(() => this.popular().slice(0, this.popularShown()));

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

  protected badge(a: Group): 'library' | 'wanted' | 'absent' {
    if (a.state === 'owned') return 'library';
    return a.existingMediaId != null ? 'wanted' : 'absent';
  }

  protected wantAlbum(a: Group): void {
    const id = a.releaseGroupId ?? a.externalId;
    if (!id || this.addDialog()?.idle === false) return;
    void this.addDialog()?.add({ kind: 'album', provider: a.provider, externalId: id, title: a.title });
  }

  /** Plays the owned popular tracks from the tapped one. */
  protected play(row: PopularTrack): void {
    const owned = this.popular().flatMap((p) => (p.track?.hasFile ? [p.track] : []));
    const start = Math.max(0, owned.findIndex((t) => t.itemId === row.track?.itemId));
    void this.player.playTracks(owned.map(trackRowRequest), start);
  }

  private readonly asked = signal<ReadonlySet<string>>(new Set());
  private pending: string | null = null;
  protected isAsked(row: PopularTrack): boolean {
    return this.asked().has(row.recordingId);
  }
  protected onAdded(): void {
    if (this.pending) this.asked.update((s) => new Set([...s, this.pending!]));
    this.pending = null;
  }

  protected want(row: PopularTrack): void {
    if (!row.albumExternalId || this.addDialog()?.idle === false) return;
    this.pending = row.recordingId;
    void this.addDialog()?.add({
      kind: 'album',
      provider: 'musicbrainz',
      externalId: row.albumExternalId,
      title: row.albumTitle ?? row.title,
      recording: { externalId: row.recordingId, albumExternalId: row.albumExternalId },
    });
  }
}
