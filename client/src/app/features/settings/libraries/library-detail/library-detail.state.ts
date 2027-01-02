import { Injectable, computed, inject, signal } from '@angular/core';
import {
  DEFAULT_METADATA_PROFILE,
  Library,
  LibrariesApiService,
  MetadataProfile,
  ProviderOrder,
  UpdateLibraryBody,
} from '../../../../core/services/api/libraries-api.service';
import { LIBRARY_ICON_OPTIONS } from '../../../../core/constants/library-appearance';
import { UserRow } from '../../../../core/services/api/users-api.service';
import {
  QualityProfile,
  LanguageProfile,
} from '../../../../core/services/api/profiles.service';
import { TranslateService } from '@ngx-translate/core';
import { ToastService } from '../../../../core/services/toast.service';
import type { MediaType } from '../../../../core/enums/media-type.enum';
import { MEDIA_KINDS } from '../../../../core/media-kinds';

/** Shared state between the library-detail shell and its tab components. */
@Injectable()
export class LibraryDetailState {
  private readonly api = inject(LibrariesApiService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);

  readonly library = signal<Library | null>(null);
  readonly users = signal<UserRow[]>([]);
  readonly qualityProfiles = signal<QualityProfile[]>([]);
  readonly languageProfiles = signal<LanguageProfile[]>([]);
  readonly libraryId = signal(0);
  readonly loading = signal(true);
  readonly saving = signal(false);
  readonly saveError = signal('');

  // Editable form fields, shared by the detail tabs and the creation wizard.
  readonly formName = signal('');
  readonly formIcon = signal(LIBRARY_ICON_OPTIONS[0].value);
  readonly formColor = signal<string | null>('primary');
  readonly formKinds = signal<ReadonlySet<MediaType>>(new Set(['movie', 'series']));
  readonly formProviderOrder = signal<ProviderOrder>({});
  readonly formMetadataLanguage = signal<string | null>(null);
  readonly formMetadataRegion = signal<string | null>(null);
  readonly formQualityProfileId = signal<number | null>(null);
  readonly formLanguageProfileId = signal<number | null>(null);
  readonly formMergeM4b = signal(false);
  readonly formMergeM4bReplace = signal(false);
  /** A library of albums only: which release groups and releases it wants. */
  readonly formMetadataProfile = signal<MetadataProfile>(DEFAULT_METADATA_PROFILE);
  /** Folders of a library being created, the default one first; a saved library's have their own routes. */
  readonly formPaths = signal<string[]>(['']);
  readonly paths = computed(() => this.formPaths().map((p) => p.trim()).filter(Boolean));
  /** The folder each path became once the library was created; a refused one is absent. */
  readonly folderIds = new Map<string, number>();
  readonly formUserIds = signal<ReadonlySet<number>>(new Set());

  /** Populate every form signal from a freshly loaded library. */
  hydrate(lib: Library) {
    this.library.set(lib);
    this.formName.set(lib.name);
    this.formIcon.set(lib.icon || LIBRARY_ICON_OPTIONS[0].value);
    this.formColor.set(lib.color || 'primary');
    this.formKinds.set(new Set(lib.mediaTypes));
    this.formProviderOrder.set(lib.providerOrder ?? {});
    this.formMetadataLanguage.set(lib.metadataLanguage);
    this.formMetadataRegion.set(lib.metadataRegion);
    this.formQualityProfileId.set(lib.defaultQualityProfileId);
    this.formLanguageProfileId.set(lib.defaultLanguageProfileId);
    this.formMergeM4b.set(lib.mergeM4b);
    this.formMergeM4bReplace.set(lib.mergeM4bReplace);
    this.formMetadataProfile.set(lib.metadataProfile ?? DEFAULT_METADATA_PROFILE);
    this.formUserIds.set(new Set(lib.userIds));
    this.saveError.set('');
  }

  toggleKind(kind: MediaType, on: boolean) {
    const next = new Set(this.formKinds());
    if (on) next.add(kind);
    else next.delete(kind);
    this.formKinds.set(next);
  }

  /** Adds or removes `value` in one list of the metadata profile. */
  toggleProfile(list: keyof MetadataProfile, value: string, on: boolean) {
    const current = this.formMetadataProfile();
    const next = current[list].filter((v) => v !== value);
    if (on) next.push(value);
    this.formMetadataProfile.set({ ...current, [list]: next });
  }

