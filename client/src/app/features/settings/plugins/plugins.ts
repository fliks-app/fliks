import { Component, ElementRef, OnDestroy, OnInit, computed, inject, signal, viewChild } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { DropdownMenuComponent } from '../../../shared/components/dropdown-menu';
import { EnabledSwitchComponent } from '../../../shared/components/enabled-switch';
import { CardActionsDirective } from '../../../shared/directives/card-actions.directive';
import { normalizeText } from '../../../core/utils/normalize-text';
import { PluginInspectReport, PluginsApiService } from '../../../core/services/api/plugins-api.service';
import { NavbarService } from '../../../core/services/navbar.service';
import { ScrollMemoryService } from '../../../core/services/scroll-memory.service';
import { PluginInstallConsentComponent } from './plugin-install-consent/plugin-install-consent';
import { PluginSourcesComponent } from './plugin-sources/plugin-sources';
import { PluginSettingsComponent } from './plugin-settings/plugin-settings';
import { CATEGORIES, PluginCategory, PluginEntry, PluginsState, categoryOf, mediaKindsOf, pluginPosterName } from './plugins-state';

const SHOWS = ['installed', 'available'] as const;
type Show = (typeof SHOWS)[number];
/** Kinds the metadata filter lists first, in this order; any other follows. */
const KIND_ORDER = ['movie', 'series', 'book', 'comic', 'album'];
const kindRank = (k: string) => (KIND_ORDER.includes(k) ? KIND_ORDER.indexOf(k) : KIND_ORDER.length);

@Component({
  selector: 'app-plugins-settings',
  imports: [
    NgTemplateOutlet,
    RouterLink,
    TranslatePipe,
    DropdownMenuComponent,
    EnabledSwitchComponent,
    CardActionsDirective,
    PluginInstallConsentComponent,
    PluginSettingsComponent,
    PluginSourcesComponent, LucideDynamicIcon,
  ],
  templateUrl: './plugins.html',
})
export class PluginsSettingsComponent implements OnInit, OnDestroy {
  private static readonly SCROLL_KEY = 'admin-plugins';
  protected readonly icons = icons;

  private readonly api = inject(PluginsApiService);
  private readonly translate = inject(TranslateService);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  protected readonly state = inject(PluginsState);
  private readonly scrollMemory = inject(ScrollMemoryService);
  private readonly navbar = inject(NavbarService);

  private readonly fileInput = viewChild<ElementRef<HTMLInputElement>>('fileInput');
  private readonly consentSheet = viewChild<PluginInstallConsentComponent>('consentSheet');
  private readonly sourcesDialog = viewChild<PluginSourcesComponent>('sourcesDialog');
  private readonly settingsDialog = viewChild<PluginSettingsComponent>('settingsDialog');

  readonly uploading = signal(false);
  protected readonly posterName = pluginPosterName;

  protected readonly categoryIds = CATEGORIES;
  protected readonly categoryOf = categoryOf;
  // Filters live in the URL: other pages link to `?show=available`, and coming back from a detail page restores them.
  private readonly queryParams = toSignal(this.route.queryParamMap, { initialValue: this.route.snapshot.queryParamMap });
  /** Not read back from the URL while typing, which would reset the caret. */
  readonly query = signal(this.route.snapshot.queryParamMap.get('q') ?? '');
  /** The catalogue is for admins, the only ones who can install from it. */
  protected readonly shows = computed<readonly Show[]>(() => (this.state.isAdmin() ? SHOWS : ['installed']));
  readonly show = computed<Show>(() => {
    const show = this.queryParams().get('show') as Show;
    return this.shows().includes(show) ? show : 'installed';
  });
  readonly category = computed(() => {
    const category = this.queryParams().get('category') as PluginCategory;
    return CATEGORIES.includes(category) ? category : null;
  });

  /** Narrows the metadata block to the providers of one media kind. */
  readonly kind = computed(() => this.queryParams().get('kind'));

  private readonly matching = computed(() => {
    const words = normalizeText(this.query()).split(' ').filter(Boolean);
    return this.state.entries().filter((e) => words.every((w) => normalizeText(this.searchText(e)).includes(w)));
  });

