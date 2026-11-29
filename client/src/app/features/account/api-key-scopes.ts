import { Component, computed, inject, input, model } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AuthService } from '../../core/services/auth.service';
import { PERMISSION_GROUPS, scopeLabel } from '../../core/permissions';

export const FULL_ACCESS = 'manage:all';

/** Scope picker for an API key: only what the signed-in user holds can be granted, the server re-validates.
 *  Scopes the key already has but the user no longer holds stay listed, and can only be removed. */
@Component({
  selector: 'app-api-key-scopes',
  imports: [TranslatePipe],
  templateUrl: './api-key-scopes.html',
})
export class ApiKeyScopesComponent {
  private readonly auth = inject(AuthService);
  private readonly translate = inject(TranslateService);

  readonly selected = model<string[]>([]);
  readonly current = input<string[]>([]);
  readonly isAdmin = computed(() => !!this.auth.user()?.isAdmin);
  readonly full = computed(() => this.selected().includes(FULL_ACCESS));

  readonly groups = computed(() => {
    const held = this.auth.user()?.permissions ?? [];
    const groups = PERMISSION_GROUPS.map((g) => ({
      id: g.id,
      labelKey: `settings.roles.group_${g.id}`,
      permissions: g.permissions.filter((p) => this.auth.hasPermission(p)),
    }));
    groups.push({
      id: 'plugins',
      labelKey: 'settings.roles.plugin_permissions',
      permissions: held.filter((p) => p.startsWith('plugin:')),
    });
    return groups.filter((g) => g.permissions.length);
  });

  readonly lost = computed(() => this.current().filter((s) => s !== FULL_ACCESS && !this.auth.hasPermission(s)));
  readonly showFull = computed(() => this.isAdmin() || this.current().includes(FULL_ACCESS));

  label(scope: string): string {
    return scopeLabel(this.translate, scope);
  }

  toggle(scope: string): void {
    if (!this.selected().includes(scope) && !this.auth.hasPermission(scope)) return;
    this.selected.update((s) => (s.includes(scope) ? s.filter((x) => x !== scope) : [...s, scope]));
  }

  toggleFull(): void {
    if (!this.full() && !this.isAdmin()) return;
    this.selected.set(this.full() ? [] : [FULL_ACCESS]);
  }
}
