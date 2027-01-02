import { Component, OnInit, computed, inject, signal, viewChild } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { CdkDrag, CdkDragHandle, CdkDropList } from '@angular/cdk/drag-drop';
import { LucideDynamicIcon } from '@lucide/angular';
import {
  Library,
  LibrariesApiService,
} from '../../../core/services/api/libraries-api.service';
import { MyLibrariesService } from '../../../core/services/my-libraries.service';
import { TvService } from '../../../core/services/tv.service';
import { formatBytes } from '../../../core/utils/format-bytes';
import { KIND_REGISTRY, MEDIA_KINDS } from '../../../core/media-kinds';
import { libraryColorVar, libraryIcon } from '../../../core/constants/library-appearance';
import { TranslatePluralPipe } from '../../../core/pipes/translate-plural.pipe';
import { DropListSettleDirective } from '../../../shared/directives/drop-list-settle.directive';
import { KeyboardReorderDirective, type ReorderEvent } from '../../../shared/directives/keyboard-reorder.directive';
import { LucideIconComponent } from '../../../shared/components/lucide-icon';
import { icons } from '../../../shared/icons';
import { OrphanScanModalComponent } from './library-detail/orphan-scan-modal/orphan-scan-modal';

@Component({
  selector: 'app-libraries-settings',
  imports: [
    RouterLink,
    FormsModule,
    TranslatePipe,
    TranslatePluralPipe,
    CdkDropList,
    DropListSettleDirective,
    KeyboardReorderDirective,
    CdkDrag,
    CdkDragHandle,
    LucideDynamicIcon,
    LucideIconComponent,
    OrphanScanModalComponent,
  ],
  templateUrl: './libraries.html',
})
export class LibrariesSettingsComponent implements OnInit {
  private readonly api = inject(LibrariesApiService);
  private readonly translate = inject(TranslateService);
  private readonly myLibraries = inject(MyLibrariesService);
  readonly tv = inject(TvService);

  protected readonly icons = icons;
  protected readonly formatBytes = formatBytes;
  protected readonly libraryIcon = libraryIcon;
  protected readonly libraryColor = (lib: Library) => libraryColorVar(lib.color);

  readonly kinds = MEDIA_KINDS;
  readonly registry = KIND_REGISTRY;
  readonly libraries = signal<Library[]>([]);
  readonly loading = signal(true);
  readonly busy = signal(false);
  readonly listError = signal('');
  readonly query = signal('');

  private readonly scanModal = viewChild(OrphanScanModalComponent);

  readonly shown = computed(() => {
    const q = this.query().trim().toLowerCase();
    if (!q) return this.libraries();
    return this.libraries().filter(
      (l) => l.name.toLowerCase().includes(q) || l.folders.some((f) => f.path.toLowerCase().includes(q)),
    );
  });

  /** One entry per volume: folders on one disk report the same free and total space. */
  readonly volumes = computed(() => {
    const seen = new Map<string, { free: number; total: number }>();
    for (const f of this.libraries().flatMap((l) => l.folders)) {
      if (f.disk.accessible) seen.set(`${f.disk.freeSpace}/${f.disk.totalSpace}`, { free: f.disk.freeSpace, total: f.disk.totalSpace });
    }
    return [...seen.values()];
  });

  ngOnInit() {
    void this.reload();
  }

  async reload() {
    this.listError.set('');
    try {
      this.libraries.set(await this.api.list());
    } catch {
      this.listError.set(this.translate.instant('settings.libraries.load_error'));
    } finally {
      this.loading.set(false);
    }
  }

  mediaCount(lib: Library) {
    return lib.folders.reduce((n, f) => n + f.mediaCount, 0);
  }

  size(lib: Library) {
    return lib.folders.reduce((n, f) => n + f.size, 0);
  }

  usedPercent(v: { free: number; total: number }) {
    return v.total > 0 ? Math.round(((v.total - v.free) / v.total) * 100) : 0;
  }

  scan(lib: Library) {
    void this.scanModal()?.open(lib.id);
  }

  drop(event: ReorderEvent) {
    return this.reorder(event.previousIndex, event.currentIndex);
  }

  async reorder(from: number, to: number) {
    const list = [...this.libraries()];
    if (from === to || to < 0 || to >= list.length) return;
    const [moved] = list.splice(from, 1);
    list.splice(to, 0, moved);
    // Optimistic: the dropped row must not snap back while the request runs.
    this.libraries.set(list);
    this.busy.set(true);
    try {
      await this.api.update(moved.id, { position: to });
      void this.myLibraries.refresh();
    } catch {
      // The error interceptor reports it; the reload restores the server order.
    } finally {
      await this.reload();
      this.busy.set(false);
    }
  }
}
