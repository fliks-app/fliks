import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { kindOf, mediaDetailLink } from '../../../../core/media-kinds';
import { PersonsApiService, type PersonPage, type PersonProviderCreditItem } from '../../../../core/services/api/persons-api.service';
import type { BookSearchResult } from '../../../../core/services/api/books.models';
import { MediaCardComponent } from '../../../../shared/components/media-card/media-card';
import { MediaGridComponent } from '../../../../shared/components/media-grid/media-grid';
import { PersonHeaderComponent } from '../../../../shared/components/person-header/person-header';
import { PREVIEW_HOST, type PreviewSeed } from '../../preview-host';

/** The catalog page of a person (actor, crew or author) a provider knows: credits and works; reading it writes nothing. */
@Component({
  selector: 'app-person-preview',
  imports: [RouterLink, TranslatePipe, MediaCardComponent, MediaGridComponent, PersonHeaderComponent],
  templateUrl: './person-preview.component.html',
})
export class PersonPreviewComponent implements OnInit {
  private readonly host = inject(PREVIEW_HOST);
  private readonly api = inject(PersonsApiService);
  private readonly name = inject(ActivatedRoute).snapshot.queryParamMap.get('name');

  readonly provider = input.required<string>();
  readonly externalId = input.required<string>();
  readonly seed = input<PreviewSeed | null>(null);

  protected readonly page = signal<PersonPage | null>(null);
  protected readonly failed = signal(false);
  protected readonly head = computed(() => {
    const p = this.page()?.person;
    const s = this.seed();
    return p
      ? { name: p.name, avatarUrl: p.avatarUrl, biography: p.biography }
      : s
        ? { name: s.title, avatarUrl: s.posterUrl, biography: null }
        : this.name
          ? { name: this.name, avatarUrl: null, biography: null }
          : null;
  });

  /** Role first, release year when the provider gives none. */
  protected subtitleFor(c: PersonProviderCreditItem): string | undefined {
    return c.character || c.job || c.releaseDate?.slice(0, 4) || undefined;
  }

  /** Held works open in the library; the rest in the catalog. */
  protected creditLink(c: PersonProviderCreditItem): string[] {
    if (c.mediaId) return mediaDetailLink(c.mediaType, c.mediaId);
    return ['/discover/' + kindOf(c.mediaType).providerSegment, this.provider(), String(c.externalId)];
  }

  protected workLink(w: BookSearchResult): string[] {
    return w.existingMediaId != null ? mediaDetailLink('book', w.existingMediaId) : ['/discover/book', w.provider, w.externalId];
  }

  ngOnInit(): void {
    const title = this.seed()?.title ?? this.name;
    if (title) this.host.setTitle(title);
    void this.load();
  }

  protected async load(): Promise<void> {
    this.failed.set(false);
    try {
      const p = await this.api.personPage(this.provider(), this.externalId(), this.name);
      this.page.set(p);
      this.host.setTitle(p.person.name);
    } catch {
      this.failed.set(true);
    }
  }
}