  readonly installedEntries = computed(() => this.matching().filter((e) => e.installed));
  /** What the catalogs offer, installed or not. */
  private readonly catalogEntries = computed(() => this.matching().filter((e) => e.catalog));

  readonly counts = computed<Record<Show, number>>(() => ({
    installed: this.installedEntries().length,
    available: this.catalogEntries().length,
  }));

  /** One block per category, in a fixed order; the category filter keeps one. A kind the block lacks filters nothing. */
  readonly blocks = computed(() => {
    const category = this.category();
    return CATEGORIES.filter((c) => !category || c === category)
      .map((id) => {
        const all = this.catalogEntries().filter((e) => categoryOf(e) === id);
        const kinds = id === 'metadata' ? [...new Set(all.flatMap(mediaKindsOf))].sort((a, b) => kindRank(a) - kindRank(b)) : [];
        const kind = kinds.length > 1 && kinds.includes(this.kind()!) ? this.kind() : null;
        return {
          id,
          total: all.length,
          kinds: kinds.length > 1 ? kinds : [],
          kind,
          entries: kind ? all.filter((e) => mediaKindsOf(e).includes(kind)) : all,
        };
      })
      .filter((b) => b.total);
  });

  readonly emptyKey = computed(() => {
    if (this.query().trim()) return 'settings.plugins.search.no_results';
    if (this.show() === 'installed') return 'settings.plugins.empty';
    if (this.category()) return 'settings.plugins.search.no_category';
    const status = this.state.catalogueStatus();
    return status === 'error' ? 'settings.plugins.search.catalogue_error' : status === 'no-sources' ? 'settings.plugins.search.no_sources' : 'settings.plugins.search.no_catalog';
  });

  private readonly openConsent = (report: PluginInspectReport) => this.consentSheet()?.open(report);

  /** Built once per entry list, so a card only rebuilds its long-press menu with its plugin. */
  readonly actionsById = computed(
    () => new Map(this.state.entries().map((e) => [e.id, () => this.state.actionsFor(e, this.openConsent)])),
  );

  protected readonly categoryIcons: Record<PluginCategory, (typeof icons)[keyof typeof icons]> = {
    metadata: icons.Database,
    download: icons.Download,
    notifications: icons.Bell,
    other: icons.Package,
  };

  /** The update when there is one, else the newest version. */
  install(e: PluginEntry): void {
    const version = e.updateTo ?? e.catalog?.latestVersion;
    if (e.catalog && version) void this.state.installVersion(e.catalog, version, this.openConsent);
  }

  author(e: PluginEntry): string {
    return e.installed?.author || e.catalog?.plugin.author || '';
  }

  hideBrokenLogo(event: Event): void {
    (event.target as HTMLImageElement).style.display = 'none';
  }

  setShow(show: Show): void {
    this.setParams({ show: show === 'installed' ? null : show });
  }

  setCategory(id: PluginCategory | null): void {
    this.setParams({ category: id });
  }

  setKind(kind: string | null): void {
    this.setParams({ kind });
  }

  onQuery(value: string): void {
    this.query.set(value);
    this.setParams({ q: value.trim() || null });
  }

  private setParams(queryParams: Record<string, string | null>): void {
    void this.router.navigate([], { relativeTo: this.route, queryParams, queryParamsHandling: 'merge', replaceUrl: true });
  }


  private searchText(e: PluginEntry): string {
    return [
      e.name,
      e.id,
      this.author(e),
      this.state.descriptionFor(e),
      this.translate.instant(`settings.plugins.category.${categoryOf(e)}`),
    ].join(' ');
  }

  ngOnInit(): void {
    this.scrollMemory.activate(PluginsSettingsComponent.SCROLL_KEY);
    // The root state still holds the list, so the page is laid out before the reload lands.
    if (this.navbar.navigatedBack()) this.scrollMemory.restoreSticky(PluginsSettingsComponent.SCROLL_KEY);
    void this.state.reload();
  }

  ngOnDestroy(): void {
    this.scrollMemory.deactivateIf(PluginsSettingsComponent.SCROLL_KEY);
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
