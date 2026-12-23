import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { PluginLink, PluginLinksApiService } from '../../core/services/api/plugin-links-api.service';
import { PluginUiRegistryService } from '../../core/plugin-ui/plugin-ui-registry.service';
import { ImportsApiService } from '../../core/services/api/imports-api.service';
import { ConnectionCardComponent } from './connection-card';
import { LetterboxdCardComponent } from './letterboxd-card';

const PAGE_PATH = /^\/plugins\/([^/]+)\/([^/]+)$/;

/** Account > Connected accounts: one card per `account.connections` contribution, whatever the plugin, then the file imports. */
@Component({
  selector: 'app-account-connections',
  imports: [TranslatePipe, ConnectionCardComponent, LetterboxdCardComponent],
  templateUrl: './connections.html',
})
export class AccountConnectionsComponent implements OnInit {
  private readonly registry = inject(PluginUiRegistryService);
  private readonly api = inject(PluginLinksApiService);

  protected readonly letterboxd = inject(ImportsApiService).letterboxdSupported;
  private readonly links = signal<PluginLink[]>([]);

  readonly cards = computed(() =>
    this.registry.contributionsFor('account.connections').flatMap((c) => {
      const match = c.action.kind === 'route' ? PAGE_PATH.exec(c.action.path) : null;
      const page = match && this.registry.configPage(match[1], match[2]);
      return match && page?.kind === 'account-link'
        ? [{ id: c.id, pluginId: match[1], labelKey: c.labelKey, page }]
        : [];
    }),
  );

  ngOnInit(): void {
    void this.load();
  }

  consented(pluginId: string): boolean {
    return this.links().some((l) => l.pluginId === pluginId);
  }

  async load(): Promise<void> {
    try {
      this.links.set(await this.api.list());
    } catch {
      // The interceptor surfaces the error; no row reads as not connected.
    }
  }
}
