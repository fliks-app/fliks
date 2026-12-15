import { Component, effect, inject, input, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { BooksApiService } from '../../core/services/api/books-api.service';
import type { PersonWorks } from '../../core/services/api/books.models';
import { volumeBadge } from '../../core/utils/volume-badge';
import { mediaDetailLink } from '../../core/media-kinds';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { MediaGridComponent } from '../../shared/components/media-grid/media-grid';

type Work = PersonWorks['standalone'][number];

/** Owned works of an author or narrator, by series then standalone. */
@Component({
  selector: 'app-person-books',
  imports: [TranslatePipe, RouterLink, MediaCardComponent, MediaGridComponent],
  templateUrl: './person-books.html',
})
export class PersonBooksComponent {
  private readonly api = inject(BooksApiService);

  readonly personId = input.required<number>();
  readonly role = input.required<'author' | 'narrator'>();

  readonly works = signal<PersonWorks | null>(null);
  readonly loading = signal(true);

  constructor() {
    effect(() => void this.load(this.personId(), this.role()));
  }

  readonly volumeBadge = volumeBadge;

  link(m: Work) {
    return mediaDetailLink(m.type, m.id);
  }

  private async load(id: number, role: 'author' | 'narrator') {
    const current = () => id === this.personId() && role === this.role();
    this.loading.set(true);
    try {
      const works = await this.api.personWorks(id, role);
      if (current()) this.works.set(works);
    } catch (e) {
      if (current()) throw e;
    } finally {
      if (current()) this.loading.set(false);
    }
  }
}
