import {
  Component,
  DestroyRef,
  OnInit,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
  viewChild,
  ElementRef,
} from '@angular/core';
import { HttpClient, HttpContext, HttpParams } from '@angular/common/http';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { TvSelectDirective } from '../../directives/tv-select.directive';
import { Router } from '@angular/router';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { firstValueFrom, type Observable } from 'rxjs';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LocaleDatePipe } from '../../../core/pipes/locale-date.pipe';
import { formatBytes, formatSpeed } from '../../utils/download-format';
import { safeExternalUrl } from '../../utils/safe-url';
import { translatedServerMessage } from '../../../core/utils/server-message';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { SKIP_ERROR_TOAST } from '../../../core/interceptors/error.interceptor';
import { ToastService } from '../../../core/services/toast.service';
import { AppResumeService } from '../../../core/services/app-resume.service';
import { SseService } from '../../../core/services/sse.service';
import { TvService } from '../../../core/services/tv.service';
import { DeviceService } from '../../../core/services/device.service';
import { PaginationComponent } from '../pagination/pagination';
import { ProgressBadgeComponent } from '../progress-badge/progress-badge.component';
import {
  BadgeTone,
  CellValue,
  ListAction,
  PagedResult,
  OpenReleases,
  RowAction,
  RowActionItem,
  TableColumn,
  TableDetailField,
  TableFilter,
  TableRow,
  TableRowCondition,
  TableSubValue,
} from './data-table.types';
import { NgTemplateOutlet } from '@angular/common';
import { ModalHeaderComponent } from '../modal-header';
import { PopoverMenuComponent } from '../popover-menu';
import { ErrorBadgeComponent } from '../error-badge';
import { ModalComponent } from '../modal';
import { toggled } from '../../../core/utils/toggled';
import { TABLE_REFRESH_MIN_MS } from '@fliks/plugin-ui';

/** Keystroke-to-request debounce for a `search` filter — see `onSearchInput`. */
const SEARCH_DEBOUNCE_MS = 300;

/** The only classes a declared badge can resolve to. A `badges` entry is JSON from a
 *  manifest, so it is looked up here and never interpolated into the rendered `class`. */
const BADGE_CLASSES: Readonly<Record<BadgeTone, string>> = {
  neutral: 'badge-neutral',
  primary: 'badge-primary',
  secondary: 'badge-secondary',
  accent: 'badge-accent',
  info: 'badge-info',
  success: 'badge-success',
  warning: 'badge-warning',
  error: 'badge-error',
  ghost: 'badge-ghost',
};

/** The `table` view kind: declared columns and row actions, one declared default sort, no pluggable renderers; deliberately not a general grid. */
@Component({
  selector: 'app-data-table',
  imports: [
    ModalComponent,
    TvSelectDirective,
    PopoverMenuComponent,
    NgTemplateOutlet,
    ModalHeaderComponent,
    TranslatePipe,
    LocaleDatePipe,
    PaginationComponent,
    ProgressBadgeComponent,
    ErrorBadgeComponent, LucideDynamicIcon,
  ],
  providers: [LocaleDatePipe],
  templateUrl: './data-table.html',
})
export class DataTableComponent implements OnInit {
  protected readonly icons = icons;

  private readonly http = inject(HttpClient);
  private readonly router = inject(Router);
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly localeDate = inject(LocaleDatePipe);
  private readonly toast = inject(ToastService);
  private readonly tv = inject(TvService);
  private readonly device = inject(DeviceService);

