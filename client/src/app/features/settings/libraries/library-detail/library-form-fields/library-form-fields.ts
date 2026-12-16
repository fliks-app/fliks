import { Component, computed, inject, signal } from '@angular/core';
import { TvSelectDirective } from '../../../../../shared/directives/tv-select.directive';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import {
  LIBRARY_ICON_OPTIONS,
  libraryColorVar,
} from '../../../../../core/constants/library-appearance';
import { DEFAULT_LOCALE } from '../../../../../core/constants/app-locale';
import { MEDIA_KINDS, KIND_REGISTRY } from '../../../../../core/media-kinds';
import type { MediaType } from '../../../../../core/enums/media-type.enum';
import {
  MetadataService,
  ServingProvider,
} from '../../../../../core/services/api/metadata.service';
import {
  METADATA_LANGUAGE_OPTIONS,
  metadataRegionOptions,
} from '../../../../../core/constants/metadata-locale';
import { LucideIconComponent } from '../../../../../shared/components/lucide-icon';
import {
  ProviderOrderComponent,
  ProviderRow,
  moveInOrder,
  ranked,
} from '../../../../../shared/components/provider-order/provider-order';
import { LucideDynamicIcon } from '@lucide/angular';
import { ColorSwatchesComponent } from '../../../../../shared/components/color-swatches';
import { CollapseComponent } from '../../../../../shared/components/collapse/collapse';
import { icons } from '../../../../../shared/icons';
import {
  MetadataProfile,
  PRIMARY_TYPES,
  RELEASE_PRESETS,
  RELEASE_STATUSES,
  ReleasePreset,
  SECONDARY_TYPES,
} from '../../../../../core/services/api/libraries-api.service';
import { LibraryDetailState } from '../library-detail.state';

@Component({
  selector: 'app-library-form-fields',
  imports: [TvSelectDirective, FormsModule, TranslatePipe, LucideIconComponent, LucideDynamicIcon, ColorSwatchesComponent, ProviderOrderComponent, CollapseComponent],
  templateUrl: './library-form-fields.html',
  host: { class: 'flex flex-col gap-5' },
})
export class LibraryFormFieldsComponent {
  readonly state = inject(LibraryDetailState);
  private readonly translate = inject(TranslateService);
  private readonly metadata = inject(MetadataService);

  readonly iconOptions = LIBRARY_ICON_OPTIONS;

  readonly kinds = MEDIA_KINDS;
  readonly registry = KIND_REGISTRY;
  protected readonly icons = icons;

  readonly lookOpen = signal(false);
  readonly statusesOpen = signal(false);
  readonly sourcesOpen = signal<ReadonlySet<MediaType>>(new Set());

  toggleSources(kind: MediaType) {
    const next = new Set(this.sourcesOpen());
    if (!next.delete(kind)) next.add(kind);
    this.sourcesOpen.set(next);
  }

  readonly typeGroups: { list: keyof MetadataProfile; titleKey: string; values: readonly string[] }[] = [
    { list: 'primaryTypes', titleKey: 'settings.libraries.profile_primary', values: PRIMARY_TYPES },
    { list: 'secondaryTypes', titleKey: 'settings.libraries.profile_secondary', values: SECONDARY_TYPES },
  ];
  readonly statuses = RELEASE_STATUSES;

  readonly releasePresets = Object.keys(RELEASE_PRESETS) as ReleasePreset[];
  private readonly customPicked = signal(false);

  /** The preset the release types match, or `custom`. */
  readonly releasePreset = computed<ReleasePreset | 'custom'>(() => {
    if (this.customPicked()) return 'custom';
    const { primaryTypes, secondaryTypes } = this.state.formMetadataProfile();
    const same = (a: readonly string[], b: readonly string[]) =>
      a.length === b.length && a.every((v) => b.includes(v));
    const match = this.releasePresets.find(
      (id) => same(primaryTypes, RELEASE_PRESETS[id]) && secondaryTypes.length === 0,
    );
    return match ?? 'custom';
  });

  setReleasePreset(id: ReleasePreset | 'custom') {
    this.customPicked.set(id === 'custom');
    if (id === 'custom') return;
    const current = this.state.formMetadataProfile();
    this.state.formMetadataProfile.set({ ...current, primaryTypes: [...RELEASE_PRESETS[id]], secondaryTypes: [] });
  }

  readonly m4bMode = computed(() =>
    !this.state.formMergeM4b() ? 'keep' : this.state.formMergeM4bReplace() ? 'replace' : 'merge',
  );

  setM4bMode(mode: 'keep' | 'merge' | 'replace') {
    this.state.formMergeM4b.set(mode !== 'keep');
    this.state.formMergeM4bReplace.set(mode === 'replace');
  }

  private readonly serving = signal<Record<MediaType, ServingProvider[]> | null>(null);

  /** Per kind, the serving providers in the library's order, and that order as one line. */
  readonly providerRows = computed(() => {
    const serving = this.serving();
    if (!serving) return null;
    const order = this.state.formProviderOrder();
    return Object.fromEntries(
      MEDIA_KINDS.map((kind) => {
        const rows: ProviderRow[] = ranked(serving[kind] ?? [], order[kind] ?? [], (p) => p.provider).map((p) => ({
          namespace: p.provider,
          name: p.label,
        }));
        return [kind, { rows, chain: rows.map((r) => r.name).join(' → ') }];
      }),
    ) as Record<MediaType, { rows: ProviderRow[]; chain: string }>;
  });

  reorder(kind: MediaType, from: number, to: number) {
    const shown = (this.providerRows()?.[kind].rows ?? []).map((r) => r.namespace);
    const next = moveInOrder(this.state.formProviderOrder()[kind] ?? shown, shown, from, to);
    if (next) this.state.setProviderOrder(kind, next);
  }

  readonly metadataLanguageOptions = METADATA_LANGUAGE_OPTIONS;
  readonly metadataRegionOptions = metadataRegionOptions(this.translate.currentLang() ?? DEFAULT_LOCALE);

  readonly colorVar = libraryColorVar;

  constructor() {
    this.metadata
      .providersByKind()
      .then((s) => this.serving.set(s))
      .catch(() => undefined);
  }
}
