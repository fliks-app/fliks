import { Component, DestroyRef, OnInit, computed, inject, signal } from '@angular/core';
import { DatePipe, DecimalPipe } from '@angular/common';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { FULL_ACCESS } from '../../../core/permissions';
import { ImageLinksStatus, SettingsApiService } from '../../../core/services/api/settings-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';

type Action = 'end' | 'rotate' | 'reset';

/** Settings > General "Image links": keyless image traffic, the grace, the image key and the audiobook app ids. */
@Component({
  selector: 'app-image-links-card',
  imports: [TranslatePipe, DatePipe, DecimalPipe],
  templateUrl: './image-links-card.html',
})
export class ImageLinksCardComponent implements OnInit {
  private readonly api = inject(SettingsApiService);
  private readonly auth = inject(AuthService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);
  private readonly destroyed = inject(DestroyRef);

  /** Null until loaded, and for a server that predates the endpoint (the card stays hidden). */
  readonly status = signal<ImageLinksStatus | null>(null);
  readonly busy = signal<Action | null>(null);
  readonly canAct = this.auth.hasPermission(FULL_ACCESS);
  /** The grace is over once its date passed (or none ever ran). */
  readonly graceOpen = computed(() => {
    const until = this.status()?.keyless.acceptedUntil;
    return !!until && Date.parse(until) > Date.now();
  });

  ngOnInit(): void {
    void this.api
      .imageLinks(true)
      .then((s) => this.status.set(s))
      .catch(() => {});
  }

  async endKeyless(): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('settings.image_links.end_keyless'),
      message: this.translate.instant('settings.image_links.end_keyless_confirm'),
      confirmLabel: this.translate.instant('settings.image_links.end_keyless'),
      variant: 'warning',
    });
    if (ok) await this.run('end', () => this.api.endKeyless());
  }

  async rotate(): Promise<void> {
    const { ok, toggle } = await this.confirmation.confirmWithToggle({
      title: this.translate.instant('settings.image_links.rotate'),
      message: this.translate.instant('settings.image_links.rotate_confirm'),
      confirmLabel: this.translate.instant('settings.image_links.rotate'),
      toggleLabel: this.translate.instant('settings.image_links.revoke_previous'),
      variant: 'warning',
    });
    if (ok) await this.run('rotate', () => this.api.rotateImageKey(toggle));
  }

  async resetAbsIds(): Promise<void> {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('settings.image_links.reset_abs'),
      message: this.translate.instant('settings.image_links.reset_abs_confirm'),
      confirmLabel: this.translate.instant('settings.image_links.reset_abs'),
      variant: 'danger',
    });
    if (ok) await this.run('reset', () => this.api.resetAbsIds());
  }

  private async run(action: Action, call: () => Promise<ImageLinksStatus>): Promise<void> {
    this.busy.set(action);
    try {
      this.status.set(await call());
      this.toast.success(this.translate.instant('settings.image_links.done'));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(null);
    }
  }
}
