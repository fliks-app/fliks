import { Component, ElementRef, computed, signal, inject, OnInit, viewChild } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import {
  AutoApprovalApiService,
  AutoApprovalCriteria,
  AutoApprovalRule,
} from '../../../core/services/api/auto-approval-api.service';
import { UsersApiService, UserRow } from '../../../core/services/api/users-api.service';
import { RolesApiService, RoleRow } from '../../../core/services/api/roles-api.service';
import { LibrariesApiService, Library } from '../../../core/services/api/libraries-api.service';
import { MetadataService, TmdbGenre } from '../../../core/services/api/metadata.service';
import { AuthService } from '../../../core/services/auth.service';
import {
  MultiSelectComponent,
  MultiSelectOption,
} from '../../../shared/components/forms/multi-select/multi-select';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { EnabledSwitchComponent } from '../../../shared/components/enabled-switch';
import type { MediaType } from '../../../core/enums/media-type.enum';
import { kindOf } from '../../../core/media-kinds';
import type { WantFamily } from '../../../core/services/api/wants-api.service';
import { localizeLanguage } from '../../../core/utils/language.utils';
import { ModalComponent } from '../../../shared/components/modal';

type RuleMediaType = '' | MediaType;

const FAMILIES: WantFamily[] = ['text', 'audio'];
const LANGUAGES = ['fr', 'en', 'de', 'es', 'it', 'pt'];

@Component({
  selector: 'app-auto-approval',
  imports: [
    ModalComponent,
    TvSelectDirective,
    ModalFooterComponent,
    ModalHeaderComponent,
    MultiSelectComponent,
    FormsModule,
    TranslatePipe,
    EnabledSwitchComponent,
  ],
  templateUrl: './auto-approval.html',
})
export class AutoApprovalSettingsComponent implements OnInit {
  private readonly api = inject(AutoApprovalApiService);
  private readonly auth = inject(AuthService);
  private readonly usersApi = inject(UsersApiService);
  private readonly rolesApi = inject(RolesApiService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly metadata = inject(MetadataService);
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);

  readonly rules = signal<AutoApprovalRule[]>([]);
  readonly loading = signal(true);
  readonly listError = signal('');

  readonly users = signal<UserRow[]>([]);
  readonly roles = signal<RoleRow[]>([]);
  readonly libraries = signal<Library[]>([]);
  private readonly movieGenres = signal<TmdbGenre[]>([]);
  private readonly tvGenres = signal<TmdbGenre[]>([]);

  private readonly editorDialog = viewChild<string, ElementRef<HTMLDialogElement>>('editorDialog', { read: ElementRef });
  readonly saving = signal(false);
  readonly togglingId = signal<number | null>(null);
  readonly editingId = signal<number | null>(null);

  readonly formName = signal('');
  readonly formEnabled = signal(true);
  readonly formUserIds = signal<number[]>([]);
  readonly formRoleIds = signal<number[]>([]);
  readonly formMediaType = signal<RuleMediaType>('');
  private readonly genresByKind: Record<MediaType, () => TmdbGenre[]> = {
    movie: this.movieGenres,
    series: this.tvGenres,
    book: () => [],
    comic: () => [],
    album: () => [],
    podcast: () => [],
  };
  protected readonly showMaxSeasons = computed(() => {
    const type = this.formMediaType();
    return !type || type === 'book' || kindOf(type).hasSeasons;
  });
  /** A book rule's cap counts volumes. */
  protected readonly maxIsVolumes = computed(() => this.formMediaType() === 'book');
  readonly formLibraryIds = signal<number[]>([]);
  readonly formGenreIds = signal<number[]>([]);
  readonly formExcludedGenreIds = signal<number[]>([]);
  readonly formMaxSeasons = signal<number | null>(null);
  readonly formYearFrom = signal<number | null>(null);
  readonly formYearTo = signal<number | null>(null);
  readonly formFamilies = signal<WantFamily[]>([]);
  readonly formLanguages = signal<string[]>([]);
  protected readonly showBookCriteria = computed(() => ['', 'book'].includes(this.formMediaType()));

