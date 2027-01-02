import { Component, computed, effect, inject, signal, viewChild } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router } from '@angular/router';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { translatePlural } from '../../core/pipes/translate-plural.pipe';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { PluginUiRegistryService } from '../../core/plugin-ui/plugin-ui-registry.service';
import { evaluateWhen } from '../../core/plugin-ui/when-evaluator';
import { AuthService } from '../../core/services/auth.service';
import { TvService } from '../../core/services/tv.service';
import { DeviceService } from '../../core/services/device.service';
import { SettingsApiService, settingsSecretsSet } from '../../core/services/api/settings-api.service';
import { ToastService } from '../../core/services/toast.service';
import { NavbarService } from '../../core/services/navbar.service';
import { SchemaFormComponent, SchemaFormValue } from '../../shared/components/schema-form/schema-form';
import { ProviderListComponent } from '../../shared/components/provider-list/provider-list';
import {
  ProviderDraft,
  ProviderImplementation,
  ProviderListAction,
  ProviderListLabels,
  ProviderRowAction,
  ProviderTestResult,
} from '../../shared/components/provider-list/provider-list.types';
import { DataTableComponent } from '../../shared/components/data-table/data-table';
import type {
  ListAction,
  RowAction,
  TableRow,
  TableRowAction,
} from '../../shared/components/data-table/data-table.types';
import { ReleasesModalComponent } from '../media-detail/components/releases-modal/releases-modal.component';
import { RowReleasePicker } from './row-release-picker';
import {
  FORM_ACTION_IDS,
  TABLE_ROW_ACTION_IDS,
  type FieldDef,
  type FormConfigPage,
  type FormCoreAction,
  type FormDownloadAction,
  type FormUploadAction,
  type FormItem,
  type TableRowActionId,
} from '@fliks/plugin-ui';

/** A manifest is untrusted JSON, so the declared union has to be re-checked at runtime. */
function isTableRowActionId(value: string): value is TableRowActionId {
  return (TABLE_ROW_ACTION_IDS as readonly string[]).includes(value);
}
import { AnyConfigPage, ProvidersView, TableView, isFormView, isProvidersView, isTableView } from './view-kinds.types';
import { safeFileName, saveFile } from '../../core/plugins/save-file.plugin';
import { isMediaKind, mediaDetailLink, kindOf } from '../../core/media-kinds';

type UnavailableReason = 'unknown_plugin' | 'unknown_view';

/** A plugin's own `testConnection` wire shape — `messageKey` names an entry in its manifest
 *  `i18n` dict, `detail` the dynamic half (an HTTP status, its own error text). */
interface PluginTestConnectionResponse {
  ok: boolean;
  warning?: boolean;
  messageKey: string;
  detail?: string;
}

/** `app_settings` stores text but the form is typed (a "false" toggle renders checked), so values are coerced;
 *  an unset number stays empty, which is what "no cleanup" means. */
/** A `status` item has no `fields`/`kind: 'group'` of its own to recurse into — only a bare
 *  field or a group's own fields are operator-editable settings. */
function flattenFields(items: readonly FormItem[]): FieldDef[] {
  const out: FieldDef[] = [];
  for (const item of items) {
    if (item.kind === 'group') out.push(...item.fields);
    else if (item.kind === undefined || item.kind === 'field') out.push(item);
  }
  return out;
}

function statusSettingKeys(items: readonly FormItem[]): string[] {
  return items.filter((item) => item.kind === 'status').map((item) => item.settingKey);
}

function typedSetting(field: FieldDef, raw: string | null | undefined): string | number | boolean {
  if (field.type === 'toggle') {
    return raw === undefined || raw === null || raw === '' ? Boolean(field.default) : raw === 'true';
  }
  if (field.type === 'number') {
    const source = raw !== undefined && raw !== null && raw !== '' ? raw : field.default;
    if (source === undefined || source === null || source === '') return '';
    const n = Number(source);
    return Number.isFinite(n) ? n : '';
  }
  if (field.secret) return raw ?? '';
  return raw ?? (field.default != null ? String(field.default) : '');
}

