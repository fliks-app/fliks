import { Component, ElementRef, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { asBookMedia } from '../../../core/services/api/book-media';
import type { SeriesRef } from '../../../core/services/api/books.models';
import { MediaService, type Media } from '../../../core/services/api/media.service';
import { PersonsApiService } from '../../../core/services/api/persons-api.service';
import { MetadataEditApiService } from '../../../core/services/api/metadata-edit-api.service';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { MediaAdminService } from '../../../core/services/media-admin.service';
import { MetadataEditorService, type EditorTarget } from '../../../core/services/metadata-editor.service';
import { ToastService } from '../../../core/services/toast.service';
import { BookSeriesFormComponent, collectionKeys } from '../../../features/media-detail/book/book-series-form.component';
import { ModalComponent } from '../modal';
import { ModalFooterComponent } from '../modal-footer';
import { ModalHeaderComponent } from '../modal-header';
import { EditSection, type CreditEntry } from './metadata-edit-section';
import { modelOf, type EditorModel } from './metadata-editor-model';
import { MetadataCreditsComponent } from './metadata-credits';
import { MetadataFieldComponent } from './metadata-field';
import { type ImagePick, MetadataImagesComponent } from './metadata-images';

type Tab = 'info' | 'images' | 'credits' | 'ids';

/** Edits the metadata of a title or one of its parts: fields with their source and lock, images, credits and identifiers. */
@Component({
  selector: 'app-metadata-editor',
  imports: [
    TranslatePipe,
    ResolveUrlPipe,
    ModalComponent,
    ModalHeaderComponent,
    ModalFooterComponent,
    MetadataFieldComponent,
    MetadataImagesComponent,
    MetadataCreditsComponent,
    BookSeriesFormComponent,
  ],
  templateUrl: './metadata-editor.html',
})
export class MetadataEditorComponent {
  private readonly service = inject(MetadataEditorService);
  private readonly api = inject(MetadataEditApiService);
  private readonly mediaApi = inject(MediaService);
  private readonly personsApi = inject(PersonsApiService);
  private readonly admin = inject(MediaAdminService);
  private readonly toast = inject(ToastService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly translate = inject(TranslateService);
  private readonly dialog = viewChild<string, ElementRef<HTMLDialogElement>>('dialog', { read: ElementRef });

  protected readonly model = signal<EditorModel | null>(null);
  protected readonly sections = signal<EditSection[]>([]);
  protected readonly tab = signal<Tab>('info');
  protected readonly loading = signal(false);
  protected readonly saving = signal(false);
  protected readonly picks = signal<ReadonlyMap<string, ImagePick>>(new Map());
  private target: EditorTarget | null = null;
  /** Something was saved: the page behind reloads when the dialog closes. */
  private touched = false;

  protected readonly main = computed(() => this.sections()[0] ?? null);
  protected readonly creditsSection = computed(() => (this.main()?.spec.fields.some((f) => f.key === 'credits') ? this.main() : null));
  protected readonly tabs = computed<Tab[]>(() => ['info', 'images', ...(this.creditsSection() ? (['credits'] as const) : []), ...(this.model()?.media ? (['ids'] as const) : [])]);
  protected readonly names = computed(() => Object.fromEntries((this.model()?.media?.providers ?? []).map((p) => [p.provider, p.name])));
  protected readonly locked = computed(() => this.sections().reduce((n, s) => n + s.lockedCount(), 0));
  protected readonly changed = computed(() => this.picks().size > 0 || this.sections().some((s) => s.changed()));
  protected readonly subtitle = computed(() => {
    const m = this.model();
    return m ? [this.translate.instant(`metadata_editor.kind.${m.kind}`), m.detail].filter(Boolean).join(' · ') : '';
  });
  protected readonly book = computed(() => asBookMedia(this.model()?.media ?? null)?.book ?? null);
  protected readonly collectionKind = computed(() => {
    const type = this.model()?.media?.type;
    if (!type) return null;
    if (this.book()) return 'book';
    return ['movie', 'series'].includes(type) && this.serverVersion.supports(SERVER_SINCE.collections) ? type : null;
  });
  protected readonly collectionTitle = computed(() => collectionKeys(this.collectionKind() ?? 'book').edit);
  /** The title's own collection: a book's from its payload, a movie's or series' read from the collection route. */
  protected readonly collection = signal<SeriesRef | null>(null);
  protected readonly collectionLocked = computed(() => {
    const sources = this.model()?.media?.fieldSources;
    return !!(sources?.['collection'] ?? sources?.['series'])?.locked;
  });
  protected readonly ids = computed(() => {
    const m = this.model()?.media;
    if (!m) return [];
    const own: [string, string][] = [
      ['tmdb', m.tmdbId != null ? String(m.tmdbId) : ''],
      ['tvdb', m.tvdbId != null ? String(m.tvdbId) : ''],
      ['imdb', m.imdbId ?? ''],
    ];
    return [...own, ...(m.externalIds ?? []).map((e): [string, string] => [e.provider, e.value])].filter(([, v]) => v);
  });
  protected readonly canIdentify = computed(() => this.model()?.media?.type !== 'album');

  constructor() {
    effect(() => {
      const req = this.service.request();
      if (!req) return;
      untracked(() => {
        this.service.clear();
        void this.open(req.target);
      });
    });
  }

  protected idLabel(provider: string): string {
    return this.names()[provider] ?? provider;
  }

  protected async open(target: EditorTarget): Promise<void> {
    this.target = target;
    this.touched = false;
    this.picks.set(new Map());
    this.tab.set('info');
    this.model.set(null);
    this.sections.set([]);
    this.loading.set(true);
    this.dialog()?.nativeElement.showModal();
    try {
      await this.load(target);
    } finally {
      this.loading.set(false);
    }
  }

  protected closed(): void {
    if (this.touched) this.service.markSaved();
    this.target = null;
  }

  protected close(): void {
    this.dialog()?.nativeElement.close();
  }

  protected imagesChanged(): void {
    this.touched = true;
  }

  protected async collectionSaved(): Promise<void> {
    this.touched = true;
    if (this.target) await this.load(this.target);
  }

  protected resetAll(): void {
    for (const s of this.sections()) s.resetAll();
  }

  protected async save(): Promise<void> {
    const blank = this.sections().find((s) => s.spec.fields.some((f) => f.required && s.dirty().includes(f.key) && !String(s.values()[f.key] ?? '').trim()));
    if (blank) {
      this.toast.error(this.translate.instant('metadata_editor.required'));
      return;
    }
    this.saving.set(true);
    try {
      for (const s of this.sections()) {
        const body = s.body();
        if (!body) continue;
        const res = await this.api.patch<Record<string, unknown>>(s.spec.level, s.spec.entityId, body);
        s.apply(res, res.fieldSources);
        this.touched = true;
      }
      for (const { slot, candidate } of this.picks().values()) {
        await this.api.pick(slot.level, slot.id, slot.slot, candidate.id);
        this.touched = true;
      }
      this.picks.set(new Map());
      this.toast.success(this.translate.instant('metadata_editor.saved'));
      this.close();
    } catch {
      // The global interceptor toasts the failure; the sections already saved are applied.
    } finally {
      this.saving.set(false);
    }
  }

  protected identify(): void {
    const m = this.model()?.media;
    if (!m) return;
    this.close();
    this.admin.identify(m);
  }

  protected refresh(): void {
    const m = this.model()?.media;
    if (!m) return;
    void this.admin.refreshMetadata(m.id);
    this.close();
  }

  private async load(target: EditorTarget): Promise<void> {
    let t = target;
    if (t.kind === 'media') {
      const fresh = await this.mediaApi.getOne(t.media.id, { force: true }).catch(() => null);
      t = { kind: 'media', media: fresh ?? t.media };
    }
    if (t.kind === 'person') {
      const p = (await this.personsApi.getOne(t.person.id).catch(() => null))?.person;
      if (p) t = { kind: 'person', person: { id: p.id, name: p.name, avatarUrl: p.avatarUrl, biography: p.biography, sortName: p.sortName, fieldSources: p.fieldSources } };
    }
    const model = modelOf(t);
    const sections = model.sections.map((i) => new EditSection(i.spec, i.entity, i.sources));
    this.model.set(model);
    this.sections.set(sections);
    this.loadCollection(t);
    if (t.kind === 'media' && sections[0]?.spec.fields.some((f) => f.key === 'credits')) {
      const credits = await this.credits(t.media).catch(() => null);
      if (credits && this.model() === model) sections[0].seed('credits', credits);
    }
  }

  private loadCollection(t: EditorTarget): void {
    this.collection.set(t.kind === 'media' && !this.book() && this.collectionKind() ? (t.media.collection ?? null) : null);
  }

  private async credits(m: Media): Promise<CreditEntry[]> {
    const [cast, crew] = await Promise.all([this.mediaApi.getCast(m.id), this.mediaApi.getCrew(m.id)]);
    return [
      ...[...cast].sort((a, b) => a.order - b.order).map((c): CreditEntry => ({ personId: c.person.id, name: c.person.name, avatarUrl: c.person.avatarUrl, role: 'cast', character: c.character ?? '', job: '', department: '' })),
      ...crew.map((c): CreditEntry => ({ personId: c.person.id, name: c.person.name, avatarUrl: c.person.avatarUrl, role: 'crew', character: '', job: c.job, department: c.department })),
    ];
  }
}