  /** Genre list follows the media type: a movie-only rule can't match a TV genre. */
  readonly genres = computed(() => {
    const type = this.formMediaType();
    if (type) return this.genresByKind[type]();
    const byId = new Map<number, TmdbGenre>();
    for (const g of [...this.movieGenres(), ...this.tvGenres()]) byId.set(g.id, g);
    return [...byId.values()].sort((a, b) => a.name.localeCompare(b.name));
  });

  readonly userOptions = computed<MultiSelectOption[]>(() =>
    this.users().map((u) => ({ value: u.id, label: u.username })),
  );
  readonly roleOptions = computed<MultiSelectOption[]>(() =>
    this.roles().map((r) => ({ value: r.id, label: r.name })),
  );
  readonly libraryOptions = computed<MultiSelectOption[]>(() =>
    this.libraries().map((l) => ({ value: l.id, label: l.name })),
  );
  readonly familyOptions = computed<MultiSelectOption<WantFamily>[]>(() =>
    FAMILIES.map((f) => ({ value: f, label: this.translate.instant(`families.${f}`) })),
  );
  readonly languageOptions = computed<MultiSelectOption<string>[]>(() =>
    LANGUAGES.map((l) => ({ value: l, label: localizeLanguage(l, this.translate) })),
  );
  readonly genreOptions = computed<MultiSelectOption[]>(() =>
    this.genres().map((g) => ({ value: g.id, label: g.name })),
  );

  /** A rule with nothing set approves every request — worth saying out loud. */
  readonly matchesEverything = computed(
    () =>
      this.formUserIds().length === 0 &&
      this.formRoleIds().length === 0 &&
      this.formMediaType() === '' &&
      this.formLibraryIds().length === 0 &&
      this.formGenreIds().length === 0 &&
      this.formExcludedGenreIds().length === 0 &&
      this.formMaxSeasons() == null &&
      this.formYearFrom() == null &&
      this.formYearTo() == null &&
      this.formFamilies().length === 0 &&
      this.formLanguages().length === 0,
  );

  /** The rule read as one sentence, so the editor states what it will approve. */
  readonly recap = computed(() => {
    const t = (key: string, params?: object) =>
      this.translate.instant(`settings.auto_approval.recap_${key}`, params);
    const pick = <T extends string | number>(ids: T[], options: MultiSelectOption<T>[]) => {
      const labels = new Map(options.map((o) => [o.value, o.label]));
      return ids.map((id) => labels.get(id) ?? `#${id}`);
    };
    const type = this.formMediaType();
    const who = [
      ...pick(this.formUserIds(), this.userOptions()),
      ...pick(this.formRoleIds(), this.roleOptions()),
    ];
    const parts = [
      t(type ? `type_${type}` : 'type_any'),
      who.length ? t('who', { names: who.join(', ') }) : t('who_any'),
    ];
    const add = (key: string, names: string[]) => {
      if (names.length) parts.push(t(key, { names: names.join(', ') }));
    };
    add('libraries', pick(this.formLibraryIds(), this.libraryOptions()));
    add('genres', pick(this.formGenreIds(), this.genreOptions()));
    add('families', pick(this.formFamilies(), this.familyOptions()));
    add('languages', pick(this.formLanguages(), this.languageOptions()));
    const max = this.formMaxSeasons();
    if (max != null && this.showMaxSeasons()) parts.push(t(this.maxIsVolumes() ? 'max_volumes' : 'max_seasons', { count: max }));
    const [from, to] = [this.formYearFrom(), this.formYearTo()];
    if (from != null && to != null) parts.push(t('years', { from, to }));
    else if (from != null) parts.push(t('year_from', { from }));
    else if (to != null) parts.push(t('year_to', { to }));
    add('except', pick(this.formExcludedGenreIds(), this.genreOptions()));
    return t('sentence', { parts: parts.join(', ') });
  });

  ngOnInit() {
    void this.reload();
    void this.loadPickers();
  }

  async reload() {
    this.loading.set(true);
    this.listError.set('');
    try {
      this.rules.set(await this.api.list());
    } catch {
      this.listError.set(this.translate.instant('settings.auto_approval.load_error'));
    } finally {
      this.loading.set(false);
    }
  }

