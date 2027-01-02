import {
  Component,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { FolderPickerService } from '../../../../core/services/folder-picker.service';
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
  imports: [FormsModule, TranslatePipe, TranslatePluralPipe, LucideDynamicIcon, OrphanScanPanelComponent],
  templateUrl: './library-wizard-media.html',
})
export class LibraryWizardMediaComponent {
  protected readonly icons = icons;
  private readonly folderPicker = inject(FolderPickerService);
  readonly state = inject(LibraryDetailState);

  readonly scanPanel = viewChild<OrphanScanPanelComponent>('panel');

  private readonly scannedPaths = signal<string[]>([]);

  /** A scan only counts for the folders it ran on: editing one invalidates it. */
  readonly scanned = computed(() => {
    const paths = this.state.paths();
    return paths.length > 0 && paths.join('\n') === this.scannedPaths().join('\n');
  });

  /** One row per folder: what the user must know about it before creating the library. */
  readonly rows = computed(() => {
    const paths = this.state.formPaths().map((p) => p.trim());
    const first = paths.findIndex(Boolean);
    const errors = this.scanPanel()?.scanErrors() ?? [];
    return paths.map((path, i) => ({
      isDefault: i === Math.max(first, 0) && paths.length > 1,
      overlaps: !!path && paths.some((p, j) => j < i && !!p && overlap(p, path)),
      files:
        this.scanned() && path && !errors.some((e) => e.root === path)
          ? (this.scanPanel()?.filesIn(path) ?? 0)
          : null,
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

  async browse(index: number) {
    const picked = await this.folderPicker.open(this.state.formPaths()[index].trim());
    if (picked) this.set(index, picked);
  }

  async scan() {
    if (!this.canScan()) return;
    const paths = this.state.paths();
    this.scannedPaths.set([]);
    await this.scanPanel()?.scanPaths(
      paths,
      this.state.mediaTypes() as MediaType[],
      this.state.formProviderOrder(),
    );
    this.scannedPaths.set(paths);
  }

  /** Import every detected media into the library once it exists. */
  async importAll(libraryId: number): Promise<number> {
    return (await this.scanPanel()?.importAll(libraryId, this.state.folderIds)) ?? 0;
  }
}
