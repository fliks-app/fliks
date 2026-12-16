import { HitStateComponent } from '../search/hit-state/hit-state';
import { Component, computed, inject, input, output, signal, viewChild } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import type { PopularTrack } from '../../core/services/api/music.models';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { MusicResolveService } from './music-resolve.service';
import { ToastService } from '../../core/services/toast.service';
import { RequestsService } from '../../core/services/api/requests.service';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { AddDialogComponent } from '../../shared/components/add-dialog/add-dialog';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { TrackLineComponent } from './track-line.component';
import { trackRowRequest } from './music-utils';

/** An artist's most listened tracks: the held ones play; with `wantable`, a missing one can be requested. */
@Component({
  selector: 'app-popular-tracks',
  imports: [NgTemplateOutlet, TranslatePipe, ResolveUrlPipe, CachedSrcDirective, AddDialogComponent, TrackLineComponent, LucideDynamicIcon, HitStateComponent],
  templateUrl: './popular-tracks.component.html',
})
export class PopularTracksComponent {
  protected readonly icons = icons;

  private readonly player = inject(AudioPlayerService);
  private readonly requests = inject(RequestsService);
  private readonly resolver = inject(MusicResolveService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly addDialog = viewChild(AddDialogComponent);

  readonly tracks = input.required<PopularTrack[]>();
  readonly wantable = input(false);
  /** The "see all" button hands over to the page's full list instead of showing ten. */
  readonly seeAll = input(false);
  readonly seeAllClick = output<void>();
  readonly provider = input('musicbrainz');
  /** The artist whose page this is, to tell apart same-titled recordings. */
  readonly artist = input<string | null>(null);

  protected readonly canRequest = this.requests.canAdd;
  protected readonly auto = computed(() => this.requests.autoKinds().has('album'));
  protected readonly shown = signal(5);
  protected readonly rows = computed(() => this.tracks().slice(0, this.shown()));

  /** Plays the held tracks from the tapped one. */
  protected play(row: PopularTrack): void {
    const owned = this.tracks().flatMap((p) => (p.track?.hasFile ? [p.track] : []));
    const start = Math.max(0, owned.findIndex((t) => t.itemId === row.track?.itemId));
    void this.player.playTracks(owned.map(trackRowRequest), start);
  }

  private readonly asked = signal<ReadonlySet<string>>(new Set());
  private pending: string | null = null;
  private static key(row: PopularTrack, index: number): string {
    return row.recordingId ?? row.externalId ?? `#${index}`;
  }
  protected isAsked(row: PopularTrack, index: number): boolean {
    return this.asked().has(PopularTracksComponent.key(row, index));
  }
  protected isResolving(row: PopularTrack, index: number): boolean {
    return this.resolver.pending().has(PopularTracksComponent.key(row, index));
  }
  protected canWant(row: PopularTrack): boolean {
    return !!row.albumExternalId || !!row.resolve;
  }
  protected onAdded(): void {
    if (this.pending) this.asked.update((s) => new Set([...s, this.pending!]));
    this.pending = null;
  }

  protected async want(row: PopularTrack, index: number): Promise<void> {
    if (this.addDialog()?.idle === false) return;
    const key = PopularTracksComponent.key(row, index);
    let provider = this.provider();
    let recordingId = row.recordingId;
    let albumId = row.albumExternalId;
    if (row.resolve && row.provider && row.externalId) {
      const artist = this.artist();
      const r = await this.resolver.resolve(key, {
        kind: 'recording',
        provider: row.provider,
        externalId: row.externalId,
        title: row.title,
        ...(artist ? { artist } : {}),
        ...(row.albumTitle ? { album: { title: row.albumTitle } } : {}),
      });
      if (!r) return;
      ({ provider, externalId: recordingId } = r);
      albumId = r.album?.externalId ?? albumId;
    }
    if (!recordingId || !albumId) {
      this.toast.error(this.translate.instant('search.not_in_catalog'));
      return;
    }
    this.pending = key;
    void this.addDialog()?.add({
      kind: 'album',
      provider,
      externalId: albumId,
      title: row.albumTitle ?? row.title,
      recording: { externalId: recordingId, albumExternalId: albumId },
    });
  }
}