  /** Each "who" picker reads a list of its own, behind its own permission: shown empty, a select
   *  reads as "no users exist" rather than "you may not see them". */
  readonly canPickUsers = this.auth.hasPermission('users.manage');
  readonly canPickRoles = this.canPickUsers || this.auth.hasPermission('roles.manage');
  readonly canPickWho = this.canPickUsers || this.canPickRoles;

  private async loadPickers() {
    const [users, roles, libraries, movieGenres, tvGenres] = await Promise.all([
      this.canPickUsers ? this.usersApi.list().catch(() => []) : Promise.resolve<UserRow[]>([]),
      this.canPickRoles ? this.rolesApi.list().catch(() => []) : Promise.resolve<RoleRow[]>([]),
      this.librariesApi.list().catch(() => []),
      this.metadata.getMovieGenres().catch(() => []),
      this.metadata.getTvGenres().catch(() => []),
    ]);
    this.users.set(users);
    this.roles.set(roles);
    this.libraries.set(libraries);
    this.movieGenres.set(movieGenres);
    this.tvGenres.set(tvGenres);
  }

  /** Human-readable chips for the list row, so a rule reads without opening it. */
  summary(rule: AutoApprovalRule): string[] {
    const c = rule.criteria;
    const chips: string[] = [];
    const names = (ids: number[] | undefined, lookup: Map<number, string>) =>
      (ids ?? []).map((id) => lookup.get(id) ?? `#${id}`);

    const who = [
      ...names(c.userIds, new Map(this.users().map((u) => [u.id, u.username]))),
      ...names(c.roleIds, new Map(this.roles().map((r) => [r.id, r.name]))),
    ];
    chips.push(
      who.length
        ? who.join(', ')
        : this.translate.instant('settings.auto_approval.summary_everyone'),
    );
    if (c.mediaType)
      chips.push(this.translate.instant(`settings.auto_approval.media_type_${c.mediaType}`));
    chips.push(...names(c.libraryIds, new Map(this.libraries().map((l) => [l.id, l.name]))));
    chips.push(...names(c.genreIds, new Map(this.genresById())));
    if (c.maxSeasons != null)
      chips.push(
        this.translate.instant(`settings.auto_approval.summary_max_${c.mediaType === 'book' ? 'volumes' : 'seasons'}`, {
          count: c.maxSeasons,
        }),
      );
    chips.push(...(c.families ?? []).map((f) => this.translate.instant(`families.${f}`)));
    chips.push(...(c.languages ?? []).map((l) => localizeLanguage(l, this.translate)));
    if (c.yearFrom != null || c.yearTo != null)
      chips.push(`${c.yearFrom ?? '…'} – ${c.yearTo ?? '…'}`);
    return chips;
  }

  /** The excluded genres, shown apart so a list row never reads them as approved. */
  exceptChips(rule: AutoApprovalRule): string[] {
    const byId = new Map(this.genresById());
    return (rule.criteria.excludedGenreIds ?? []).map((id) =>
      this.translate.instant('settings.auto_approval.summary_except', {
        name: byId.get(id) ?? `#${id}`,
      }),
    );
  }

  private genresById(): [number, string][] {
    return [...this.movieGenres(), ...this.tvGenres()].map((g) => [g.id, g.name]);
  }

  openCreate() {
    this.editingId.set(null);
    this.resetForm({});
    this.formName.set('');
    this.formEnabled.set(true);
    this.editorDialog()?.nativeElement.showModal();
  }

  openEdit(rule: AutoApprovalRule) {
    this.editingId.set(rule.id);
    this.formName.set(rule.name);
    this.formEnabled.set(rule.enabled);
    this.resetForm(rule.criteria ?? {});
    this.editorDialog()?.nativeElement.showModal();
  }

  private resetForm(c: AutoApprovalCriteria) {
    this.formUserIds.set([...(c.userIds ?? [])]);
    this.formRoleIds.set([...(c.roleIds ?? [])]);
    this.formMediaType.set(c.mediaType ?? '');
    this.formLibraryIds.set([...(c.libraryIds ?? [])]);
    this.formGenreIds.set([...(c.genreIds ?? [])]);
    this.formExcludedGenreIds.set([...(c.excludedGenreIds ?? [])]);
    this.formMaxSeasons.set(c.maxSeasons ?? null);
    this.formYearFrom.set(c.yearFrom ?? null);
    this.formYearTo.set(c.yearTo ?? null);
    this.formFamilies.set([...(c.families ?? [])]);
    this.formLanguages.set([...(c.languages ?? [])]);
  }

