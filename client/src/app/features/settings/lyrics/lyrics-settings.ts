import { Component, computed, inject, OnInit, Signal, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { PluginUiRegistryService } from '../../../core/plugin-ui/plugin-ui-registry.service';
import type { PluginUiEntry } from '../../../core/plugin-ui/plugin-ui-response';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { moveInOrder, ProviderOrderComponent, ProviderRow } from '../../../shared/components/provider-order/provider-order';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { ToastService } from '../../../core/services/toast.service';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';

const KEYS = {
  order: 'lyrics.provider_order',
  disabled: 'lyrics.disabled_providers',
  sidecars: 'lyrics.sidecars',
  writeBack: 'lyrics.write_back',
  autoFetch: 'lyrics.auto_fetch',
  discoveryOrder: 'music.discovery_order',
  discoveryDisabled: 'music.discovery_disabled',
};

export function listOf(raw: string | null | undefined): string[] {
  try {
    const v: unknown = JSON.parse(raw ?? '[]');
    return Array.isArray(v) ? v.filter((s) => typeof s === 'string') : [];
  } catch {
    return [];
  }
}

/** A stored JSON array of strings as editable text, one entry per `sep`. */
export function listText(raw: string | null | undefined, sep: string): string {
  return listOf(raw).join(sep);
}

/** `shown` in the stored order; the namespaces it does not name follow, in registration order. */
export function ranked(shown: string[], stored: string[]): string[] {
  const rank = (n: string) => (stored.includes(n) ? stored.indexOf(n) : Number.MAX_SAFE_INTEGER);
  return shown.map((n, i) => ({ n, i })).sort((a, b) => rank(a.n) - rank(b.n) || a.i - b.i).map((x) => x.n);
}

export function listJson(text: string, split: RegExp): string {
  return JSON.stringify(
    text
      .split(split)
      .map((s) => s.trim().replace(/^\./, ''))
      .filter(Boolean),
  );
}

/** An admin-ordered list of the providers declaring one capability, with on/off per provider. */
class ProviderList {
  /** The stored order, kept whole so a namespace whose plugin is not installed keeps its slot. */
  readonly order = signal<string[]>([]);
  readonly disabled = signal<ReadonlySet<string>>(new Set());
  readonly rows: Signal<ProviderRow[]>;

  constructor(names: Signal<Map<string, string>>) {
    this.rows = computed(() =>
      ranked([...names().keys()], this.order()).map((namespace) => ({ namespace, name: names().get(namespace)! })),
    );
  }

  load(order: string | null | undefined, disabled: string | null | undefined) {
    this.order.set(listOf(order));
    this.disabled.set(new Set(listOf(disabled)));
  }

  move(from: number, to: number) {
    const next = moveInOrder(this.order(), this.rows().map((r) => r.namespace), from, to);
    if (next) this.order.set(next);
  }

  toggle(namespace: string, on: boolean) {
    const next = new Set(this.disabled());
    if (on) next.delete(namespace);
    else next.add(namespace);
    this.disabled.set(next);
  }
}

@Component({
  selector: 'app-lyrics-settings',
  imports: [LoadFailedComponent, FormsModule, TranslatePipe, ToggleFieldComponent, ProviderOrderComponent],
  templateUrl: './lyrics-settings.html',
})
export class LyricsSettingsComponent implements OnInit {
  private readonly api = inject(SettingsApiService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);
  private readonly registry = inject(PluginUiRegistryService);
  private readonly version = inject(ServerVersionService);

  readonly loading = signal(true);
  readonly loadFailed = signal(false);
  readonly saving = signal(false);

  readonly autoFetch = signal(true);
  readonly writeBack = signal(false);
  readonly sidecars = signal('');

  private namesOf(has: (p: NonNullable<PluginUiEntry['provider']>) => boolean) {
    return computed(() => {
      const out = new Map<string, string>();
      for (const e of this.registry.pluginEntries()) {
        if (e.provider && has(e.provider)) for (const n of e.provider.namespaces) out.set(n, e.name ?? e.pluginId);
      }
      return out;
    });
  }

  readonly lyricsProviders = new ProviderList(this.namesOf((p) => !!p.lyrics));
  readonly discovery = new ProviderList(this.namesOf((p) => !!p.discovery?.length));
  readonly showDiscovery = computed(
    () => this.version.supports(SERVER_SINCE.musicDiscovery) && this.discovery.rows().length > 0,
  );

  ngOnInit(): void {
    void this.load();
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.loadFailed.set(false);
    try {
      const map = await this.api.getAll(true);
      this.autoFetch.set(map[KEYS.autoFetch] !== 'false');
      this.writeBack.set(map[KEYS.writeBack] === 'true');
      this.lyricsProviders.load(map[KEYS.order], map[KEYS.disabled]);
      this.discovery.load(map[KEYS.discoveryOrder], map[KEYS.discoveryDisabled]);
      this.sidecars.set(listText(map[KEYS.sidecars], ', '));
    } catch {
      this.loadFailed.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  async save() {
    this.saving.set(true);
    try {
      await this.api.setBulk({
        [KEYS.autoFetch]: String(this.autoFetch()),
        [KEYS.writeBack]: String(this.writeBack()),
        [KEYS.order]: JSON.stringify(this.lyricsProviders.order()),
        [KEYS.disabled]: JSON.stringify([...this.lyricsProviders.disabled()]),
        ...(this.showDiscovery()
          ? {
              [KEYS.discoveryOrder]: JSON.stringify(this.discovery.order()),
              [KEYS.discoveryDisabled]: JSON.stringify([...this.discovery.disabled()]),
            }
          : {}),
        [KEYS.sidecars]: listJson(this.sidecars(), /[,\s]+/),
      });
      this.toast.success(this.translate.instant('settings.lyrics.saved'));
    } catch {
      // handled by global interceptor
    } finally {
      this.saving.set(false);
    }
  }
}
