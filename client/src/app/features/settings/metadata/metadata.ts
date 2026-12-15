import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { moveInOrder, ProviderOrderComponent } from '../../../shared/components/provider-order/provider-order';
import { PluginUiRegistryService } from '../../../core/plugin-ui/plugin-ui-registry.service';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { MetadataService } from '../../../core/services/api/metadata.service';

const KINDS = ['movie', 'series', 'book', 'comic', 'album'] as const;
const orderKey = (kind: string) => `metadata.provider_order.${kind}`;

interface Row {
  namespace: string;
  pluginId: string;
  name: string;
}

/** Provider order per kind and the namespaces each provider plugin serves. */
@Component({
  selector: 'app-metadata-settings',
  imports: [RouterLink, TranslatePipe, ProviderOrderComponent],
  templateUrl: './metadata.html',
})
export class MetadataSettingsComponent implements OnInit {
  private readonly registry = inject(PluginUiRegistryService);
  private readonly settings = inject(SettingsApiService);
  private readonly metadata = inject(MetadataService);

  readonly kinds = KINDS;
  readonly loading = signal(true);
  private readonly stored = signal<Record<string, string[]>>({});
  private readonly defaults = signal<Record<string, string[]>>({});
  readonly providers = computed(() =>
    this.registry
      .pluginEntries()
      .filter((e) => e.provider)
      .map((e) => ({
        pluginId: e.pluginId,
        name: e.name ?? e.pluginId,
        namespaces: e.provider!.namespaces,
        kinds: e.provider!.kinds,
      })),
  );

  async ngOnInit(): Promise<void> {
    try {
      const all = await this.settings.getAll();
      const out: Record<string, string[]> = {};
      const defaults: Record<string, string[]> = {};
      for (const kind of KINDS) {
        out[kind] = parseOrder(all[orderKey(kind)]);
        defaults[kind] = await this.metadata.providerOrder(kind);
      }
      this.stored.set(out);
      this.defaults.set(defaults);
    } catch {
      // The global HTTP interceptor toasts the failure.
    } finally {
      this.loading.set(false);
    }
  }

  private order(kind: string): string[] {
    const stored = this.stored()[kind];
    return stored?.length ? stored : (this.defaults()[kind] ?? []);
  }

  /** Stored order first, then the providers it does not name. */
  rows(kind: string): Row[] {
    const all: Row[] = this.providers()
      .filter((p) => p.kinds.includes(kind))
      .flatMap((p) => p.namespaces.map((namespace) => ({ namespace, pluginId: p.pluginId, name: p.name })));
    const rank = (r: Row) => {
      const i = this.order(kind).indexOf(r.namespace);
      return i < 0 ? Number.MAX_SAFE_INTEGER : i;
    };
    return all
      .map((r, i) => ({ r, i }))
      .sort((a, b) => rank(a.r) - rank(b.r) || a.i - b.i)
      .map((x) => x.r);
  }

  async reorder(kind: string, from: number, to: number): Promise<void> {
    const merged = moveInOrder(this.order(kind), this.rows(kind).map((r) => r.namespace), from, to);
    if (!merged) return;
    const previous = this.stored();
    this.stored.set({ ...previous, [kind]: merged });
    try {
      await this.settings.set(orderKey(kind), JSON.stringify(merged));
    } catch {
      this.stored.set(previous);
    }
  }

  configLink(pluginId: string): string[] {
    const page = this.registry.pluginEntries().find((e) => e.pluginId === pluginId)?.configPages?.[0];
    return page ? ['/admin/settings/plugins', pluginId, page.id] : [];
  }
}

function parseOrder(raw: string | null | undefined): string[] {
  try {
    const v = raw ? JSON.parse(raw) : [];
    return Array.isArray(v) ? v.map(String) : [];
  } catch {
    return [];
  }
}