  closeEditor() {
    this.editorDialog()?.nativeElement.close();
  }

  setMediaType(value: RuleMediaType) {
    this.formMediaType.set(value);
    if (!this.showMaxSeasons()) this.formMaxSeasons.set(null);
    if (value && value !== 'book') {
      this.formFamilies.set([]);
      this.formLanguages.set([]);
    }
    // Genre ids are type-scoped: drop any that the new list no longer offers.
    const allowed = new Set(this.genres().map((g) => g.id));
    this.formGenreIds.update((ids) => ids.filter((id) => allowed.has(id)));
    this.formExcludedGenreIds.update((ids) => ids.filter((id) => allowed.has(id)));
  }

  /** A genre is either included or excluded: picking it on one side drops it from the other. */
  setGenres(side: 'included' | 'excluded', ids: number[]) {
    const [mine, other] =
      side === 'included'
        ? [this.formGenreIds, this.formExcludedGenreIds]
        : [this.formExcludedGenreIds, this.formGenreIds];
    mine.set(ids);
    other.update((list) => list.filter((id) => !ids.includes(id)));
  }

  setNumber(which: 'maxSeasons' | 'yearFrom' | 'yearTo', raw: string) {
    const sig = {
      maxSeasons: this.formMaxSeasons,
      yearFrom: this.formYearFrom,
      yearTo: this.formYearTo,
    }[which];
    const parsed = Number.parseInt(raw, 10);
    sig.set(Number.isFinite(parsed) ? parsed : null);
  }

  async save() {
    const name = this.formName().trim();
    if (!name) return;
    this.saving.set(true);
    const criteria: AutoApprovalCriteria = {};
    if (this.formUserIds().length) criteria.userIds = this.formUserIds();
    if (this.formRoleIds().length) criteria.roleIds = this.formRoleIds();
    if (this.formMediaType()) criteria.mediaType = this.formMediaType() as MediaType;
    if (this.formLibraryIds().length) criteria.libraryIds = this.formLibraryIds();
    if (this.formGenreIds().length) criteria.genreIds = this.formGenreIds();
    if (this.formExcludedGenreIds().length) criteria.excludedGenreIds = this.formExcludedGenreIds();
    if (this.formMaxSeasons() != null) criteria.maxSeasons = this.formMaxSeasons()!;
    if (this.formYearFrom() != null) criteria.yearFrom = this.formYearFrom()!;
    if (this.formYearTo() != null) criteria.yearTo = this.formYearTo()!;
    if (this.formFamilies().length) criteria.families = this.formFamilies();
    if (this.formLanguages().length) criteria.languages = this.formLanguages();

    const body = { name, enabled: this.formEnabled(), criteria };
    const id = this.editingId();
    try {
      await (id != null ? this.api.update(id, body) : this.api.create(body));
      this.closeEditor();
      await this.reload();
    } catch {
      // handled by global error interceptor
    } finally {
      this.saving.set(false);
    }
  }

  /** `enabled` defaults to true server-side when omitted, so it must always ride along
   *  with `name`/`criteria` — a bare `{ enabled }` patch would also reset the criteria. */
  async toggleEnabled(rule: AutoApprovalRule): Promise<void> {
    this.togglingId.set(rule.id);
    try {
      await this.api.update(rule.id, {
        name: rule.name,
        enabled: !rule.enabled,
        criteria: rule.criteria,
      });
      await this.reload();
    } catch {
      // handled by global error interceptor
    } finally {
      this.togglingId.set(null);
    }
  }

  async remove(rule: AutoApprovalRule) {
    if (
      !(await this.confirmation.confirm({
        title: this.translate.instant('common.confirm'),
        message: this.translate.instant('settings.auto_approval.confirm_delete', {
          name: rule.name,
        }),
        variant: 'danger',
      }))
    )
      return;
    try {
      await this.api.remove(rule.id);
      this.rules.update((list) => list.filter((r) => r.id !== rule.id));
    } catch {
      // handled by global error interceptor
    }
  }
}