/** Generic chrome for a real plugin's `providers` page — the plugin owns only field/implementation labelKeys. */
const PLUGIN_PROVIDER_LABELS: ProviderListLabels = {
  newLabelKey: 'provider_list.new',
  colNameKey: 'provider_list.col_name',
  colImplementationKey: 'provider_list.col_implementation',
  colPriorityKey: 'provider_list.col_priority',
  colEnabledKey: 'common.active',
  actionsKey: 'common.actions',
  editKey: 'common.edit',
  deleteKey: 'common.delete',
  saveKey: 'common.save',
  cancelKey: 'common.cancel',
  createTitleKey: 'provider_list.create_title',
  editTitleKey: 'provider_list.edit_title',
  fieldNameKey: 'provider_list.field_name',
  fieldImplementationKey: 'provider_list.field_implementation',
  fieldPriorityKey: 'provider_list.field_priority',
  fieldEnabledKey: 'provider_list.field_enabled',
  emptyKey: 'provider_list.empty',
  loadErrorKey: 'provider_list.load_error',
  confirmDeleteKey: 'provider_list.confirm_delete',
  deleteErrorKey: 'provider_list.delete_error',
  testConnectionKey: 'provider_list.test_connection',
};

/** Resolves `plugins/:pluginId/:view` to a `ConfigPage` and renders it by `kind` (`form` when absent). */
@Component({
  selector: 'app-plugin-view',
  imports: [
    TranslatePipe,
    SchemaFormComponent,
    ProviderListComponent,
    DataTableComponent,
    ReleasesModalComponent, LucideDynamicIcon,
  ],
  providers: [RowReleasePicker],
  templateUrl: './plugin-view.html',
})
export class PluginViewComponent {
  protected readonly icons = icons;

  private readonly route = inject(ActivatedRoute);
  private readonly registry = inject(PluginUiRegistryService);
  private readonly http = inject(HttpClient);
  private readonly settingsApi = inject(SettingsApiService);
  private readonly translate = inject(TranslateService);
  private readonly router = inject(Router);
  private readonly toast = inject(ToastService);
  private readonly auth = inject(AuthService);
  readonly releasePicker = inject(RowReleasePicker);
  private readonly releasesModal = viewChild(ReleasesModalComponent);
  private readonly tv = inject(TvService);
  private readonly device = inject(DeviceService);

  // Angular reuses this component across param changes on the same route
  // config (same wildcard path, different pluginId/view) — read reactively.
  private readonly params = toSignal(this.route.paramMap);

  readonly pluginId = computed(() => this.params()?.get('pluginId') ?? '');
  readonly view = computed(() => this.params()?.get('view') ?? '');

  readonly page = computed<AnyConfigPage | undefined>(() => this.registry.configPage(this.pluginId(), this.view()));

  /** Plugin routes carry no `data.titleKey`, so the page's own label is the title, set here and cleared on exit ({@link NavbarService}). */
  private readonly navbar = inject(NavbarService);
  private readonly pageTitleEffect = effect(() => {
    const key = this.page()?.labelKey;
    this.navbar.setPageTitle(key ? this.translate.instant(key) : '');
  });

  readonly reason = computed<UnavailableReason | null>(() => {
    if (!this.registry.hasPlugin(this.pluginId())) return 'unknown_plugin';
    if (!this.page()) return 'unknown_view';
    return null;
  });

  readonly providersView = computed<ProvidersView | null>(() => {
    const p = this.page();
    return p && isProvidersView(p) ? p : null;
  });

  readonly tableView = computed<TableView | null>(() => {
    const p = this.page();
    return p && isTableView(p) ? p : null;
  });

  readonly formPage = computed<FormConfigPage | null>(() => {
    const p = this.page();
    return p && isFormView(p) ? p : null;
  });

  // --- `form` kind: pure key/value settings under `plugin.<id>.` ---
  readonly formValue = signal<SchemaFormValue>({});
  readonly formLoading = signal(true);
  readonly formSaving = signal(false);
  /** Keys of `secret: true` fields the server holds a value for but does not return. */
  readonly formSecretsSet = signal<readonly string[]>([]);
  readonly formActionBusy = signal<string | null>(null);

  // --- `providers` kind: the driver list is itself a proxied route ---
  readonly resolvedImplementations = signal<ProviderImplementation[] | null>(null);
  /** A failed fetch still resolves to `[]` (so the renderer mounts), but that's
   *  indistinguishable from a real driver with no fields — flag it separately. */
  readonly implementationsLoadError = signal(false);

