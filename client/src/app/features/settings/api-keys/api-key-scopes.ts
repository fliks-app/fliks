import { Component, computed, inject, input, model } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { FULL_ACCESS, PERMISSION_GROUPS, scopeLabel } from '../../../core/permissions';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { parsePluginGrant } from '../../../core/utils/plugin-grant';

/** Scope picker for an API key: an unlimited admin may grant any core permission, the plugin grants on offer, or full access. */
@Component({
  selector: 'app-api-key-scopes',
  imports: [TranslatePipe],
  templateUrl: './api-key-scopes.html',
})
export class ApiKeyScopesComponent {
  private readonly translate = inject(TranslateService);
  private readonly serverVersion = inject(ServerVersionService);

  readonly selected = model<string[]>([]);
  readonly pluginGrants = input<string[]>([]);
  readonly full = computed(() => this.selected().includes(FULL_ACCESS));

  /** A grant the key holds but no installed plugin offers stays listed, so saving cannot drop it unnoticed. */
  readonly groups = computed(() => {
    const groups = PERMISSION_GROUPS.map((g) => ({
      id: g.id,
      labelKey: `settings.roles.group_${g.id}`,
      permissions: g.permissions.filter((p) => p !== 'shares.manage' || this.serverVersion.supports(SERVER_SINCE.shares)),
    }));
    const plugins = [...new Set([...this.pluginGrants(), ...this.selected()])].filter((p) => parsePluginGrant(p));
    groups.push({ id: 'plugins', labelKey: 'settings.roles.plugin_permissions', permissions: plugins });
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
