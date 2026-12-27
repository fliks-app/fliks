import {
  Component,
  ElementRef,
  inject,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import {
  AddItemResult,
  AddToPlaylistBody,
  Playlist,
  PlaylistsApiService,
} from '../../../core/services/api/playlists-api.service';
import { ToastService } from '../../../core/services/toast.service';
import { AutoDownloadService } from '../../../core/services/auto-download.service';
import { ModalHeaderComponent } from '../modal-header';
import { ModalComponent } from '../modal';

/** Dialog to add media to a playlist or create one, mounted once in the layout and opened via {@link AddToPlaylistService}; viewer-only playlists are filtered out. */
@Component({
  selector: 'app-add-to-playlist-modal',
  imports: [
    ModalComponent,
    FormsModule,
    TranslatePipe,
    ModalHeaderComponent, LucideDynamicIcon,
  ],
  templateUrl: './add-to-playlist-modal.component.html',
})
export class AddToPlaylistModalComponent {
  protected readonly icons = icons;

  private readonly api = inject(PlaylistsApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly autoDownload = inject(AutoDownloadService);

  private readonly dialogEl = viewChild<string, ElementRef<HTMLDialogElement>>('dialog', { read: ElementRef });

  readonly added = output<void>();

  readonly target = signal<AddToPlaylistBody | null>(null);
  readonly playlists = signal<Playlist[]>([]);
  readonly loading = signal(false);
  readonly busyId = signal<number | null>(null);
  readonly creating = signal(false);
  readonly newName = signal('');

  async open(target: AddToPlaylistBody): Promise<void> {
    this.target.set(target);
    this.newName.set('');
    this.playlists.set([]);
    this.dialogEl()?.nativeElement.showModal();
    this.loading.set(true);
    try {
      // Only playlists the user can actually add to (viewers can't).
      const all = await this.api.list({ force: true });
      // The queue has its own entry, "Add to queue".
      this.playlists.set(all.filter((p) => p.role !== 'viewer' && !p.queue));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.loading.set(false);
    }
  }

  close() {
    this.dialogEl()?.nativeElement.close();
  }

  async addTo(playlist: Playlist): Promise<void> {
    const target = this.target();
    if (!target || this.busyId() !== null) return;
    this.busyId.set(playlist.id);
    try {
      const result = await this.api.addItem(playlist.id, target);
      this.report(result, 'playlists.added_toast');
      this.added.emit();
      this.close();
      // Fetch the new item straight away when the target playlist auto-downloads.
      if (result.added && this.autoDownload.isAutoDownload(playlist.id)) {
        void this.autoDownload.reconcile('add');
      }
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busyId.set(null);
    }
  }

  private report({ added, playable }: AddItemResult, done: string): void {
    if (added) this.toast.success(this.translate.instant(done));
    else this.toast.info(this.translate.instant(playable === 0 ? 'queue.nothing' : 'playlists.already_toast'));
  }

  async createAndAdd(): Promise<void> {
    const target = this.target();
    const name = this.newName().trim();
    if (!target || !name || this.creating()) return;
    this.creating.set(true);
    try {
      const created = await this.api.create({ name });
      this.report(await this.api.addItem(created.id, target), 'playlists.created_and_added_toast');
      this.added.emit();
      this.close();
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.creating.set(false);
    }
  }
}