  /** Empty renders no heading — an embedded table (a row action's result) carries its own. */
  readonly titleKey = input('');
  readonly listUrl = input.required<string>();
  readonly columns = input.required<readonly TableColumn[]>();
  readonly rowActions = input<readonly RowAction[]>([]);
  /** List-scope actions (`ListAction[]`) — rendered once, next to the title. */
  readonly listActions = input<readonly ListAction[]>([]);
  /** Applied once after load; there is no header-click re-sort. */
  readonly defaultSortKey = input<string | null>(null);
  readonly loadErrorKey = input('data_table.load_error');
  readonly emptyKey = input('data_table.empty');
  /** Resolves a core `actionId`; undefined = unknown = the button must not render (fail closed). */
  readonly resolveAction = input<(actionId: string, row: TableRow) => (() => void) | undefined>(
    () => undefined,
  );
  /** Runs a `releases` row action; without it the action does not render (fail closed). */
  readonly openReleases = input<OpenReleases | null>(null);
  /** `list` answers `{data,total,page,pageSize}` rather than a bare array. */
  readonly paged = input(false);
  readonly pageSize = input(20);
  /** Declared `search`/`select` filters, rendered above the table. */
  readonly filters = input<readonly TableFilter[]>([]);
  /** Query params every list request carries, beside the user's filters; a change reloads the first page. */
  readonly fixedParams = input<Readonly<Record<string, string>>>({});
  /** Adds a selection column and turns the declared `proxy` row actions into batch actions.
   *  Opt-in: a table read one row at a time should not grow a column asking to be ticked. */
  readonly bulkSelect = input(false);
  /** Poll the list this often while the page is on screen; 0 disables it. */
  readonly refreshMs = input(0);
  /** SSE event types that reload the list as they arrive. */
  readonly refreshOn = input<readonly string[]>([]);
  /** Rows pushed by the server replace the rows of the same `id` in place; `null` asks for a reload. */
  readonly rowPatches = input<Observable<readonly TableRow[] | null> | null>(null);

  readonly rows = signal<TableRow[]>([]);
  readonly loading = signal(true);
  readonly listError = signal('');
  readonly busy = signal<string | null>(null);
  readonly listActionBusy = signal<string | null>(null);

  /** Not pruned on reload: `refreshMs` polling must not wipe a selection under the user's hands; a stale id just drops out of `selectedRows`. */
  readonly selectedIds = signal<ReadonlySet<TableRow['id']>>(new Set());
  readonly bulkBusy = signal(false);

  /** Stays mounted and is driven by `showModal()`/`close()`: an `@if` around the element
   *  unmounts it on close, and daisyUI animates the exit on the element that remains. */
  private readonly rowDetailDialog = viewChild<string, ElementRef<HTMLDialogElement>>('rowDetailDialog', { read: ElementRef });

  /** The `detail` row action's dialog: its title and the lines that had a value. */
  readonly rowDetail = signal<{
    titleKey: string;
    lines: { labelKey: string; text: string; href?: string }[];
  } | null>(null);

  readonly page = signal(1);
  readonly total = signal(0);
  readonly totalPages = computed(() => Math.max(1, Math.ceil(this.total() / this.pageSize())));

  /** Current value per filter `key`; an empty entry is omitted from the request. */
  readonly filterValues = signal<Record<string, string>>({});
  private loadedFixed: string | null = null;
  private searchDebounce: ReturnType<typeof setTimeout> | null = null;
  private loadSeq = 0;
  private refreshTimer: ReturnType<typeof setInterval> | null = null;
  private trailingRefresh: ReturnType<typeof setTimeout> | null = null;
  private lastRefreshAt = 0;
  /** Set when a trigger arrives while hidden, so becoming visible again doesn't just drop it. */
  private refreshPendingOnVisible = false;
  private readonly onVisible = () => {
    if (document.visibilityState !== 'visible' || !this.refreshPendingOnVisible) return;
    this.refreshPendingOnVisible = false;
    this.requestRefresh();
  };

  private readonly destroyRef = inject(DestroyRef);

  /** Below `sm` rows render as cards; the matchMedia query mirrors Tailwind's 640px breakpoint. */
  readonly phone = signal(false);
  readonly filtersOpen = signal(false);

