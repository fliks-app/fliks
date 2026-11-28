import { Component, computed, inject, model } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AuthService } from '../../core/services/auth.service';
import { PERMISSION_GROUPS } from '../../core/permissions';

export const FULL_ACCESS = 'manage:all';

/** The label of a permission string, the raw string when no translation exists. */
export function scopeLabel(translate: TranslateService, scope: string): string {
  const key = `permissions.${scope}`;
  const translated = translate.instant(key);
  return translated !== key ? translated : scope;
}

/** Scope picker for an API key: only what the signed-in user holds can be granted, the server re-validates. */
@Component({
  selector: 'app-api-key-scopes',
  imports: [TranslatePipe],
  templateUrl: './api-key-scopes.html',
})
export class ApiKeyScopesComponent {
  private readonly auth = inject(AuthService);
  private readonly translate = inject(TranslateService);

  readonly selected = model<string[]>([]);
  readonly isAdmin = computed(() => !!this.auth.user()?.isAdmin);
  readonly full = computed(() => this.selected().includes(FULL_ACCESS));

  readonly groups = computed(() => {
    const held = this.auth.user()?.permissions ?? [];
    const groups = PERMISSION_GROUPS.map((g) => ({
      id: g.id,
      permissions: g.permissions.filter((p) => this.auth.hasPermission(p)),
    }));
    groups.push({ id: 'plugins', permissions: held.filter((p) => p.startsWith('plugin:')) });
    return groups.filter((g) => g.permissions.length);
  });

  label(scope: string): string {
    return scopeLabel(this.translate, scope);
  }

  toggle(scope: string): void {
    this.selected.update((s) => (s.includes(scope) ? s.filter((x) => x !== scope) : [...s, scope]));
  }

  toggleFull(): void {
    this.selected.set(this.full() ? [] : [FULL_ACCESS]);
  }
}