  constructor() {
    this.releasePicker.attach(() => this.releasesModal(), () => this.pluginId());
    effect(() => {
      const p = this.page();
      if (p && isFormView(p)) void this.loadFormValue(p.fields);
    });
    effect(() => {
      const p = this.page();
      if (p && isProvidersView(p)) void this.loadImplementations(p.implementations);
    });
  }

  private async loadFormValue(items: readonly FormItem[]): Promise<void> {
    this.formLoading.set(true);
    try {
      const all = await this.settingsApi.getAll();
      const prefix = `plugin.${this.pluginId()}.`;
      const value: SchemaFormValue = {};
      for (const field of flattenFields(items)) value[field.key] = typedSetting(field, all[prefix + field.key]);
      // Read-only: whatever the plugin last wrote via `config.set`, keyed by its own settingKey.
      for (const key of statusSettingKeys(items)) value[key] = all[prefix + key] ?? '';
      this.formValue.set(value);
      this.formSecretsSet.set(
        settingsSecretsSet(all)
          .filter((k) => k.startsWith(prefix))
          .map((k) => k.slice(prefix.length)),
      );
    } finally {
      this.formLoading.set(false);
    }
  }

  /** An unknown id renders nothing: a `data` plugin cannot ship code, so core is the only
   *  thing that can act. `FormActionId` is the whole catalogue. */
  formActions(page: FormConfigPage): FormCoreAction[] {
    return (page.actions ?? []).filter(
      (a): a is FormCoreAction => 'actionId' in a && (FORM_ACTION_IDS as readonly string[]).includes(a.actionId),
    );
  }

  /** Hidden on TV: no file picker or save target there. */
  fileActions(page: FormConfigPage): (FormUploadAction | FormDownloadAction)[] {
    if (this.tv.isTv()) return [];
    return (page.actions ?? []).filter(
      (a): a is FormUploadAction | FormDownloadAction => 'kind' in a && (a.kind === 'upload' || a.kind === 'download'),
    );
  }

  runFileAction(action: FormUploadAction | FormDownloadAction): void {
    if (action.kind === 'download') {
      void this.download(action);
      return;
    }
    const input = document.createElement('input');
    input.type = 'file';
    if (action.accept) input.accept = action.accept;
    input.onchange = () => {
      const file = input.files?.[0];
      if (file) void this.upload(action, file);
    };
    input.click();
  }

  private pluginRoute(route: string): string {
    return `/api/plugins/${this.pluginId()}${route}`;
  }

  private async upload(action: FormUploadAction, file: File): Promise<void> {
    if (file.size > action.maxBytes) {
      this.toast.error(this.translate.instant('plugin_view.file_too_large', { max: Math.floor(action.maxBytes / 1024) }));
      return;
    }
    this.formActionBusy.set(action.id);
    try {
      await firstValueFrom(
        this.http.post(this.pluginRoute(action.route), file, { headers: { 'Content-Type': 'application/octet-stream' } }),
      );
      this.toast.success(this.translate.instant(action.successKey));
    } catch {
      // surfaced by the global error interceptor
    } finally {
      this.formActionBusy.set(null);
    }
  }

