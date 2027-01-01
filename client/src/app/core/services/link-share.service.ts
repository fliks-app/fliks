import { Injectable, inject, signal } from '@angular/core';
import { Share } from '@capacitor/share';
import { TranslateService } from '@ngx-translate/core';
import { ToastService } from './toast.service';

/** Closing the sheet rejects with an AbortError on the web and "Share canceled" on Android and iOS. */
const isShareDismissal = (e: unknown): boolean =>
  (e as DOMException)?.name === 'AbortError' || (e as Error)?.message === 'Share canceled';

/** Hands a link to the OS share sheet where there is one, else to the clipboard. */
@Injectable({ providedIn: 'root' })
export class LinkShareService {
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  /** True where the OS share sheet exists (native shells, browsers with navigator.share). */
  readonly hasSheet = signal(false);
  /** False on plain HTTP: there is no clipboard there. */
  readonly canCopy = !!navigator.clipboard;

  constructor() {
    void Share.canShare().then((r) => this.hasSheet.set(r.value), () => undefined);
  }

  async send(url: string, title: string): Promise<void> {
    if (this.hasSheet()) {
      try {
        await Share.share({ title, url });
        return;
      } catch (e) {
        if (isShareDismissal(e)) return;
      }
    }
    await this.copy(url);
  }

  async copy(url: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(url);
      this.toast.success(this.translate.instant('share.copied'));
    } catch {
      this.toast.error(this.translate.instant('share.copy_failed'));
    }
  }
}