  toggleUser(id: number) {
    const next = new Set(this.formUserIds());
    if (next.has(id)) next.delete(id);
    else next.add(id);
    this.formUserIds.set(next);
  }

  /** Reject an incomplete form, surfacing the reason in `saveError`. */
  validate(): boolean {
    if (!this.formName().trim()) {
      this.saveError.set(this.translate.instant('settings.libraries.name_required'));
      return false;
    }
    if (this.mediaTypes().length === 0) {
      this.saveError.set(this.translate.instant('settings.libraries.media_type_required'));
      return false;
    }
    if (this.holdsAlbums() && this.formMetadataProfile().primaryTypes.length === 0) {
      this.saveError.set(this.translate.instant('settings.libraries.profile_primary_required'));
      return false;
    }
    this.saveError.set('');
    return true;
  }

  async create(): Promise<number | null> {
    if (!this.validate()) return null;

    this.saving.set(true);
    const [first = '', ...others] = this.paths();
    try {
      const lib = await this.api.create({
        ...this.payload(),
        name: this.formName().trim(),
        path: first,
        userIds: [...this.formUserIds()],
      });
      this.libraryId.set(lib.id);
      this.folderIds.clear();
      const main = lib.folders[0];
      if (main) this.folderIds.set(first, main.id);
      await this.addFolders(lib.id, others);
      this.hydrate(lib);
      this.toast.success(this.translate.instant('settings.libraries.saved'));
      return lib.id;
    } catch {
      // The global interceptor toasts the server's reason.
      return null;
    } finally {
      this.saving.set(false);
    }
  }

  async save(): Promise<boolean> {
    const id = this.libraryId();
    if (!id) return false;
    if (!this.validate()) return false;

    this.saving.set(true);
    try {
      await this.api.update(id, this.payload());
      await this.api.setAccess(id, [...this.formUserIds()]);
      this.library.set(await this.api.get(id));
      this.toast.success(this.translate.instant('settings.libraries.saved'));
      return true;
    } catch {
      return false;
    } finally {
      this.saving.set(false);
    }
  }

  /** One by one: the server checks each against the folders already saved. A refused one is toasted globally and the library is kept. */
  private async addFolders(libraryId: number, paths: string[]) {
    for (const path of paths) {
      try {
        this.folderIds.set(path, (await this.api.addFolder(libraryId, path)).id);
      } catch {
        /* reported by the global interceptor */
      }
    }
  }

  /** Sets a kind's provider order; `null` goes back to the global order. */
  setProviderOrder(kind: MediaType, order: string[] | null) {
    const { [kind]: _, ...rest } = this.formProviderOrder();
    this.formProviderOrder.set(order ? { ...rest, [kind]: order } : rest);
  }

  /** An older server has no per-kind order: it never receives one, nor shows the editor. */
  providerOrderSupported(): boolean {
    const lib = this.library();
    return !lib || lib.providerOrder !== undefined;
  }

  private sendsProviderOrder(): boolean {
    return this.library() ? this.providerOrderSupported() : Object.keys(this.formProviderOrder()).length > 0;
  }

  holdsAlbums(): boolean {
    return (this.formKinds() as ReadonlySet<string>).has('album');
  }

  mediaTypes(): MediaType[] {
    return MEDIA_KINDS.filter((k) => this.formKinds().has(k));
  }

  private payload(): UpdateLibraryBody {
    return {
      name: this.formName().trim(),
      icon: this.formIcon(),
      color: this.formColor(),
      mediaTypes: this.mediaTypes(),
      ...(this.sendsProviderOrder() ? { providerOrder: this.formProviderOrder() } : {}),
      metadataLanguage: this.formMetadataLanguage(),
      metadataRegion: this.formMetadataRegion(),
      defaultQualityProfileId: this.formQualityProfileId(),
      defaultLanguageProfileId: this.formLanguageProfileId(),
      mergeM4b: this.formMergeM4b(),
      mergeM4bReplace: this.formMergeM4bReplace(),
      ...(this.holdsAlbums() ? { metadataProfile: this.formMetadataProfile() } : {}),
    };
  }
}