  constructor() {
    const mq =
      typeof window.matchMedia === 'function' ? window.matchMedia('(max-width: 639.98px)') : null;
    if (mq) {
      this.phone.set(mq.matches);
      const onChange = (e: MediaQueryListEvent) => this.phone.set(e.matches);
      mq.addEventListener('change', onChange);
      this.destroyRef.onDestroy(() => mq.removeEventListener('change', onChange));
    }
    const sse = inject(SseService);
    sse.events.pipe(takeUntilDestroyed(this.destroyRef)).subscribe((event) => {
      if (this.refreshOn().includes(event.type)) this.requestRefresh();
    });
    // Events missed while away or offline are not replayed: `resume$` stands for them.
    inject(AppResumeService).resume$.pipe(takeUntilDestroyed(this.destroyRef)).subscribe(() => {
      if (this.refreshOn().length || this.rowPatches()) this.requestRefresh();
    });
    effect(() => {
      const fixed = JSON.stringify(this.fixedParams());
      const loaded = untracked(() => this.loadedFixed);
      if (loaded !== null && fixed !== loaded) untracked(() => void this.applyFilterChange());
    });
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', this.onVisible);
    }
    this.destroyRef.onDestroy(() => {
      if (this.searchDebounce) clearTimeout(this.searchDebounce);
      if (this.refreshTimer) clearInterval(this.refreshTimer);
      if (this.trailingRefresh) clearTimeout(this.trailingRefresh);
      if (typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', this.onVisible);
      }
    });
  }

  ngOnInit(): void {
    void this.loadRows();
    this.rowPatches()
      ?.pipe(takeUntilDestroyed(this.destroyRef))
      .subscribe((patch) => (patch ? this.patchRows(patch) : this.requestRefresh()));
    const declared = this.refreshMs();
    if (declared > 0) {
      this.refreshTimer = setInterval(
        () => this.requestRefresh(),
        Math.max(declared, TABLE_REFRESH_MIN_MS),
      );
    }
  }

  private patchRows(patch: readonly TableRow[]): void {
    const byId = new Map(patch.map((r) => [r.id, r]));
    this.rows.update((rows) => rows.map((r) => byId.get(r.id) ?? r));
  }

  /** The button: the user asked, so the reload shows itself. */
  async refreshNow(): Promise<void> {
    this.lastRefreshAt = Date.now();
    await this.loadRows();
  }

  /** All automatic triggers funnel here so a burst costs one fetch; the trailing timer keeps the last trigger, and nothing fires while the tab is hidden. */
  private requestRefresh(): void {
    if (typeof document !== 'undefined' && document.visibilityState !== 'visible') {
      this.refreshPendingOnVisible = true;
      return;
    }
    const waitMs = TABLE_REFRESH_MIN_MS - (Date.now() - this.lastRefreshAt);
    if (waitMs > 0) {
      if (!this.trailingRefresh) {
        this.trailingRefresh = setTimeout(() => {
          this.trailingRefresh = null;
          this.requestRefresh();
        }, waitMs);
      }
      return;
    }
    this.lastRefreshAt = Date.now();
    void this.loadRows({ silent: true });
  }

  /** `silent` keeps the spinner and the dimming off — an automatic reload must not make the
   *  table flicker under someone reading it. */
  async loadRows(opts?: { silent?: boolean }): Promise<void> {
    // Only the newest reload may write: a filtered scan can resolve after a later, narrower one.
    const seq = ++this.loadSeq;
    if (!opts?.silent) this.loading.set(true);
    this.listError.set('');
    try {
      const fixed = this.fixedParams();
      this.loadedFixed = JSON.stringify(fixed);
      let params = new HttpParams();
      for (const [key, value] of Object.entries({ ...fixed, ...this.filterValues() })) {
        if (value) params = params.set(key, value);
      }
      if (this.paged()) {
        params = params.set('page', this.page()).set('pageSize', this.pageSize());
        const res = await firstValueFrom(
          this.http.get<PagedResult<TableRow>>(this.listUrl(), { params }),
        );
        if (seq !== this.loadSeq) return;
        this.rows.set(this.applyDefaultSort(Array.isArray(res?.data) ? res.data : []));
        this.total.set(res?.total ?? 0);
      } else {
        const data = await firstValueFrom(this.http.get<TableRow[]>(this.listUrl(), { params }));
        if (seq !== this.loadSeq) return;
        this.rows.set(this.applyDefaultSort(Array.isArray(data) ? data : []));
      }
    } catch {
      if (seq === this.loadSeq) this.listError.set(this.translate.instant(this.loadErrorKey()));
    } finally {
      // The newest load clears the spinner whatever raised it; a superseded load is barred from clearing it.
      if (seq === this.loadSeq) this.loading.set(false);
    }
  }

  /** A `select` filter reloads immediately; a `search` box debounces so a fast typist
   *  doesn't fire one query per keystroke against the plugin's own (uncached) database. */
  onSearchInput(key: string, event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.filterValues.update((v) => ({ ...v, [key]: value }));
    if (this.searchDebounce) clearTimeout(this.searchDebounce);
    this.searchDebounce = setTimeout(() => void this.applyFilterChange(), SEARCH_DEBOUNCE_MS);
  }

  onSelectChange(key: string, event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.filterValues.update((v) => ({ ...v, [key]: value }));
    void this.applyFilterChange();
  }

  /** A key with no entry yet — no keystroke, no default selection — reads as ''. */
  filterValue(key: string): string {
    return (this.filterValues() as Record<string, string | undefined>)[key] ?? '';
  }

  private async applyFilterChange(): Promise<void> {
    // Disarms a still-pending debounce so an immediate caller (e.g. a select) can't double-fire it.
    if (this.searchDebounce) clearTimeout(this.searchDebounce);
    this.page.set(1);
    this.clearSelection();
    await this.loadRows();
  }

  async goToPage(page: number): Promise<void> {
    if (page < 1 || page > this.totalPages()) return;
    this.page.set(page);
    this.clearSelection();
    await this.loadRows();
  }

  /** `LocaleDatePipe` doesn't accept a boolean — no declared column is ever meant to be one. */
  cellDate(value: CellValue): string | number | null {
    return typeof value === 'boolean' ? null : (value ?? null);
  }

  cellBytes(value: CellValue): string {
    return typeof value === 'number' ? formatBytes(value) : String(value ?? '');
  }

  cellPercent(value: CellValue): string {
    return typeof value === 'number' ? `${Math.round(value)}%` : String(value ?? '');
  }

  cellSpeed(value: CellValue): string {
    return typeof value === 'number' ? formatSpeed(value) : String(value ?? '');
  }

  /** `*` catches values the column didn't name; an unknown tone falls back to `ghost`; null renders as text. */
  badgeClass(col: Pick<TableColumn, 'badges'>, value: CellValue): string | null {
    const tones = col.badges;
    if (!tones) return null;
    const tone = tones[String(value ?? '')] ?? tones['*'];
    if (!tone) return null;
    return BADGE_CLASSES[tone] ?? BADGE_CLASSES.ghost;
  }

  /** A cell's link handler, or undefined when the column declares none, the id is unknown, or
   *  this row cannot resolve it — the cell is then plain text, never a dead link. */
  cellLink(col: TableColumn, row: TableRow): (() => void) | undefined {
    return col.linkActionId ? this.resolveAction()(col.linkActionId, row) : undefined;
  }

  private detailLines(fields: readonly TableDetailField[], row: TableRow) {
    const lines: { labelKey: string; text: string; href?: string }[] = [];
    for (const field of fields) {
      const value = row[field.key];
      if (value === null || value === undefined || value === '') continue;
      if (field.kind === 'link') {
        const href = safeExternalUrl(value);
        if (href)
          lines.push({
            labelKey: field.labelKey,
            text: this.translate.instant(field.textKey),
            href,
          });
        continue;
      }
      const text = this.subValueText(field, value);
      // A plugin's row message is sometimes one of its own i18n keys, sometimes raw text from
      // whatever it talks to; a key resolves, anything else is shown as it came.
      const resolved = field.format
        ? text
        : (translatedServerMessage(text, this.translate) ?? text);
      lines.push({ labelKey: field.labelKey, text: resolved });
    }
    return lines;
  }

  closeRowDetail(): void {
    this.rowDetailDialog()?.nativeElement.close();
  }

  /** 0-100 fill for a badge with `progressField`, else null: a missing number is not 0%, and 100 has nothing left to report. */
  cellProgress(col: TableColumn, row: TableRow): number | null {
    if (!col.progressField) return null;
    const value = row[col.progressField];
    if (typeof value !== 'number') return null;
    const percent = Math.round(value);
    return percent >= 100 ? null : percent;
  }

  /** The row's raw detail text for this column, or null when there is none — `app-error-badge`
   *  resolves and trims it itself, this only decides whether the cell becomes a button. */
  detailValue(col: Pick<TableColumn, 'detailField'>, row: TableRow): string | null {
    if (!col.detailField) return null;
    const raw = String(row[col.detailField] ?? '').trim();
    return raw || null;
  }

  /** Sub-values render as their own badge or text, reusing the column rules one level down. */
  subValueText(sub: TableSubValue, value: CellValue): string {
    switch (sub.format) {
      case 'date':
        return this.localeDate.transform(this.cellDate(value));
      case 'bytes':
        return this.cellBytes(value);
      case 'percent':
        return this.cellPercent(value);
      case 'speed':
        return this.cellSpeed(value);
      default:
        return this.cellLabel(sub, value);
    }
  }

  /** A formatted value, a badge and a declared `nowrap` are all atomic — none should wrap.
   *  A truncated cell clips instead, so it must not claim the row's whole width. */
  cellNowrap(col: TableColumn): boolean {
    if (col.truncate) return false;
    return col.nowrap === true || col.format !== undefined || col.badges !== undefined;
  }

  /** An undeclared value renders as itself rather than as a missing translate key. */
  cellLabel(col: Pick<TableColumn, 'labelKeys'>, value: CellValue): string {
    const raw = String(value ?? '');
    const key = col.labelKeys?.[raw];
    return key ? this.translate.instant(key) : raw;
  }

  private applyDefaultSort(rows: TableRow[]): TableRow[] {
    const key = this.defaultSortKey();
    if (!key) return rows;
    return [...rows].sort((a, b) => {
      const av = a[key];
      const bv = b[key];
      if (av == null) return bv == null ? 0 : -1;
      if (bv == null) return 1;
      if (typeof av === 'number' && typeof bv === 'number') return av - bv;
      return String(av).localeCompare(String(bv));
    });
  }

  /** A declared `visibleWhen` read off the row. Absent means "always"; a clause naming a field
   *  the row does not carry hides the action, since an unreadable condition is not a met one. */
  private rowAllows(condition: TableRowCondition | undefined, row: TableRow): boolean {
    if (!condition) return true;
    if (!(condition.key in row)) return false;
    const value = row[condition.key];
    return value != null && condition.in.includes(value);
  }

  /** A `proxy` path may carry `:id` — the row's own, never the declared pattern. */
  private rowPath(path: string, row: TableRow): string {
    return path.replace(':id', encodeURIComponent(String(row.id)));
  }

  visibleActions(row: TableRow): RowActionItem[] {
    return this.actionItems(this.rowActions(), row);
  }

  /** Drops any `action`-kind entry whose actionId the host doesn't recognise, and a submenu left empty. */
  private actionItems(actions: readonly RowAction[], row: TableRow): RowActionItem[] {
    const result: RowActionItem[] = [];
    for (const action of actions) {
      if (!this.rowAllows(action.visibleWhen, row)) continue;
      if (action.kind === 'submenu') {
        const children = this.actionItems(action.children, row);
        if (children.length) result.push({ action, run: () => undefined, children });
      } else if (action.kind === 'releases') {
        const open = this.openReleases();
        if (!open) continue;
        const picker = {
          titleKey: action.titleKey,
          search: this.rowPath(action.search, row),
          grab: this.rowPath(action.grab, row),
        };
        result.push({ action, run: () => open(picker, () => void this.loadRows()) });
      } else if (action.kind === 'action') {
        const handler = this.resolveAction()(action.actionId, row);
        if (handler) result.push({ action, run: handler });
      } else if (action.kind === 'detail') {
        result.push({
          action,
          run: () => this.openRowDetail(action.titleKey ?? action.labelKey, action.fields, row),
        });
      } else if (action.kind === 'route') {
        result.push({
          action,
          run: () => {
            void this.router.navigateByUrl(action.path);
          },
        });
      } else {
        result.push({ action, run: () => this.runProxy(row, action) });
      }
    }
    return result;
  }

  readonly titleColumn = computed(
    () => this.columns().find((c) => c.linkActionId) ?? this.columns()[0],
  );
  readonly statusColumn = computed(() => {
    const title = this.titleColumn();
    return this.columns().find((c) => c.badges && c !== title);
  });
  private readonly metaColumns = computed(() =>
    this.columns().filter((c) => c !== this.titleColumn() && c !== this.statusColumn()),
  );

  /** The remaining columns as one `label value · label value` line; empty values are skipped. */
  metaLine(row: TableRow): string {
    const parts: string[] = [];
    for (const col of this.metaColumns()) {
      const value = row[col.key];
      if (value === null || value === undefined || value === '') continue;
      const { format } = col;
      const text =
        format === 'peers'
          ? `▲${value} ▼${row[col.leechersKey ?? ''] ?? 0}`
          : this.subValueText({ ...col, format }, value);
      parts.push(`${this.translate.instant(col.labelKey)} ${text}`);
    }
    return parts.join(' · ');
  }

  /** Row whose action menu is open, by row id. */
  readonly openMenuRow = signal<CellValue | null>(null);

  toggleRowMenu(row: TableRow): void {
    this.closeSubmenu();
    this.openMenuRow.update((open) => (open === row.id ? null : row.id));
  }

  /** The menu is a popover, not a dropdown, so it doesn't close itself on a pick. */
  runFromMenu(run: () => void | Promise<void>): void {
    this.closeSubmenu();
    this.openMenuRow.set(null);
    void run();
  }

  /** Touch and TV menus are a sheet, where a submenu replaces the list instead of flying out beside it. */
  readonly menuSheet = computed(() => this.tv.isTv() || this.device.isTouch());
  /** By label: the items are rebuilt on every check, so an object would never match twice. */
  readonly openSubmenu = signal<string | null>(null);
  readonly submenuAnchor = signal<HTMLElement | null>(null);

  toggleSubmenu(item: RowActionItem, anchor: HTMLElement): void {
    if (this.openSubmenu() === item.action.labelKey) return this.closeSubmenu();
    this.submenuAnchor.set(anchor);
    this.openSubmenu.set(item.action.labelKey);
  }

  sheetSubmenu(menu: RowActionItem[]): RowActionItem | undefined {
    const open = this.openSubmenu();
    return this.menuSheet() && open
      ? menu.find((i) => i.children && i.action.labelKey === open)
      : undefined;
  }

  closeSubmenu(): void {
    this.openSubmenu.set(null);
    this.submenuAnchor.set(null);
  }

  /** `detail` is the one action that only reads, so it stays on the row; everything that acts
   *  moves into the row menu, which keeps the Actions column from swallowing the table. */
  inlineActions(row: TableRow): RowActionItem[] {
    return this.visibleActions(row).filter((i) => i.action.kind === 'detail');
  }

  menuActions(row: TableRow): RowActionItem[] {
    return this.visibleActions(row).filter((i) => i.action.kind !== 'detail');
  }

  private openRowDetail(
    titleKey: string,
    fields: readonly TableDetailField[],
    row: TableRow,
  ): void {
    this.rowDetail.set({ titleKey, lines: this.detailLines(fields, row) });
    this.rowDetailDialog()?.nativeElement.showModal();
  }

  private async runProxy(
    row: TableRow,
    action: Extract<RowAction, { kind: 'proxy' }>,
  ): Promise<void> {
    // Keyed on the declared path, which is what the template's disabled check compares against.
    this.busy.set(`${row.id}:${action.path}`);
    try {
      const ran = await this.runHttpAction(
        action.method,
        this.rowPath(action.path, row),
        action.confirmKey,
        action.confirmToggle,
      );
      if (ran) await this.loadRows();
    } catch {
      // handled by the global error interceptor
    } finally {
      this.busy.set(null);
    }
  }

  /** Runs a `listActions[]` entry — same confirm+call contract as a row's `proxy` action, unscoped to a row. */
  async runListAction(action: ListAction): Promise<void> {
    this.listActionBusy.set(action.path);
    try {
      if (await this.runHttpAction(action.method, action.path, action.confirmKey))
        await this.loadRows();
    } catch {
      // handled by the global error interceptor
    } finally {
      this.listActionBusy.set(null);
    }
  }

  /** False without calling anything when the confirm is declined. `confirmToggle` rides as a query param, and is dropped without a `confirmKey` (no dialog to show it). */
  private async runHttpAction(
    method: 'POST' | 'DELETE',
    path: string,
    confirmKey?: string,
    toggle?: { labelKey: string; param: string; hintKey?: string },
  ): Promise<boolean> {
    let url = path;
    if (confirmKey && toggle) {
      const { ok, toggle: checked } = await this.confirmWithToggle(confirmKey, toggle);
      if (!ok) return false;
      url = `${path}${path.includes('?') ? '&' : '?'}${toggle.param}=${checked}`;
    } else if (confirmKey) {
      const ok = await this.confirmation.confirm({
        title: this.translate.instant('common.confirm'),
        message: this.translate.instant(confirmKey),
        variant: 'danger',
      });
      if (!ok) return false;
    }
    await firstValueFrom(method === 'POST' ? this.http.post(url, {}) : this.http.delete(url));
    return true;
  }

  /** The toggle's last confirmed answer is remembered per label, so a choice made once sticks. */
  private async confirmWithToggle(
    confirmKey: string,
    toggle: { labelKey: string; param: string; hintKey?: string },
  ): Promise<{ ok: boolean; toggle: boolean }> {
    const key = `confirmToggle.${toggle.labelKey}`;
    let stored: string | null = null;
    try {
      stored = localStorage.getItem(key);
    } catch {
      /* storage unavailable: dialog falls back to its default */
    }
    const result = await this.confirmation.confirmWithToggle({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant(confirmKey),
      variant: 'danger',
      toggleLabel: this.translate.instant(toggle.labelKey),
      ...(toggle.hintKey ? { toggleHint: this.translate.instant(toggle.hintKey) } : {}),
      ...(stored !== null ? { toggleDefault: stored === 'true' } : {}),
    });
    if (result.ok) {
      try {
        localStorage.setItem(key, String(result.toggle));
      } catch {
        /* not persisted; the action still runs */
      }
    }
    return result;
  }

  /** One confirmation per batch, mirroring `runHttpAction`; kept separate so a single row's request still fires in the same microtask. */
  private async confirmBatch(
    confirmKey?: string,
    toggle?: { labelKey: string; param: string; hintKey?: string },
  ): Promise<{ ok: boolean; toggleSuffix: string }> {
    if (!confirmKey) return { ok: true, toggleSuffix: '' };
    if (toggle) {
      const { ok, toggle: checked } = await this.confirmWithToggle(confirmKey, toggle);
      return { ok, toggleSuffix: ok ? `${toggle.param}=${checked}` : '' };
    }
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant(confirmKey),
      variant: 'danger',
    });
    return { ok, toggleSuffix: '' };
  }

  isSelected(id: TableRow['id']): boolean {
    return this.selectedIds().has(id);
  }

  toggleSelected(id: TableRow['id']): void {
    this.selectedIds.update((ids) => toggled(ids, id));
  }

  /** The header box: ticks or unticks the rows currently loaded, the one page of a paged list,
   *  or the one filtered response of an unpaged one. */
  toggleAllSelected(): void {
    const loaded = this.rows().map((r) => r.id);
    const all = this.allSelected();
    this.selectedIds.update((ids) => {
      const next = new Set(ids);
      for (const id of loaded) {
        if (all) next.delete(id);
        else next.add(id);
      }
      return next;
    });
  }

  clearSelection(): void {
    this.selectedIds.set(new Set());
  }

  readonly allSelected = computed(() => {
    const rows = this.rows();
    const ids = this.selectedIds();
    return rows.length > 0 && rows.every((r) => ids.has(r.id));
  });

  /** Selected ids narrowed to the rows actually on screen: a stale id from before a reload
   *  simply drops out here rather than being acted on or miscounted. */
  readonly selectedRows = computed(() => {
    const ids = this.selectedIds();
    return this.rows().filter((r) => ids.has(r.id));
  });

  /** No page declares a canonical "name" field on a `TableRow`; the first column is what the
   *  row already reads as to the person ticking it. */
  rowSelectLabel(row: TableRow): string {
    const col = this.columns()[0];
    return col ? this.cellLabel(col, row[col.key]) : String(row.id);
  }

  /** `proxy` actions only; one not allowed by every selected row's `visibleWhen` renders disabled, since absence would read as "not offered". */
  readonly batchActions = computed(() => {
    const rows = this.selectedRows();
    return this.rowActions()
      .filter((a): a is Extract<RowAction, { kind: 'proxy' }> => a.kind === 'proxy')
      .map((action) => ({
        action,
        enabled: rows.length > 0 && rows.every((r) => this.rowAllows(action.visibleWhen, r)),
      }));
  });

  /** Bulk writes report as one batch, so their failures must not each raise their own toast. */
  private silent(): { context: HttpContext } {
    return { context: new HttpContext().set(SKIP_ERROR_TOAST, true) };
  }

  /** Sequential on purpose: parallel writes against a plugin's database buy nothing and risk rate limiting.
   * Confirmation asked once per batch; the loop never stops early. */
  async runBatch(action: Extract<RowAction, { kind: 'proxy' }>): Promise<void> {
    const rows = this.selectedRows();
    if (rows.length === 0) return;
    const { ok, toggleSuffix } = await this.confirmBatch(action.confirmKey, action.confirmToggle);
    if (!ok) return;

    this.bulkBusy.set(true);
    let failed = 0;
    try {
      for (const row of rows) {
        const path = this.rowPath(action.path, row);
        const url = toggleSuffix ? `${path}${path.includes('?') ? '&' : '?'}${toggleSuffix}` : path;
        try {
          await firstValueFrom(
            action.method === 'POST'
              ? this.http.post(url, {}, this.silent())
              : this.http.delete(url, this.silent()),
          );
        } catch {
          failed++;
        }
      }
      await this.loadRows();
      if (failed === 0) {
        this.toast.success(this.translate.instant('bulk.done', { count: rows.length }));
        this.clearSelection();
      } else {
        this.toast.error(
          this.translate.instant('bulk.partial', { done: rows.length - failed, failed }),
        );
      }
    } finally {
      this.bulkBusy.set(false);
    }
  }
}
