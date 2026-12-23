import {
  Component,
  signal,
  computed,
  output,
  inject,
  ViewChild,
  ElementRef,
} from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { TranslatePipe } from '@ngx-translate/core';
import {
  StreamingApiService,
  DownloadQuality,
} from '../../../core/services/api/streaming-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { desktopDownloaderOrNull } from '../../../core/plugins/desktop-downloader.bridge';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { DownloadSettingsService } from '../../../core/services/download-settings.service';
import { DownloadNotificationService } from '../../../core/services/download-notification.service';
import { pickRung } from '../../../core/services/download-manager.service';
import { formatBytes } from '../../utils/download-format';
import { ModalComponent } from '../modal';
import { NetworkService } from '../../../core/services/network.service';

@Component({
  selector: 'app-download-quality-modal',
  imports: [ModalComponent, TranslatePipe, LucideDynamicIcon],
  templateUrl: './download-quality-modal.html',
})
export class DownloadQualityModalComponent {
  protected readonly icons = icons;

  private readonly streamingApi = inject(StreamingApiService);
  private readonly auth = inject(AuthService);
  private readonly settings = inject(DownloadSettingsService);
  private readonly device = inject(DownloadNotificationService);

  protected readonly formatBytes = formatBytes;
  protected readonly network = inject(NetworkService);

  /** Original-file download is a browser save-to-disk — hidden on native,
   *  which uses the ExoPlayer/AVAsset offline pipeline instead. */
  readonly isNative = Capacitor.isNativePlatform();
  /** Desktop (Electron) offers the same quality rungs; the original-file option
   *  routes through the shell's download-to-disk path rather than a browser save. */
  readonly isDesktop = !!desktopDownloaderOrNull();

  @ViewChild('dialog', { read: ElementRef }) dialogRef!: ElementRef<HTMLDialogElement>;

  readonly qualities = signal<DownloadQuality[]>([]);
  private readonly freeBytes = signal<number | null>(null);
  /** Each rung with what it needs and what the device has left after it; null where either is unknown. */
  protected readonly rows = computed(() =>
    this.qualities().map((q) => {
      const bytes = q.estimatedSize ? q.estimatedSize * this.batchCount() : null;
      const free = this.freeBytes();
      return { ...q, bytes, left: bytes !== null && free !== null ? free - bytes : null };
    }),
  );
  /** Offered rung closest to the user's default; highlighted, not started. */
  readonly preselected = computed(() => {
    const key = this.settings.defaultQuality();
    return key ? (pickRung(this.qualities(), key)?.key ?? null) : null;
  });
  readonly loading = signal(false);
  readonly downloading = signal(false);
  readonly downloadProgress = signal(0);

  readonly download = output<{ mediaFileId: number; quality: string; unwatchedOnly: boolean }>();
  readonly remove = output<void>();

  private mediaFileId = 0;

  /** Quality of the download already on the device; null for a fresh download. */
  readonly current = signal<string | null>(null);

  /** Batch mode (season or show): the episode counts the size and checkbox speak of; null for a single file. */
  readonly batch = signal<{ all: number; unwatched: number } | null>(null);
  readonly unwatchedOnly = signal(true);
  readonly batchCount = computed(() => {
    const b = this.batch();
    return b ? (this.unwatchedOnly() ? b.unwatched : b.all) : 1;
  });

  /** `mediaFileId` is the first episode's file, whose estimates stand for all of them. */
  openBatch(mediaFileId: number, counts: { all: number; unwatched: number }) {
    this.batch.set(counts);
    this.current.set(null);
    this.unwatchedOnly.set(true);
    return this.show(mediaFileId);
  }

  open(mediaFileId: number, current: string | null = null) {
    this.batch.set(null);
    this.current.set(current);
    return this.show(mediaFileId);
  }

  private async show(mediaFileId: number) {
    this.mediaFileId = mediaFileId;
    this.qualities.set([]);
    void this.device.getFreeSpace().then((s) => this.freeBytes.set(s?.freeBytes ?? null));
    this.downloading.set(false);
    this.downloadProgress.set(0);
    this.dialogRef.nativeElement.showModal();
    // The list is the server's: nothing to pick from without it.
    if (!this.network.isOnline()) return;
    this.loading.set(true);
    try {
      const q = await this.streamingApi.getDownloadQualities(mediaFileId);
      this.qualities.set(q);
    } finally {
      this.loading.set(false);
    }
  }

  removeDownload() {
    this.remove.emit();
    this.close();
  }

  selectQuality(quality: string) {
    if (quality === this.current()) return this.close();
    this.download.emit({ mediaFileId: this.mediaFileId, quality, unwatchedOnly: this.unwatchedOnly() });
    this.close();
  }

  /** Stream the untouched source file to the downloads; mint a long-lived stream token since a 1h access token would expire on a resumed range request. */
  async downloadOriginal() {
    // Desktop: route the original through the Electron download-to-disk path
    // (the browser <a> save doesn't reliably attach in the Electron shell).
    if (this.isDesktop) {
      this.selectQuality('original');
      return;
    }
    try {
      await this.auth.mintDownloadToken(this.mediaFileId);
    } catch {
      return; // the refusal is toasted by the HTTP interceptor
    }
    await this.auth.ensureStreamToken(this.mediaFileId);
    const url = this.streamingApi.getOriginalDownloadUrl(this.mediaFileId);
    const a = document.createElement('a');
    a.href = url;
    a.rel = 'noopener';
    document.body.appendChild(a);
    a.click();
    a.remove();
    this.close();
  }

  close() {
    this.dialogRef.nativeElement.close();
  }
}
