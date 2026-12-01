import { Component, OnInit, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { DatePipe } from '@angular/common';
import { toSignal } from '@angular/core/rxjs-interop';
import { Location } from '@angular/common';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { map } from 'rxjs';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { SERVER_SINCE, ServerVersionService } from '../../../../core/services/server-version.service';
import { PluginInspectReport, PluginJob, PluginUpdatePolicy, PluginsApiService } from '../../../../core/services/api/plugins-api.service';
import { ToastService } from '../../../../core/services/toast.service';
import { SettingsApiService } from '../../../../core/services/api/settings-api.service';
import { DropdownToggleDirective } from '../../../../shared/directives/dropdown-toggle.directive';
import { SelectedOptionDirective } from '../../../../shared/directives/selected-option.directive';
import { ErrorBadgeComponent } from '../../../../shared/components/error-badge';
import { PluginMetricsPanelComponent } from '../plugin-metrics-panel/plugin-metrics-panel';
import { PluginInstallConsentComponent } from '../plugin-install-consent/plugin-install-consent';
import { trustBadgeFor } from '../plugin-trust';
import { statusBadgeFor, statusDetail } from '../plugin-status';
import { capabilityLabels } from '../plugin-capability';
import { PluginsState, pluginPosterName } from '../plugins-state';

/** One plugin, installed or offered by a catalog: what it is, what it may do, and its card's actions. */
@Component({
  selector: 'app-plugin-detail',
  imports: [
    RouterLink,
    DatePipe,
    TranslatePipe,
    ErrorBadgeComponent,
    PluginMetricsPanelComponent,
    PluginInstallConsentComponent, LucideDynamicIcon,
    DropdownToggleDirective,
    SelectedOptionDirective,
  ],
  templateUrl: './plugin-detail.html',
})
export class PluginDetailComponent implements OnInit {
  protected readonly icons = icons;

  private readonly translate = inject(TranslateService);
  protected readonly state = inject(PluginsState);
  private readonly versions = inject(ServerVersionService);
  private readonly settings = inject(SettingsApiService);
  private readonly api = inject(PluginsApiService);
  private readonly toast = inject(ToastService);
  private readonly router = inject(Router);
  private readonly location = inject(Location);
  /** `plugins.allow_older_versions`: on, the page lists every version the catalog offers. */
  private readonly allowOlderVersions = signal(false);
  protected readonly hasUpdatePolicy = computed(() => this.versions.supports(SERVER_SINCE.pluginUpdatePolicy));
  protected readonly posterName = pluginPosterName;
  private readonly consentSheet = viewChild<PluginInstallConsentComponent>('consentSheet');

  private readonly pluginId = toSignal(inject(ActivatedRoute).paramMap.pipe(map((p) => p.get('pluginId') ?? '')), {
    initialValue: '',
  });

  protected readonly entry = computed(() => this.state.entry(this.pluginId()));
  protected readonly actions = computed(() => {
    const e = this.entry();
    const open = (report: PluginInspectReport) => this.consentSheet()?.open(report);
    return e ? this.state.actionsFor(e, open, false) : [];
  });
  /** Newest first, as a version list is read top down. */
  protected readonly pickableVersions = computed(() => {
    const catalog = this.entry()?.catalog;
    if (!catalog || !this.allowOlderVersions() || !this.state.isAdmin()) return [];
    return [...catalog.plugin.installable].reverse().map((v) => v.version);
  });
  protected readonly jobs = signal<PluginJob[]>([]);
  protected readonly jobBusy = signal<string | null>(null);
  private readonly loadJobs = effect(() => {
    const id = this.pluginId();
    const on = this.versions.supports(SERVER_SINCE.pluginJobs) && !!this.entry()?.installed;
    if (on && id) untracked(() => void this.refreshJobs(id));
  });
  protected readonly metrics = computed(() => this.state.metricsByPluginId().get(this.pluginId()) ?? null);

  protected readonly policies: PluginUpdatePolicy[] = ['auto', 'ask', 'never'];
  protected readonly trustBadgeFor = trustBadgeFor;
  protected readonly status = computed(() => {
    const row = this.entry()?.installed;
    return row ? statusBadgeFor(row) : null;
  });
  protected readonly statusDetail = computed(() => {
    const row = this.entry()?.installed;
    return row ? statusDetail(row) : null;
  });
  protected readonly description = computed(() => {
    const e = this.entry();
    return e ? this.state.descriptionFor(e) : '';
  });
  protected readonly author = computed(() => {
    const e = this.entry();
    return e?.installed?.author || e?.catalog?.plugin.author || '';
  });
  protected readonly capabilities = computed(() => {
    const e = this.entry();
    return capabilityLabels(this.translate, e?.installed?.capabilities ?? this.offeredCapabilities() ?? []);
  });
  /** The permissions the latest installable version declares; null when the catalog publishes none. */
  protected readonly offeredCapabilities = computed(() => this.entry()?.catalog?.plugin.installable.at(-1)?.capabilities ?? null);
  protected readonly heldDetail = computed(() => {
    const h = this.entry()?.installed?.heldUpdate;
    if (!h) return null;
    const key = h.reason === 'new-scopes' ? 'new_scopes' : 'failed';
    return this.translate.instant(`settings.plugins.held_update.${key}`, { version: h.version, detail: h.detail });
  });

  ngOnInit(): void {
    void this.state.reload();
    if (this.state.isAdmin()) void this.loadOlderVersionsSetting();
  }

  private async loadOlderVersionsSetting(): Promise<void> {
    try {
      this.allowOlderVersions.set((await this.settings.get('plugins.allow_older_versions'))?.value === 'true');
    } catch {
      this.allowOlderVersions.set(false);
    }
  }

  /** Back to the list as it was left (filters, search) when that is where this page was opened from. */
  back(event: Event): void {
    const from = this.router.lastSuccessfulNavigation()?.previousNavigation?.finalUrl;
    if (from && this.router.serializeUrl(from).split('?')[0] === '/admin/settings/plugins') {
      event.preventDefault();
      this.location.back();
    }
  }

  private async refreshJobs(id: string): Promise<void> {
    try {
      this.jobs.set(await this.api.jobs(id));
    } catch {
      this.jobs.set([]);
    }
  }

  async runJob(job: PluginJob): Promise<void> {
    this.jobBusy.set(job.name);
    try {
      await this.api.runJob(this.pluginId(), job.name);
      this.toast.success(this.translate.instant('settings.plugins.jobs.started', { name: job.name }));
      await this.refreshJobs(this.pluginId());
    } catch {
      // handled by global interceptor
    } finally {
      this.jobBusy.set(null);
    }
  }

  installVersion(version: string): void {
    const e = this.entry();
    if (!e?.catalog || version === e.installed?.version) return;
    void this.state.installVersion(e.catalog, version, (report) => this.consentSheet()?.open(report));
  }

  hideBrokenLogo(event: Event): void {
    (event.target as HTMLImageElement).style.display = 'none';
  }
}
