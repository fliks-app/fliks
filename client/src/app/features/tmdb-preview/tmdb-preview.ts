import { Component, OnDestroy, Type, computed, forwardRef, inject, signal, ElementRef } from '@angular/core';
import { NgComponentOutlet } from '@angular/common';
import { ActivatedRoute } from '@angular/router';
import { BackgroundService } from '../../core/services/background.service';
import { keepRouteFresh } from '../../core/services/keep-route-fresh';
import { HeroPage } from '../../core/services/navbar.service';
import { DefaultFocusDirective } from '../../shared/directives/default-focus.directive';
import { TvSectionDirective } from '../../shared/directives/tv-section.directive';
import { PREVIEW_HOST, type PreviewHost, type PreviewSeed } from './preview-host';

/** The route shell of every add preview: reads the route and the card's seed, owns the hero chrome and
 *  renders the kind's body (`data.page`). */
@Component({
  selector: 'app-tmdb-preview',
  imports: [NgComponentOutlet, DefaultFocusDirective, TvSectionDirective],
  templateUrl: './tmdb-preview.html',
  providers: [{ provide: PREVIEW_HOST, useExisting: forwardRef(() => TmdbPreviewComponent) }],
})
export class TmdbPreviewComponent implements PreviewHost, OnDestroy, HeroPage {
  /** Holds the page's hero picture, which keeps the phone bar clear while it is under it. */
  private readonly heroHost: Element = inject(ElementRef).nativeElement;
  private readonly route = inject(ActivatedRoute);
  private readonly backgroundService = inject(BackgroundService);

  /** The body of the kind, loaded by the route's resolver before this component activates. */
  protected readonly page: Type<unknown> | null = this.route.snapshot.data['page'] ?? null;

  /** Provider from route param (e.g. /discover/movie/tvdb/123) or default to 'tmdb' */
  protected readonly provider = this.route.snapshot.paramMap.get('provider') ?? 'tmdb';

  /** The id in the provider's namespace. */
  protected readonly externalId = this.route.snapshot.paramMap.get('externalId') ?? '';

  /** Read before the first render, so the poster the card stamped has its pair. */
  protected readonly seed: PreviewSeed | null = (() => {
    const seed = (history.state as { preview?: PreviewSeed } | null)?.preview;
    return seed?.externalId === this.externalId ? seed : null;
  })();

  /** Hero chrome from the first frame, so the skeleton sits where the page will. */
  private readonly centre = signal<{ title: string; logoUrl?: string | null }>({ title: this.seed?.title ?? '' });
  readonly heroChrome = computed(() => ({ host: this.heroHost, ...this.centre() }));

  private background: [string | null, { blur?: boolean } | undefined] = [null, undefined];

  /** A cached page (the artist's) hands the backdrop back on the way out and reclaims it on return. */
  private readonly parked = keepRouteFresh({
    onDetach: () => this.backgroundService.suspend(this),
    onAttach: () => this.backgroundService.set(this, ...this.background),
  });

  ngOnDestroy() {
    // Evicted from the route cache while another page is on screen: the backdrop is that page's.
    if (!this.parked()) this.backgroundService.release(this);
  }

  setTitle(title: string, logoUrl?: string | null) {
    this.centre.set({ title, logoUrl });
  }

  setBackground(url: string | null, opts?: { blur?: boolean }) {
    this.background = [url, opts];
    this.backgroundService.set(this, url, opts);
  }
}
