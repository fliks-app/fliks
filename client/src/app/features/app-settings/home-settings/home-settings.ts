import {
  Component,
  computed,
  inject,
  signal,
  OnInit,
} from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { FormsModule } from '@angular/forms';
import {
  CdkDropList,
  CdkDrag,
  CdkDragHandle,
  CdkDragPlaceholder,
  CdkDragDrop,
  moveItemInArray,
} from '@angular/cdk/drag-drop';
import { DropListSettleDirective } from '../../../shared/directives/drop-list-settle.directive';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import {
  HomeSettingsService,
  ResolvedHomeSection,
  RecentlyAddedMode,
} from '../../../core/services/home-settings.service';
import {
  LibrariesApiService,
  LibrarySummary,
} from '../../../core/services/api/libraries-api.service';
import { KIND_REGISTRY } from '../../../core/media-kinds';
import { libraryColorVar, libraryIcon } from '../../../core/constants/library-appearance';
import { LucideIconComponent } from '../../../shared/components/lucide-icon';
import { LibraryPrefsService } from '../../../core/services/library-prefs.service';
import { TvService } from '../../../core/services/tv.service';
import { AuthService } from '../../../core/services/auth.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { DisplaySettingsService } from '../../../core/services/display-settings.service';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';

@Component({
  selector: 'app-home-settings',
  imports: [
    TranslatePipe,
    FormsModule,
    CdkDropList,
    DropListSettleDirective,
    CdkDrag,
    CdkDragHandle,
    CdkDragPlaceholder,
    SelectFieldComponent,
    ToggleFieldComponent, LucideDynamicIcon,
    LucideIconComponent,
  ],
  templateUrl: './home-settings.html',
})
export class HomeSettingsPageComponent implements OnInit {
  protected readonly icons = icons;

  private readonly home = inject(HomeSettingsService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly libraryPrefs = inject(LibraryPrefsService);
  private readonly displaySettings = inject(DisplaySettingsService);
  private readonly auth = inject(AuthService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);
  readonly tv = inject(TvService);

  /** The rendered, reorderable rows — the working copy persisted on change. */
  readonly rows = signal<ResolvedHomeSection[]>([]);
  readonly mode = signal<RecentlyAddedMode>('media');
  readonly onlyMyRequests = signal(false);

  /** Cached so reset/rebuild can re-resolve without refetching libraries. */
  private libs: LibrarySummary[] = [];

  /** Every accessible library in the user's order, each flagged hidden. */
  readonly libraryRows = signal<LibraryRow[]>([]);
  readonly visibleLibraries = computed(() => this.libraryRows().filter((l) => !l.hidden));
  readonly hiddenLibraries = computed(() => this.libraryRows().filter((l) => l.hidden));
  protected readonly libraryIcon = libraryIcon;
  protected readonly libraryColor = (lib: LibrarySummary) => libraryColorVar(lib.color);
  protected readonly kindRegistry = KIND_REGISTRY;

  private readonly BUILTIN_LABELS: Record<string, string> = {
    'hero-carousel': 'home_settings.section.hero_carousel',
    'watch-parties': 'home_settings.section.watch_parties',
    'received-recommendations': 'home_settings.section.received_recommendations',
    libraries: 'home_settings.section.libraries',
    'continue-watching': 'home_settings.section.continue_watching',
    queue: 'home_settings.section.queue',
    'recently-played': 'home_settings.section.recently_played',
    recommendations: 'home_settings.section.recommendations',
    likes: 'home_settings.section.likes',
    'recently-added': 'home_settings.section.recently_added',
    playlists: 'home_settings.section.playlists',
    'coming-soon': 'home_settings.section.coming_soon',
    'requests-recent': 'home_settings.section.requests_recent',
  };

  async ngOnInit() {
    this.mode.set(this.home.settings().recentlyAddedMode);
    this.onlyMyRequests.set(this.displaySettings.get().onlyMyRequests);
    try {
      this.libs = await this.librariesApi.listMine();
    } catch {
      /* error handled by global interceptor */
    }
    this.rebuild();
    this.libraryRows.set(this.libraryPrefs.ordered(this.libs));
  }

  private get requestsAllowed(): boolean {
    return this.auth.hasPermission('requests.create') || this.auth.hasPermission('requests.manage');
  }

  /** Re-derive the rendered rows from the persisted settings + current libs. */
  private rebuild() {
    this.rows.set(this.home.resolve(this.libs, { requests: this.requestsAllowed }));
  }

  /** Reset zone order + visibility to defaults, after confirmation. */
  async reset() {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('home_settings.reset_confirm_title'),
      message: this.translate.instant('home_settings.reset_confirm'),
      confirmLabel: this.translate.instant('home_settings.reset'),
      variant: 'danger',
    });
    if (!confirmed) return;
    this.home.resetLayout();
    this.rebuild();
  }

  /** Translation key for a built-in zone's label. */
  builtinLabel(section: ResolvedHomeSection): string {
    return this.BUILTIN_LABELS[section.type] ?? section.type;
  }

  private persist() {
    this.home.setOrder(this.rows().map((r) => ({ key: r.key, visible: r.visible })));
  }

  drop(event: CdkDragDrop<ResolvedHomeSection[]>) {
    const next = [...this.rows()];
    moveItemInArray(next, event.previousIndex, event.currentIndex);
    this.rows.set(next);
    this.persist();
  }

  /** Reorder via the arrow buttons (TV remote / keyboard path). */
  move(index: number, delta: number) {
    const next = [...this.rows()];
    const target = index + delta;
    if (target < 0 || target >= next.length) return;
    [next[index], next[target]] = [next[target], next[index]];
    this.rows.set(next);
    this.persist();
  }

  setVisible(index: number, visible: boolean) {
    const next = [...this.rows()];
    next[index] = { ...next[index], visible };
    this.rows.set(next);
    this.persist();
  }

  /** Reorders the visible libraries; hidden ones keep their place after them. */
  dropLibrary(event: CdkDragDrop<unknown[]>) {
    const visible = [...this.visibleLibraries()];
    moveItemInArray(visible, event.previousIndex, event.currentIndex);
    this.saveLibraries([...visible, ...this.hiddenLibraries()]);
  }

  /** Reorder via arrows (TV remote / keyboard path). */
  moveLibrary(index: number, delta: number) {
    const target = index + delta;
    if (target < 0 || target >= this.visibleLibraries().length) return;
    this.dropLibrary({ previousIndex: index, currentIndex: target } as CdkDragDrop<unknown[]>);
  }

  setLibraryHidden(id: number, hidden: boolean) {
    this.saveLibraries(this.libraryRows().map((l) => (l.id === id ? { ...l, hidden } : l)));
  }

  private async saveLibraries(rows: LibraryRow[]) {
    this.libraryRows.set(rows);
    try {
      await this.libraryPrefs.save(
        rows.map((r) => r.id),
        rows.filter((r) => r.hidden).map((r) => r.id),
      );
    } catch {
      // Error toast comes from the global interceptor; show what the server kept.
      this.libraryRows.set(this.libraryPrefs.ordered(this.libs));
    }
  }

  onModeChange(mode: RecentlyAddedMode) {
    this.mode.set(mode);
    this.home.setMode(mode);
  }

  onOnlyMyRequestsChange(value: boolean) {
    this.onlyMyRequests.set(value);
    this.displaySettings.save({ onlyMyRequests: value });
  }
}

type LibraryRow = LibrarySummary & { hidden: boolean };
