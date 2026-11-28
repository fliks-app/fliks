import {
  Component,
  ElementRef,
  signal,
  viewChild,
  inject,
  OnInit,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import {
  UsersApiService,
  UserRow,
  CreateUserBody,
} from '../../../core/services/api/users-api.service';
import { RolesApiService, RoleRow } from '../../../core/services/api/roles-api.service';
import { LibrariesApiService, Library } from '../../../core/services/api/libraries-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ToastService } from '../../../core/services/toast.service';
import { formatRelativeTime } from '../../../core/utils/relative-time';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { EnabledSwitchComponent } from '../../../shared/components/enabled-switch';
import { AdminApiKeysComponent } from './admin-api-keys';
import { ModalComponent } from '../../../shared/components/modal';

@Component({
  selector: 'app-users-settings',
  imports: [
    ModalComponent,
    TvSelectDirective,
    ModalFooterComponent,
    ModalHeaderComponent,
    FormsModule,
    RouterLink,
    TranslatePipe,
    EnabledSwitchComponent,
    AdminApiKeysComponent,
  ],
  templateUrl: './users.html',
})
export class UsersSettingsComponent implements OnInit {
  private readonly api = inject(UsersApiService);
  private readonly rolesApi = inject(RolesApiService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly translate = inject(TranslateService);
  readonly auth = inject(AuthService);
  private readonly toast = inject(ToastService);
  private readonly editorDialog = viewChild<string, ElementRef<HTMLDialogElement>>('editorDialog', { read: ElementRef });

  readonly rows = signal<UserRow[]>([]);
  readonly roles = signal<RoleRow[]>([]);
  /** Choosing a role grants its permissions, so the server keeps it behind `roles.manage`. */
  readonly canAssignRole = inject(AuthService).hasPermission('roles.manage');
  readonly libraries = signal<Library[]>([]);
  readonly loading = signal(true);
  readonly listError = signal('');

  readonly saving = signal(false);
  readonly togglingId = signal<number | null>(null);

  readonly formUsername = signal('');
  readonly formPassword = signal('');
  readonly formEmail = signal('');
  readonly formRoleId = signal<number | null>(null);
  readonly formEnabled = signal(true);
  readonly formLibraryIds = signal<Set<number>>(new Set());

  /** A password is optional only when an enabled provider can sign the user in. */
  readonly hasProviders = signal(false);

  ngOnInit() {
    void this.auth.oidcInfo().then((info) => this.hasProviders.set(info.providers.length > 0));
    this.reloadAll();
  }

  async reloadAll() {
    this.loading.set(true);
    try {
      const [list, roles, libraries] = await Promise.all([
        this.api.list(),
        this.rolesApi.list(),
        this.librariesApi.list(),
      ]);
      this.rows.set(list);
      this.roles.set(roles);
      this.libraries.set(libraries);
    } catch {
      this.listError.set(this.translate.instant('settings.users.load_error'));
    } finally {
      this.loading.set(false);
    }
  }

  toggleLibrary(id: number) {
    this.formLibraryIds.update((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  openCreate() {
    this.formUsername.set('');
    this.formPassword.set('');
    this.formEmail.set('');
    const defaultRole = this.roles().find((r) => r.isDefault);
    this.formRoleId.set(defaultRole?.id ?? this.roles()[0]?.id ?? null);
    this.formEnabled.set(true);
    // Seed with the default role's library template if any.
    const templateIds = (defaultRole as RoleRow & { defaultLibraryIds?: number[] })
      ?.defaultLibraryIds;
    this.formLibraryIds.set(new Set(templateIds ?? []));
    this.editorDialog()?.nativeElement.showModal();
  }

  closeEditor() {
    this.editorDialog()?.nativeElement.close();
  }

  formatLastLogin(iso: string): string {
    return formatRelativeTime(iso, this.translate.currentLang() ?? 'fr');
  }

  async toggleEnabled(user: UserRow): Promise<void> {
    this.togglingId.set(user.id);
    try {
      await this.api.update(user.id, { enabled: !user.enabled });
      await this.reloadAll();
    } catch {
      // handled by global error interceptor
    } finally {
      this.togglingId.set(null);
    }
  }

  /** Modal is create-only — edits go through the dedicated /admin/users/:id page. */
  async save() {
    this.saving.set(true);
    try {
      const body: CreateUserBody = {
        username: this.formUsername().trim(),
        roleId: this.canAssignRole ? (this.formRoleId() ?? undefined) : undefined,
        enabled: this.formEnabled(),
        libraryIds: [...this.formLibraryIds()],
      };
      if (this.formPassword()) body.password = this.formPassword();
      if (this.formEmail().trim()) body.email = this.formEmail().trim();
      await this.api.create(body);
      this.closeEditor();
      this.toast.success(this.translate.instant('settings.users.save_success'));
      await this.reloadAll();
    } catch {
      // handled by global error interceptor
    } finally {
      this.saving.set(false);
    }
  }
}
