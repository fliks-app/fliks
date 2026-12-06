import { DecimalPipe } from '@angular/common';
import { Component, computed, effect, inject, input, model, output, signal, untracked } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { ResolveUrlPipe } from '../../../core/pipes/resolve-url.pipe';
import { localizeLanguage } from '../../../core/utils/language.utils';
import { TvSelectDirective } from '../../directives/tv-select.directive';
import { MetadataEditApiService } from '../../../core/services/api/metadata-edit-api.service';
import type { ImageCandidate, ImageCandidates } from '../../../core/services/api/metadata-edit.models';
import { ToastService } from '../../../core/services/toast.service';
import { icons } from '../../icons';
import { MetadataCaptureComponent } from './metadata-capture';
import type { SlotSpec } from './metadata-editor-model';

/** The server refuses more; checked here so the toast comes before the upload. */
export const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
const ALL = 'all';
const NONE = 'none';

/** A candidate chosen for a slot, applied when the editor saves. */
export interface ImagePick {
  slot: SlotSpec;
  candidate: ImageCandidate;
}

export const slotKey = (s: SlotSpec) => `${s.level}:${s.id}:${s.slot}`;

/** The slot is textless when a candidate has no language: it passes every language filter. */
export function visibleCandidates(list: ImageCandidate[], lang: string): ImageCandidate[] {
  return lang === ALL ? list : list.filter((c) => (lang === NONE ? c.language == null : c.language == null || c.language === lang));
}

/** The images of a title or part: one slot at a time, its candidates, an upload and, on a video frame slot, a capture. */
@Component({
  selector: 'app-metadata-images',
  imports: [DecimalPipe, TranslatePipe, LucideDynamicIcon, ResolveUrlPipe, MetadataCaptureComponent, TvSelectDirective],
  templateUrl: './metadata-images.html',
  host: { class: 'block @container' },
})
export class MetadataImagesComponent {
  protected readonly icons = icons;
  private readonly api = inject(MetadataEditApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  readonly slots = input.required<SlotSpec[]>();
  readonly noImages = input<string | null>(null);
  /** Provider ids to the names the page credits them by. */
  readonly names = input<Record<string, string>>({});
  /** An image was uploaded, captured or unlocked: the page behind is stale. */
  readonly changed = output<void>();
  /** The candidates chosen per slot, by `slotKey`, not yet saved. */
  readonly picks = model<ReadonlyMap<string, ImagePick>>(new Map());

  protected readonly index = signal(0);
  protected readonly slot = computed(() => this.slots()[Math.min(this.index(), this.slots().length - 1)] ?? null);
  protected readonly data = signal<ImageCandidates | null>(null);
  protected readonly loading = signal(false);
  protected readonly busy = signal(false);
  protected readonly lang = signal(ALL);
  protected readonly capturing = signal(false);
  protected readonly NONE = NONE;

  protected readonly languages = computed(() => [...new Set((this.data()?.candidates ?? []).flatMap((c) => (c.language ? [c.language] : [])))].sort());
  protected readonly hasTextless = computed(() => (this.data()?.candidates ?? []).some((c) => c.language == null));
  /** A filter is offered only where the candidates carry languages. */
  protected readonly filterable = computed(() => this.languages().length > 0);
  protected readonly shown = computed(() => visibleCandidates(this.data()?.candidates ?? [], this.lang()));
  protected readonly fromProvider = computed(() => (this.data()?.candidates ?? []).some((c) => c.origin === 'provider'));
  protected readonly cols = computed(() => {
    switch (this.slot()?.shape) {
      case 'poster':
        return 'grid-cols-3 @2xl:grid-cols-4 @4xl:grid-cols-6';
      case 'square':
        return 'grid-cols-3 @2xl:grid-cols-4 @4xl:grid-cols-5';
      case 'logo':
        return 'grid-cols-2 @2xl:grid-cols-3';
      default:
        return 'grid-cols-2 @2xl:grid-cols-3';
    }
  });
  protected readonly ratio = computed(() => ({ poster: '2 / 3', square: '1 / 1', wide: '16 / 9', logo: '3 / 1' })[this.slot()?.shape ?? 'poster']);
  protected readonly picked = computed(() => {
    const s = this.slot();
    return s ? (this.picks().get(slotKey(s))?.candidate.id ?? null) : null;
  });
  protected readonly canCapture = computed(() => this.slot()?.captureFileId != null);

  constructor() {
    effect(() => {
      const s = this.slot();
      untracked(() => {
        this.capturing.set(false);
        this.lang.set(ALL);
        void this.load(s);
      });
    });
  }

  /** The stored image's provider or origin; null where the server keeps no provenance. */
  protected currentSource(): string | null {
    const src = this.data()?.current.source;
    return src ? (this.names()[src] ?? (src === 'file' ? this.translate.instant('metadata_editor.origin.file') : src)) : null;
  }

  protected source(c: ImageCandidate): string {
    return c.origin === 'provider' ? (this.names()[c.source] ?? c.source) : this.translate.instant(`metadata_editor.origin.${c.origin}`);
  }

  protected langName(code: string): string {
    return localizeLanguage(code, this.translate);
  }

  protected resolution(c: ImageCandidate): string | null {
    return c.width && c.height ? `${c.width}×${c.height}` : null;
  }

  /** Chooses a candidate for the slot, or drops the choice when it is picked again. */
  protected pick(c: ImageCandidate): void {
    const s = this.slot();
    if (!s) return;
    this.setPick(s, this.picked() === c.id ? null : c);
  }

  private setPick(s: SlotSpec, c: ImageCandidate | null): void {
    const next = new Map(this.picks());
    if (c) next.set(slotKey(s), { slot: s, candidate: c });
    else next.delete(slotKey(s));
    this.picks.set(next);
  }

  protected async upload(input: HTMLInputElement): Promise<void> {
    const file = input.files?.[0];
    input.value = '';
    const s = this.slot();
    if (!file || !s) return;
    if (file.size > MAX_IMAGE_BYTES) {
      this.toast.error(this.translate.instant('metadata_editor.image_too_large'));
      return;
    }
    await this.run(() => this.api.upload(s.level, s.id, s.slot, file));
  }

  protected async takeFrame(seconds: number): Promise<void> {
    const s = this.slot();
    if (!s) return;
    if (await this.run(() => this.api.capture(s.level, s.id, s.slot, seconds))) this.capturing.set(false);
  }

  protected async unlock(): Promise<void> {
    const s = this.slot();
    if (!s) return;
    await this.run(() => this.api.patch(s.level, s.id, { unlock: [s.lockField] }));
  }

  private async run(call: () => Promise<unknown>): Promise<boolean> {
    this.busy.set(true);
    try {
      await call();
      const s = this.slot();
      if (s) this.setPick(s, null);
      this.changed.emit();
      await this.load(this.slot());
      return true;
    } catch {
      // The global interceptor toasts the failure.
      return false;
    } finally {
      this.busy.set(false);
    }
  }

  private async load(s: SlotSpec | null): Promise<void> {
    this.data.set(null);
    if (!s) return;
    this.loading.set(true);
    try {
      const data = await this.api.candidates(s.level, s.id, s.slot);
      if (this.slot() === s) {
        this.data.set(data);
        if (data.language && this.languages().includes(data.language)) this.lang.set(data.language);
      }
    } catch {
      /* the global interceptor toasts the failure */
    } finally {
      if (this.slot() === s) this.loading.set(false);
    }
  }
}
