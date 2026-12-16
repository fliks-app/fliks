import { Component, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LibrariesApiService, type LibrarySummary } from '../../../core/services/api/libraries-api.service';
import { WantsApiService, type FollowScope, type WantSpec } from '../../../core/services/api/wants-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ToastService } from '../../../core/services/toast.service';
import { TvSelectDirective } from '../../directives/tv-select.directive';
import { WantsEditorComponent } from '../wants-editor/wants-editor';
import { ModalComponent } from '../modal';
import { ModalHeaderComponent } from '../modal-header';
import { ModalFooterComponent } from '../modal-footer';

interface Current {
  libraryId: number;
  wants: WantSpec[];
  newReleases?: boolean;
  scope?: FollowScope;
}

const DEFAULT_WANTS = (): WantSpec[] => [
  { family: 'text', language: null },
  { family: 'audio', language: null },
];
const LABELS = {
  author: {
    on: 'follows.person.on',
    start: 'follows.person.start',
    stop: 'follows.person.stop',
    hint: 'follows.person.hint',
  },
  artist: {
    on: 'follows.artist.on',
    start: 'follows.artist.start',
    stop: 'follows.artist.stop',
    hint: 'follows.artist.hint',
  },
  series: {
    on: 'follows.series.on',
    start: 'follows.series.start',
    stop: 'follows.series.stop',
    hint: 'follows.series.hint',
  },
} as const;
const ARTIST_WANTS = (): WantSpec[] => [{ family: 'audio', language: null }];

/** Follow the new releases of an author, or watch a series: where new titles land and what they are wished in. */
@Component({
  selector: 'app-follow-toggle',
  imports: [FormsModule, TranslatePipe, TvSelectDirective, WantsEditorComponent, ModalComponent, ModalHeaderComponent, ModalFooterComponent],
  templateUrl: './follow-toggle.html',
  host: { class: 'block', '[class.hidden]': '!available()' },
})
export class FollowToggleComponent {
  private readonly api = inject(WantsApiService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly auth = inject(AuthService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  readonly kind = input.required<'person' | 'series'>();
  /** Null while the person is not in the library: `resolveTarget` creates it when the user starts following. */
  readonly targetId = input.required<number | null>();
  readonly resolveTarget = input<(() => Promise<number>) | null>(null);
  private readonly resolved = signal<number | null>(null);
  /** The id `resolveTarget` made, once following saved. */
  readonly targetResolved = output<number>();
  private readonly id = computed(() => this.targetId() ?? this.resolved());
  /** A person is an author (books) or an artist (albums). */
  readonly role = input<'author' | 'artist'>('author');

  protected readonly available = signal(false);
  protected readonly current = signal<Current | null>(null);
  protected readonly editing = signal(false);
  protected readonly busy = signal(false);
  protected readonly libraries = signal<LibrarySummary[]>([]);
  protected readonly libraryId = signal<number | null>(null);
  protected readonly wants = signal<WantSpec[]>(DEFAULT_WANTS());
  protected readonly scope = signal<FollowScope>('new');
  private readonly defaultWants = () => (this.role() === 'artist' ? ARTIST_WANTS() : DEFAULT_WANTS());
  protected readonly labels = computed(() => {
    if (this.kind() === 'series') return LABELS.series;
    return LABELS[this.role()];
  });

  /** Only an artist follow names its role: the author calls stay as they were. */
  private roleParam() {
    return this.role() === 'artist' ? ('artist' as const) : undefined;
  }

  constructor() {
    effect(() => {
      const id = this.targetId();
      untracked(() => void this.load(id));
    });
  }

  private async load(id: number | null) {
    this.available.set(false);
    this.editing.set(false);
    if (!this.auth.hasPermission('media.create')) return;
    try {
      const libs = (await this.librariesApi.listMine()).filter((l) => l.mediaTypes.includes(this.role() === 'artist' ? 'album' : 'book'));
      let canFollow = true;
      if (id === null) {
        this.current.set(null);
      } else if (this.kind() === 'person') {
        const state = await this.api.personFollow(id, this.roleParam());
        this.current.set(state.follow);
        canFollow = state.canFollow;
      } else {
        this.current.set(await this.api.seriesWatch(id));
      }
      this.libraries.set(libs);
      this.available.set(canFollow && libs.length > 0);
    } catch {
      /* the toggle stays hidden */
    }
  }

  protected open() {
    const c = this.current();
    this.libraryId.set(c?.libraryId ?? this.libraries()[0]?.id ?? null);
    this.wants.set(c ? c.wants.map((w) => ({ ...w })) : this.defaultWants());
    this.scope.set(c?.scope ?? 'new');
    this.editing.set(true);
  }

  protected async save() {
    const libraryId = this.libraryId();
    if (libraryId == null || this.busy()) return;
    this.busy.set(true);
    try {
      const body = { libraryId, wants: this.wants(), ...(this.roleParam() && { role: this.roleParam(), scope: this.scope() }) };
      let id = this.id();
      if (id === null) {
        id = await this.resolveTarget()!();
        this.resolved.set(id);
        this.targetResolved.emit(id);
      }
      if (this.kind() === 'person') {
        this.current.set((await this.api.followPerson(id, body)).follow);
      } else {
        this.current.set(await this.api.watchSeries(id, body));
      }
      this.editing.set(false);
      this.toast.success(this.translate.instant('follows.saved'));
    } finally {
      this.busy.set(false);
    }
  }

  protected async stop() {
    if (this.busy()) return;
    this.busy.set(true);
    try {
      const id = this.id()!;
      await (this.kind() === 'person' ? this.api.unfollowPerson(id, this.roleParam()) : this.api.unwatchSeries(id));
      this.current.set(null);
      this.editing.set(false);
      this.toast.success(this.translate.instant('follows.stopped'));
    } finally {
      this.busy.set(false);
    }
  }
}
