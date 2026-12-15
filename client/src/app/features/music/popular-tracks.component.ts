import { Component, computed, inject, input, output, signal, viewChild } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import type { PopularTrack } from '../../core/services/api/music.models';
import { AudioPlayerService } from '../../core/services/audio-player/audio-player.service';
import { RequestsService } from '../../core/services/api/requests.service';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { AddDialogComponent } from '../../shared/components/add-dialog/add-dialog';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { TrackLineComponent } from './track-line.component';
import { trackRowRequest } from './music-utils';

/** An artist's most listened tracks: the held ones play; with `wantable`, a missing one can be requested. */
@Component({
  selector: 'app-popular-tracks',
  imports: [NgTemplateOutlet, TranslatePipe, ResolveUrlPipe, CachedSrcDirective, AddDialogComponent, TrackLineComponent, LucideDynamicIcon],
  templateUrl: './popular-tracks.component.html',
})
export class PopularTracksComponent {
  protected readonly icons = icons;

  private readonly player = inject(AudioPlayerService);
  private readonly requests = inject(RequestsService);
  private readonly addDialog = viewChild(AddDialogComponent);

  readonly tracks = input.required<PopularTrack[]>();
  readonly wantable = input(false);
  /** The "see all" button hands over to the page's full list instead of showing ten. */
  readonly seeAll = input(false);
  readonly seeAllClick = output<void>();
  readonly provider = input('musicbrainz');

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
      provider: this.provider(),
      externalId: row.albumExternalId,
      title: row.albumTitle ?? row.title,
      recording: { externalId: row.recordingId, albumExternalId: row.albumExternalId },
    });
  }
}
