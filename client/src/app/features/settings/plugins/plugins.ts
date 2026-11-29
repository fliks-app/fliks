import { Component, ElementRef, OnInit, computed, inject, signal, viewChild } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { DropdownMenuComponent } from '../../../shared/components/dropdown-menu';
import { MediaCardComponent } from '../../../shared/components/media-card/media-card';
import { MediaGridComponent } from '../../../shared/components/media-grid/media-grid';
import { normalizeText } from '../../../core/utils/normalize-text';
import { PluginInspectReport, PluginsApiService } from '../../../core/services/api/plugins-api.service';
import { keepRouteFresh } from '../../../core/services/keep-route-fresh';
import { PluginInstallConsentComponent } from './plugin-install-consent/plugin-install-consent';
import { PluginSourcesComponent } from './plugin-sources/plugin-sources';
import { PluginSettingsComponent } from './plugin-settings/plugin-settings';
import { CATEGORIES, PluginCategory, PluginEntry, PluginsState, categoryOf, pluginPosterName } from './plugins-state';

const SHOWS = ['all', 'installed', 'updates', 'available'] as const;
type Show = (typeof SHOWS)[number];

@Component({
  selector: 'app-plugins-settings',
  imports: [
    NgTemplateOutlet,
    TranslatePipe,
    DropdownMenuComponent,
    MediaCardComponent,
    MediaGridComponent,
    PluginInstallConsentComponent,
    PluginSettingsComponent,
    PluginSourcesComponent, LucideDynamicIcon,
  ],
  templateUrl: './plugins.html',
})
export class PluginsSettingsComponent implements OnInit {
  protected readonly icons = icons;

  private readonly api = inject(PluginsApiService);
  private readonly translate = inject(TranslateService);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  protected readonly state = inject(PluginsState);

  private readonly fileInput = viewChild<ElementRef<HTMLInputElement>>('fileInput');
  private readonly consentSheet = viewChild<PluginInstallConsentComponent>('consentSheet');
  private readonly sourcesDialog = viewChild<PluginSourcesComponent>('sourcesDialog');
  private readonly settingsDialog = viewChild<PluginSettingsComponent>('settingsDialog');

  readonly uploading = signal(false);
  protected readonly posterName = pluginPosterName;
  // Cached so the card is still stamped when its detail page morphs back into it.
  private readonly routeFresh = keepRouteFresh({ refresh: () => void this.state.reload() });

  protected readonly categoryIds = CATEGORIES;
  // Filters live in the URL: other pages link to `?show=available`, and coming back from a detail page restores them.
  private readonly queryParams = toSignal(this.route.queryParamMap, { initialValue: this.route.snapshot.queryParamMap });
  /** Not read back from the URL while typing, which would reset the caret. */
  readonly query = signal(this.route.snapshot.queryParamMap.get('q') ?? '');
  /** The catalogue is for admins, the only ones who can install from it. */
  protected readonly shows = computed<readonly Show[]>(() => (this.state.isAdmin() ? SHOWS : ['all', 'updates']));
  readonly show = computed<Show>(() => {
    const show = this.queryParams().get('show') as Show;
    return this.shows().includes(show) ? show : 'all';
  });
  readonly category = computed(() => {
    const category = this.queryParams().get('category') as PluginCategory;
    return CATEGORIES.includes(category) ? category : null;
  });

  private readonly matching = computed(() => {
    const words = normalizeText(this.query()).split(' ').filter(Boolean);
    const category = this.category();
    return (this.state.isAdmin() ? this.state.entries() : this.state.installed()).filter((e) => {
      if (category && categoryOf(e) !== category) return false;
      const haystack = normalizeText(this.searchText(e));
      return words.every((w) => haystack.includes(w));
    });
  });

  readonly counts = computed(() => {
    const entries = this.matching();
    return Object.fromEntries(SHOWS.map((s) => [s, entries.filter((e) => this.inShow(s, e)).length])) as Record<Show, number>;
  });

  /** Browsing splits installed from the catalogue; a search or a filter lists one flat result. */
  readonly sections = computed(() => {
    const entries = this.matching().filter((e) => this.inShow(this.show(), e));
    if (this.show() !== 'all' || this.query().trim() || this.category()) return entries.length ? [{ key: null, entries }] : [];
    return [
      { key: 'installed', entries: entries.filter((e) => e.installed) },
      { key: 'available', entries: entries.filter((e) => !e.installed) },
    ].filter((s) => s.entries.length);
  });

  readonly emptyKey = computed(() => {
    if (this.query().trim()) return 'settings.plugins.search.no_results';
    if (this.show() === 'available') {
      const status = this.state.catalogueStatus();
      return status === 'error' ? 'settings.plugins.search.catalogue_error' : status === 'no-sources' ? 'settings.plugins.search.no_sources' : 'settings.plugins.search.no_catalog';
    }
    if (this.show() === 'updates') return 'settings.plugins.search.no_updates';
    if (this.category()) return 'settings.plugins.search.no_category';
    return 'settings.plugins.empty';
  });

  /** Built once per entry list, so a card's menu input only changes with its plugin. */
  readonly actionsById = computed(() => {
    const open = (report: PluginInspectReport) => this.consentSheet()?.open(report);
    return new Map(this.state.entries().map((e) => [e.id, this.state.actionsFor(e, open)]));
  });

  setShow(show: Show): void {
    this.setParams({ show: show === 'all' ? null : show });
  }

  toggleCategory(id: PluginCategory): void {
    this.setParams({ category: this.category() === id ? null : id });
  }

  onQuery(value: string): void {
    this.query.set(value);
    this.setParams({ q: value.trim() || null });
  }

  private setParams(queryParams: Record<string, string | null>): void {
    void this.router.navigate([], { relativeTo: this.route, queryParams, queryParamsHandling: 'merge', replaceUrl: true });
  }

  private inShow(show: Show, e: PluginEntry): boolean {
    switch (show) {
      case 'installed':
        return !!e.installed;
      case 'updates':
        return !!this.state.badgeFor(e);
      case 'available':
        return !e.installed;
      default:
        return true;
    }
  }

  private searchText(e: PluginEntry): string {
    return [
      e.name,
      e.id,
      e.installed?.author || e.catalog?.plugin.author || '',
      this.state.descriptionFor(e),
      this.translate.instant(`settings.plugins.category.${categoryOf(e)}`),
    ].join(' ');
  }

  ngOnInit(): void {
    void this.state.reload();
  }

  pickFile(): void {
    this.fileInput()?.nativeElement.click();
  }

  /** Inspect uploads to staging regardless of outcome; the consent sheet renders either the consent UI or the refusal. */
  async onFilePicked(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;

    this.uploading.set(true);
    try {
      this.consentSheet()?.open(await this.api.inspect(file));
    } catch {
      // The global error interceptor already toasts the server's message.
    } finally {
      this.uploading.set(false);
    }
  }

  openSources(): void {
    this.sourcesDialog()?.open();
  }

  openSettings(): void {
    void this.settingsDialog()?.open();
  }
}
