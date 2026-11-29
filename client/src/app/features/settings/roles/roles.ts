import {
  Component,
  ElementRef,
  computed,
  signal,
  viewChild,
  inject,
  OnInit,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { RolesApiService, RoleRow, UserLimits } from '../../../core/services/api/roles-api.service';
import { LibrariesApiService, Library } from '../../../core/services/api/libraries-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { PluginUiRegistryService } from '../../../core/plugin-ui/plugin-ui-registry.service';
import { PERMISSION_GROUPS, PERMISSION_INCLUDES, includedBy, scopeLabel } from '../../../core/permissions';
import { parsePluginGrant } from '../../../core/utils/plugin-grant';
import { LimitsFieldsComponent } from '../limits/limits-fields';
import { FULL_ACCESS } from '../../account/api-key-scopes';
import { ModalComponent } from '../../../shared/components/modal';

/** `read:plugin:fliks.download:queue`, or the bare subject, split for display. */
function parseGrant(value: string): { action?: string; pluginId: string; name: string } | null {
  const grant = parsePluginGrant(value);
  if (!grant) return null;
  const [, pluginId, ...rest] = grant.subject.split(':');
  return { action: value.startsWith('plugin:') ? undefined : grant.action, pluginId, name: rest.join(':') };
}

const NO_LIMITS: UserLimits = {
  maxStreams: null,
  maxTranscodes: null,
  maxBitrateKbps: null,
  maxHeight: null,
  maxAge: null,
  downloadsConcurrent: null,
  downloadsPerPeriod: null,
  downloadPeriodDays: null,
  downloadRateKbps: null,
  unratedVisible: false,
  downloadsAllowed: true,
};

@Component({
  selector: 'app-roles-settings',
  imports: [ModalComponent, ModalFooterComponent, ModalHeaderComponent, FormsModule, TranslatePipe, LimitsFieldsComponent],
  templateUrl: './roles.html',
})
export class RolesSettingsComponent implements OnInit {
  private readonly api = inject(RolesApiService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly plugins = inject(PluginUiRegistryService);
  private readonly editorDialog = viewChild<string, ElementRef<HTMLDialogElement>>('editorDialog', { read: ElementRef });

  readonly rows = signal<RoleRow[]>([]);
  readonly availablePermissions = signal<string[]>([]);
  readonly loading = signal(true);
  readonly listError = signal('');

  readonly isCreating = signal(false);
  readonly saving = signal(false);

  readonly editingRole = signal<RoleRow | null>(null);

  readonly corePermissions = computed(() => this.availablePermissions().filter((perm) => !parseGrant(perm)));

  /** Core permissions by domain; one the server offers but no group lists falls under `other`. */
  readonly permissionGroups = computed(() => {
    const offered = new Set(this.corePermissions());
    const listed = new Set(PERMISSION_GROUPS.flatMap((g) => g.permissions));
    const groups = PERMISSION_GROUPS.map((g) => ({ id: g.id, permissions: g.permissions.filter((p) => offered.has(p)) }));
    groups.push({ id: 'other', permissions: [...offered].filter((p) => !listed.has(p)) });
    return groups.filter((g) => g.permissions.length);
  });

  /** Plugin grants, grouped under the plugin that declares them. A grant the edited role holds
   *  but no installed plugin offers is still listed, so saving cannot drop it unnoticed. */
  readonly pluginPermissionGroups = computed(() => {
    const available = this.availablePermissions();
    const orphans = (this.editingRole()?.permissions ?? []).filter(
      (perm) => parseGrant(perm) && !available.includes(perm),
    );
    const groups = new Map<string, { pluginId: string; name: string; grants: { value: string; name: string; label: string; orphan: boolean }[] }>();
    for (const value of [...available, ...orphans]) {
      const grant = parseGrant(value);
      if (!grant) continue;
      const group = groups.get(grant.pluginId) ?? {
        pluginId: grant.pluginId,
        name: this.plugins.pluginEntries().find((e) => e.pluginId === grant.pluginId)?.name ?? grant.pluginId,
        grants: [],
      };
      group.grants.push({ value, name: grant.name, label: this.grantLabel(value, grant), orphan: orphans.includes(value) });
      groups.set(grant.pluginId, group);
    }
    for (const group of groups.values()) {
      group.grants.sort((a, b) => a.name.localeCompare(b.name) || a.label.localeCompare(b.label));
    }
    return [...groups.values()];
  });

  readonly libraries = signal<Library[]>([]);

  readonly formName = signal('');
  readonly formPermissions = signal<Set<string>>(new Set());
  readonly formIsDefault = signal(false);
  readonly formDefaultLibraryIds = signal<Set<number>>(new Set());
  readonly formLimits = signal<UserLimits>(NO_LIMITS);
  readonly tab = signal<'permissions' | 'libraries' | 'limits'>('permissions');
  /** An admin role is never limited. */
  readonly showLimits = computed(() => !this.formPermissions().has(FULL_ACCESS));

  ngOnInit() {
    this.reloadAll();
  }

  async reloadAll() {
    this.loading.set(true);
    try {
      const [list, perms, libs] = await Promise.all([
        this.api.list(),
        this.api.getPermissions(),
        this.librariesApi.list().catch(() => [] as Library[]),
      ]);
      this.rows.set(list);
      this.availablePermissions.set(perms);
      this.libraries.set(libs);
    } catch {
      this.listError.set(this.translate.instant('settings.roles.load_error'));
    } finally {
      this.loading.set(false);
    }
  }

  openCreate() {
    this.isCreating.set(true);
    this.editingRole.set(null);
    this.formName.set('');
    this.formPermissions.set(new Set());
    this.formIsDefault.set(false);
    this.formDefaultLibraryIds.set(new Set());
    this.formLimits.set(NO_LIMITS);
    this.tab.set('permissions');
    this.editorDialog()?.nativeElement.showModal();
  }

  openEdit(role: RoleRow) {
    this.isCreating.set(false);
    this.editingRole.set(role);
    this.formName.set(role.name);
    this.formPermissions.set(new Set(role.permissions));
    this.formIsDefault.set(role.isDefault);
    this.formDefaultLibraryIds.set(new Set(role.defaultLibraryIds ?? []));
    this.formLimits.set(role.limits);
    this.tab.set('permissions');
    this.editorDialog()?.nativeElement.showModal();
  }

  closeEditor() {
    this.editorDialog()?.nativeElement.close();
  }

  /** The checked permissions that include `perm`, as labels; non-empty means `perm` is implied. */
  includedIn(perm: string): string {
    return includedBy(this.formPermissions(), perm).map((p) => this.permLabel(p)).join(', ');
  }

  /** What `perm` includes among the permissions the server offers, as labels. */
  includes(perm: string): string {
    const offered = this.corePermissions();
    return (PERMISSION_INCLUDES[perm] ?? []).filter((p) => offered.includes(p)).map((p) => this.permLabel(p)).join(', ');
  }

  togglePermission(perm: string) {
    this.formPermissions.update((set) => {
      const next = new Set(set);
      if (next.has(perm)) next.delete(perm);
      else next.add(perm);
      return next;
    });
  }

  toggleDefaultLibrary(id: number) {
    this.formDefaultLibraryIds.update((set) => {
      const next = new Set(set);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async save() {
    this.saving.set(true);
    const permissions = [...this.formPermissions()];
    const defaultLibraryIds = [...this.formDefaultLibraryIds()];
    const limits = this.showLimits() ? this.formLimits() : undefined;
    try {
      if (this.isCreating()) {
        await this.api.create({
          name: this.formName().trim(),
          permissions,
          isDefault: this.formIsDefault(),
          defaultLibraryIds,
          limits,
        });
      } else {
        const role = this.editingRole();
        if (!role) return;
        await this.api.update(role.id, {
          name: this.formName().trim(),
          permissions,
          isDefault: this.formIsDefault(),
          defaultLibraryIds,
          limits,
        });
      }
      this.closeEditor();
      this.toast.success(this.translate.instant('settings.roles.save_success'));
      await this.reloadAll();
    } catch {
      // handled by global error interceptor
    } finally {
      this.saving.set(false);
    }
  }

  async deleteRole(role: RoleRow) {
    if (
      !(await this.confirmation.confirm({
        title: this.translate.instant('common.confirm'),
        message: this.translate.instant('settings.roles.confirm_delete', {
          name: role.name,
        }),
        variant: 'danger',
      }))
    )
      return;
    try {
      await this.api.remove(role.id);
      await this.reloadAll();
    } catch (err: unknown) {
      const httpErr = err as { error?: { message?: string } };
      void this.confirmation.alert({
        title: this.translate.instant('common.error'),
        message: httpErr.error?.message ?? this.translate.instant('common.error'),
        variant: 'danger',
      });
    }
  }

  /** Human-readable permission label. */
  permLabel(perm: string): string {
    return scopeLabel(this.translate, perm);
  }

  /** A plugin may label its own grants; otherwise the raw name and the action it is limited to. */
  private grantLabel(value: string, grant: { action?: string; name: string }): string {
    const key = 'permissions.' + value;
    const translated = this.translate.instant(key);
    if (translated !== key) return translated;
    return grant.action ? `${grant.name} (${grant.action})` : grant.name;
  }
}