  private async download(action: FormDownloadAction): Promise<void> {
    this.formActionBusy.set(action.id);
    try {
      const res = await firstValueFrom(
        this.http.get(this.pluginRoute(action.route), { responseType: 'blob', observe: 'response' }),
      );
      const cd = res.headers.get('Content-Disposition') ?? '';
      const star = /filename\*=UTF-8''([^;]+)/i.exec(cd)?.[1];
      const plain = /filename="?([^";]+)"?/i.exec(cd)?.[1];
      const name = safeFileName(star ? decodeURIComponent(star) : (plain ?? ''), action.id);
      await saveFile(res.body as Blob, name);
    } catch {
      // surfaced by the global error interceptor
    } finally {
      this.formActionBusy.set(null);
    }
  }

  async runFormAction(action: FormCoreAction): Promise<void> {
    this.formActionBusy.set(action.id);
    try {
      const res = await firstValueFrom(
        this.http.post<{ configured: boolean; delivered: number; failures: string[] }>(
          `/api/plugins/${this.pluginId()}/events/test`,
          {},
        ),
      );
      if (!res.configured) this.toast.warning(this.translate.instant('plugin_view.webhook_test_unconfigured'));
      else if (res.failures.length) {
        this.toast.error(this.translate.instant('plugin_view.webhook_test_failed', { detail: res.failures.join('; ') }));
      } else {
        this.toast.success(translatePlural(this.translate, 'plugin_view.webhook_test_ok', res.delivered));
      }
    } catch {
      // surfaced by the global error interceptor
    } finally {
      this.formActionBusy.set(null);
    }
  }

  async saveForm(): Promise<void> {
    this.formSaving.set(true);
    try {
      const fields = flattenFields(this.formPage()?.fields ?? []);
      const editableKeys = new Set(fields.map((f) => f.key));
      const secretKeys = new Set(fields.filter((f) => f.secret).map((f) => f.key));
      const prefix = `plugin.${this.pluginId()}.`;
      const patch: Record<string, string | null> = {};
      // A `status` key is loaded into the same value bag for display, but the plugin owns
      // it — writing it back here would race whatever it writes via `config.set`.
      for (const [k, v] of Object.entries(this.formValue())) {
        if (!editableKeys.has(k)) continue;
        // A blank secret keeps the stored value; `null` is the value bag's erase marker.
        if (secretKeys.has(k)) {
          if (v === null) patch[prefix + k] = null;
          else if (String(v) !== '') patch[prefix + k] = String(v);
        } else patch[prefix + k] = v === null ? '' : String(v);
      }
      await this.settingsApi.setBulk(patch);
    } finally {
      this.formSaving.set(false);
    }
  }

  /** A manifest declares routes relative to itself — only the proxy at
   *  `/api/plugins/<id>/` actually serves them. */
  resourceUrl(path: string): string {
    return `/api/plugins/${this.pluginId()}${path}`;
  }

  private async loadImplementations(route: string): Promise<void> {
    this.resolvedImplementations.set(null);
    this.implementationsLoadError.set(false);
    try {
      this.resolvedImplementations.set(
        await firstValueFrom(this.http.get<ProviderImplementation[]>(this.resourceUrl(route))),
      );
    } catch {
      // An empty list here is indistinguishable from "no fields to show" — surface it instead.
      this.resolvedImplementations.set([]);
      this.implementationsLoadError.set(true);
    }
  }

  /** Tests the unsaved draft — `ProvidersConfigPage.testConnection`, distinct from
   *  `actions[]`: there is no row yet, so no `:id` to substitute. */
  providerTestConnection(view: ProvidersView): ((draft: ProviderDraft) => Promise<ProviderTestResult>) | null {
    const test = view.testConnection;
    if (!test) return null;
    return async (draft: ProviderDraft) => {
      try {
        const res = await firstValueFrom(
          this.http.post<PluginTestConnectionResponse>(this.resourceUrl(test.route), draft),
        );
        return { ok: res.ok, warning: res.warning, message: this.resolvePluginMessage(res.messageKey, res.detail) };
      } catch {
        return { ok: false, message: this.translate.instant('provider_list.test_network_error') };
      }
    };
  }

  /** `messageKey` names an entry in the plugin manifest `i18n` dict (merged by `PluginI18nService`); a miss falls back instead of printing the key. */
  private resolvePluginMessage(messageKey: string, detail?: string): string {
    const resolved = this.translate.instant(messageKey);
    const base = resolved === messageKey ? this.translate.instant('provider_list.test_unknown_result') : resolved;
    return detail ? `${base} - ${detail}` : base;
  }

  /** `actions[].scope: 'row'`: `route` is only host-prefixed here; `ProviderListComponent` substitutes the row's `:id`. */
  providerRowActions(view: ProvidersView): ProviderRowAction[] {
    return (view.actions ?? [])
      .filter((a) => a.scope === 'row' && a.slot !== 'cooldown-reset')
      .map((a) => this.toProviderRowAction(a));
  }

  /** The cooldown reset renders beside the cooldown instead of as another button, so it is
   *  pulled out of `providerRowActions` rather than rendered twice. */
  providerCooldownAction(view: ProvidersView): ProviderRowAction | null {
    const action = (view.actions ?? []).find((a) => a.scope === 'row' && a.slot === 'cooldown-reset');
    return action ? this.toProviderRowAction(action) : null;
  }

  private toProviderRowAction(a: NonNullable<ProvidersView['actions']>[number]): ProviderRowAction {
    return {
      labelKey: a.labelKey,
      method: a.method,
      route: this.resourceUrl(a.route),
      confirmKey: a.confirmKey,
      result: a.result,
      successKey: a.successKey,
      afterSave: a.afterSave,
    };
  }

  /** `actions[].scope: 'list'` — rendered once above the rows, run with no draft. Toasts
   *  `successKey` like a row action does. */
  providerListActions(view: ProvidersView): ProviderListAction[] {
    return (view.actions ?? [])
      .filter((a) => a.scope === 'list')
      .map((a) => ({
        labelKey: a.labelKey,
        run: async () => {
          const res = await firstValueFrom(
            this.http.request(a.method, this.resourceUrl(a.route), { body: {} }),
          );
          if (a.successKey) {
            const params = res && typeof res === 'object' ? (res as Record<string, unknown>) : undefined;
            this.toast.success(this.translate.instant(a.successKey, params));
          }
        },
      }));
  }

  /** `proxy` and `releases` carry plugin-relative paths, a `submenu` its children's. `when` is evaluated here, not in `<app-data-table>`, which shouldn't know about permissions;
   *  the row-scoped `visibleWhen` passes through. */
  tableRowActions(view: TableView): RowAction[] {
    return this.allowedActions(view.rowActions ?? []).map((a) =>
      a.kind === 'submenu'
        ? { ...a, children: this.allowedActions(a.children).map((c) => this.resolved(c)) }
        : this.resolved(a),
    );
  }

  private allowedActions<T extends RowAction>(actions: readonly T[]): T[] {
    return actions.filter((a) => evaluateWhen(a.when, this.whenContext()));
  }

  /** Declared paths are the plugin's own; the table calls them through its proxy. */
  private resolved(a: TableRowAction): TableRowAction {
    if (a.kind === 'proxy') return { ...a, path: this.resourceUrl(a.path) };
    if (a.kind === 'releases')
      return { ...a, search: this.resourceUrl(a.search), grab: this.resourceUrl(a.grab) };
    return a;
  }

  /** Same rule as a row action: a clear-all the viewer's routes refuse is a button that 403s. */
  tableListActions(view: TableView): ListAction[] {
    return (view.listActions ?? [])
      .filter((a) => evaluateWhen(a.when, this.whenContext()))
      .map((a) => ({ ...a, path: this.resourceUrl(a.path) }));
  }

  private whenContext() {
    return {
      isAdmin: this.auth.user()?.isAdmin ?? false,
      hasPermission: (p: string) => this.auth.hasPermission(p),
      isTv: this.tv.isTv(),
      isTouch: this.device.isTouch(),
    };
  }

  /** Merges a page's own wording over the generic provider-list chrome. */
  providerLabels(view: ProvidersView): ProviderListLabels {
    const l = view.labels;
    return {
      ...PLUGIN_PROVIDER_LABELS,
      ...(l?.newKey ? { newLabelKey: l.newKey } : {}),
      ...(l?.emptyKey ? { emptyKey: l.emptyKey } : {}),
      ...(l?.testKey ? { testConnectionKey: l.testKey } : {}),
      ...(l?.deleteConfirmKey ? { confirmDeleteKey: l.deleteConfirmKey } : {}),
      ...(l?.createTitleKey ? { createTitleKey: l.createTitleKey } : {}),
      ...(l?.editTitleKey ? { editTitleKey: l.editTitleKey } : {}),
    };
  }

  /** Resolves a `TableRowActionId` against its row (today: jump to its media page); an episode row lands on the episode, not the series root. */
  tableResolveAction = (actionId: string, row: TableRow): (() => void) | undefined => {
    if (!isTableRowActionId(actionId)) return undefined;
    const id = row['mediaId'];
    const type = row['mediaType'];
    // Both columns or no button: guessing the type sends a series to a movie page.
    if (id == null || !isMediaKind(type)) return undefined;
    const episodeId = row['episodeId'];
    const detail = mediaDetailLink(type, String(id)).join('/');
    const url = episodeId != null && kindOf(type).hasSeasons ? `${detail}/episode/${episodeId}` : detail;
    return () => {
      void this.router.navigateByUrl(url);
    };
  };
}
