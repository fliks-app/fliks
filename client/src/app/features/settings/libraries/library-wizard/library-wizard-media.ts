import {
  Component,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { CdkDrag, CdkDragHandle, CdkDropList, moveItemInArray } from '@angular/cdk/drag-drop';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { DropListSettleDirective } from '../../../../shared/directives/drop-list-settle.directive';
import { KeyboardReorderDirective } from '../../../../shared/directives/keyboard-reorder.directive';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { FolderPickerService } from '../../../../core/services/folder-picker.service';
import { TvService } from '../../../../core/services/tv.service';
import { MediaType } from '../../../../core/enums/media-type.enum';
import { LibraryDetailState } from '../library-detail/library-detail.state';
import { OrphanScanPanelComponent } from '../library-detail/orphan-scan-panel/orphan-scan-panel';

/** Whether one folder is the other or sits inside it; the server has the last word. */
function overlap(a: string, b: string): boolean {
  const [x, y] = [a, b].map((p) => `${p.replace(/[\\/]+/g, '/').replace(/\/$/, '')}/`);
  return x.startsWith(y) || y.startsWith(x);
}

@Component({
  selector: 'app-library-wizard-media',
  imports: [
    FormsModule, TranslatePipe, TranslatePluralPipe, LucideDynamicIcon, OrphanScanPanelComponent,
    CdkDropList, CdkDrag, CdkDragHandle, DropListSettleDirective, KeyboardReorderDirective,
  ],
  templateUrl: './library-wizard-media.html',
})
export class LibraryWizardMediaComponent {
  protected readonly icons = icons;
  private readonly folderPicker = inject(FolderPickerService);
  readonly state = inject(LibraryDetailState);
  readonly tv = inject(TvService);

  readonly scanPanel = viewChild<OrphanScanPanelComponent>('panel');

  private readonly scannedPaths = signal<string[]>([]);

  /** A scan only counts for the folders it ran on, in any order: editing one invalidates it. */
  readonly scanned = computed(() => {
    const paths = this.state.paths();
    return paths.length > 0 && [...paths].sort().join('\n') === [...this.scannedPaths()].sort().join('\n');
  });

  /** One row per folder: what the user must know about it before creating the library. */
  readonly rows = computed(() => {
    const paths = this.state.formPaths().map((p) => p.trim());
    const panel = this.scanned() ? this.scanPanel() : undefined;
    return paths.map((path, i) => ({
      overlaps: !!path && paths.some((p, j) => j < i && !!p && overlap(p, path)),
      error: panel?.scanErrors().find((e) => e.root === path)?.message,
      incomplete: !!panel?.incompleteRoots().includes(path),
      files: panel && path ? panel.filesIn(path) : null,
    }));
  });

  readonly canScan = computed(
    () =>
      this.state.paths().length > 0 &&
      !this.rows().some((r) => r.overlaps) &&
      !this.scanPanel()?.scanning(),
  );

  add() {
    this.state.formPaths.update((list) => [...list, '']);
  }

  set(index: number, path: string) {
    this.state.formPaths.update((list) => list.map((p, i) => (i === index ? path : p)));
  }

  remove(index: number) {
    this.state.formPaths.update((list) => list.filter((_, i) => i !== index));
  }

  move(from: number, to: number) {
    this.state.formPaths.update((list) => {
      const next = [...list];
      moveItemInArray(next, from, to);
      return next;
    });
  }

  async browse(index: number) {
    const picked = await this.folderPicker.open(this.state.formPaths()[index].trim());
    if (picked) this.set(index, picked);
  }

  async scan() {
    if (!this.canScan()) return;
    const paths = this.state.paths();
    this.scannedPaths.set([]);
    const current = await this.scanPanel()?.scanPaths(
      paths,
      this.state.mediaTypes() as MediaType[],
      this.state.formProviderOrder(),
    );
    if (current) this.scannedPaths.set(paths);
  }

  /** Import every detected media into the library once it exists. */
  async importAll(libraryId: number): Promise<number> {
    return (await this.scanPanel()?.importAll(libraryId, this.state.folderIds)) ?? 0;
  }
}
