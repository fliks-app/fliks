import { Component, computed, inject, input, signal } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { PersonsApiService, type Person } from '../../../core/services/api/persons-api.service';
import { icons } from '../../icons';
import type { CreditEntry, EditSection } from './metadata-edit-section';

const KEY = 'credits';

/** The ordered cast and crew of a title: remove, reorder, change the character or job, add a person of the library. */
@Component({
  selector: 'app-metadata-credits',
  imports: [TranslatePipe, LucideDynamicIcon, ResolveUrlPipe],
  templateUrl: './metadata-credits.html',
})
export class MetadataCreditsComponent {
  protected readonly icons = icons;
  private readonly persons = inject(PersonsApiService);

  readonly section = input.required<EditSection>();
  protected readonly entries = computed(() => (this.section().values()[KEY] as CreditEntry[]) ?? []);
  protected readonly locked = computed(() => this.section().isLocked(KEY));
  protected readonly query = signal('');
  protected readonly found = signal<Person[]>([]);
  protected readonly searching = signal(false);

  protected change(i: number, patch: Partial<CreditEntry>): void {
    this.set(this.entries().map((c, n) => (n === i ? { ...c, ...patch } : c)));
  }

  protected remove(i: number): void {
    this.set(this.entries().filter((_, n) => n !== i));
  }

  protected move(i: number, by: -1 | 1): void {
    const next = [...this.entries()];
    const j = i + by;
    if (j < 0 || j >= next.length) return;
    [next[i], next[j]] = [next[j], next[i]];
    this.set(next);
  }

  protected async search(): Promise<void> {
    const q = this.query().trim();
    if (!q) return;
    this.searching.set(true);
    try {
      this.found.set((await this.persons.search(q, undefined, { limit: 8 })).filter((p) => !this.entries().some((c) => c.personId === p.id)));
    } finally {
      this.searching.set(false);
    }
  }

  protected add(p: Person): void {
    this.set([...this.entries(), { personId: p.id, name: p.name, avatarUrl: p.avatarUrl, role: 'cast', character: '', job: '', department: '' }]);
    this.found.set([]);
    this.query.set('');
  }

  private set(next: CreditEntry[]): void {
    this.section().edit(KEY, next);
  }
}
