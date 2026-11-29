import { Component, inject, input, output, signal } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { mediaDetailLink } from '../../../core/media-kinds';
import { MetadataService, searchResultKey, type SearchHit } from '../../../core/services/api/metadata.service';
import { PodcastApiService } from '../../../core/services/api/podcast-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ModalComponent } from '../../../shared/components/modal';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';

/** Finds a show by name or feed address through the podcast providers and adds it to the library. */
@Component({
  selector: 'app-add-podcast-dialog',
  imports: [TranslatePipe, TranslatePluralPipe, RouterLink, LucideDynamicIcon, ModalComponent, ModalHeaderComponent],
  templateUrl: './add-podcast-dialog.component.html',
})
export class AddPodcastDialogComponent {
  protected readonly icons = icons;
  readonly libraryId = input<number>();
  readonly closed = output<void>();

  private readonly metadata = inject(MetadataService);
  private readonly api = inject(PodcastApiService);
  private readonly router = inject(Router);
  protected readonly isAdmin = inject(AuthService).canAccessSettings;
  protected readonly searchResultKey = searchResultKey;

  /** Null until the providers are known. */
  protected readonly served = signal<boolean | null>(null);
  protected readonly hits = signal<SearchHit[] | null>(null);
  protected readonly searching = signal(false);
  protected readonly adding = signal<string | null>(null);

  constructor() {
    void this.metadata.providersServing('podcast').then(
      (list) => this.served.set(list.length > 0),
      () => this.served.set(false),
    );
  }

  protected async search(q: string): Promise<void> {
    if (!q.trim()) return;
    this.searching.set(true);
    try {
      this.hits.set(await this.metadata.search('podcast', q.trim()));
    } catch {
      this.hits.set([]);
    } finally {
      this.searching.set(false);
    }
  }

  protected link(h: SearchHit): string[] | null {
    return h.existingMediaId != null ? mediaDetailLink('podcast', h.existingMediaId) : null;
  }

  protected async add(h: SearchHit, dlg: ModalComponent): Promise<void> {
    this.adding.set(searchResultKey(h));
    try {
      const media = await this.api.add(h.provider, h.externalId, this.libraryId());
      dlg.close();
      void this.router.navigate(mediaDetailLink('podcast', media.id));
    } catch {
      // The global interceptor toasts the failure.
    } finally {
      this.adding.set(null);
    }
  }
}
