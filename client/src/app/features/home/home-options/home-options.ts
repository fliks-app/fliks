import { Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import {
  CdkDropList,
  CdkDrag,
  CdkDragHandle,
  CdkDragPlaceholder,
  moveItemInArray,
} from '@angular/cdk/drag-drop';
import { DropListSettleDirective } from '../../../shared/directives/drop-list-settle.directive';
import { KeyboardReorderDirective, type ReorderEvent } from '../../../shared/directives/keyboard-reorder.directive';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import {
  HomeSettingsService,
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
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { TvService } from '../../../core/services/tv.service';
import { DisplaySettingsService } from '../../../core/services/display-settings.service';
import { ModalComponent } from '../../../shared/components/modal';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';

/** What the home shows besides its zones, opened from its editor and from the rail. */
@Component({
  selector: 'app-home-options',
  imports: [
    TranslatePipe,
    ModalComponent,
    ModalHeaderComponent,
    CdkDropList,
    DropListSettleDirective,
    KeyboardReorderDirective,
    CdkDrag,
    CdkDragHandle,
    CdkDragPlaceholder,
    SelectFieldComponent,
    ToggleFieldComponent, LucideDynamicIcon,
    LucideIconComponent,
  ],
  templateUrl: './home-options.html',
})
export class HomeOptionsComponent {
  protected readonly icons = icons;

  protected readonly home = inject(HomeSettingsService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly libraryPrefs = inject(LibraryPrefsService);
  private readonly displaySettings = inject(DisplaySettingsService);
  readonly tv = inject(TvService);
  private readonly serverVersion = inject(ServerVersionService);
  protected readonly canSync = computed(() => this.serverVersion.supports(SERVER_SINCE.homeLayout));

  protected readonly onlyMyRequests = computed(() => this.displaySettings.settings().onlyMyRequests);

  private libs: LibrarySummary[] = [];

  /** Every accessible library in the user's order, each flagged hidden. */
  readonly libraryRows = signal<LibraryRow[]>([]);
  readonly visibleLibraries = computed(() => this.libraryRows().filter((l) => !l.hidden));
  readonly hiddenLibraries = computed(() => this.libraryRows().filter((l) => l.hidden));
  protected readonly libraryIcon = libraryIcon;
  protected readonly libraryColor = (lib: LibrarySummary) => libraryColorVar(lib.color);
  protected readonly kindRegistry = KIND_REGISTRY;

  private readonly loadOnOpen = effect(() => {
    if (!this.home.optionsOpen()) return;
    untracked(() => {
      this.home.refresh();
      void this.load();
    });
  });

  private async load() {
    try {
      this.libs = await this.librariesApi.listMine();
    } catch {
      /* error handled by global interceptor */
    }
    this.libraryRows.set(this.libraryPrefs.ordered(this.libs));
  }

  /** Reorders the visible libraries; hidden ones keep their place after them. */
  dropLibrary(event: ReorderEvent) {
    const visible = [...this.visibleLibraries()];
    moveItemInArray(visible, event.previousIndex, event.currentIndex);
    this.saveLibraries([...visible, ...this.hiddenLibraries()]);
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

  setMode(mode: string) {
    this.home.setMode(mode as RecentlyAddedMode);
  }

  setOnlyMyRequests(onlyMyRequests: boolean) {
    this.displaySettings.save({ onlyMyRequests });
  }
}

type LibraryRow = LibrarySummary & { hidden: boolean };
