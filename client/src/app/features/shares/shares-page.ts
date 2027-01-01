import { DatePipe } from '@angular/common';
import { Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { Share, SharesApiService } from '../../core/services/api/shares-api.service';
import { SettingsApiService } from '../../core/services/api/settings-api.service';
import { AuthService } from '../../core/services/auth.service';
import { ConfirmationService } from '../../core/services/confirmation.service';
import { LinkShareService } from '../../core/services/link-share.service';
import { ShareService } from '../../core/services/share.service';
import { ToastService } from '../../core/services/toast.service';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state';
import { icons } from '../../shared/icons';

const BADGES: Record<Share['state'], string> = { active: 'badge-success', expired: 'badge-ghost', suspended: 'badge-warning' };

/** My shares, and with the `all` route data everyone's, for `shares.manage`. */
@Component({
  selector: 'app-shares-page',
  imports: [
    CachedSrcDirective,
    DatePipe,
    EmptyStateComponent,
    FormsModule,
    LucideDynamicIcon,
    ResolveUrlPipe,
    TranslatePipe,
    TvRowDirective,
  ],
  templateUrl: './shares-page.html',
})
export class SharesPageComponent {
  protected readonly icons = icons;
  protected readonly badges = BADGES;
  protected readonly links = inject(LinkShareService);

  private readonly api = inject(SharesApiService);
  private readonly dialog = inject(ShareService);
  private readonly auth = inject(AuthService);
  private readonly settings = inject(SettingsApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly data = toSignal(inject(ActivatedRoute).data);

  readonly all = computed(() => !!this.data()?.['all']);
  readonly items = signal<Share[] | null>(null);
  readonly failed = signal(false);
  /** The two link rules of the server, edited here by who may change settings. */
  readonly rules = computed(() => this.all() && this.auth.hasPermission('settings.access'));
  readonly passwordRequired = signal(false);
  readonly maxDays = signal<number | null>(null);

  constructor() {
    effect(() => {
      this.dialog.changed();
      const all = this.all();
      untracked(() => void this.load(all));
    });
  }

  protected async load(all: boolean): Promise<void> {
    this.failed.set(false);
    try {
      const { items, options } = await this.api.list(all);
      this.items.set(items);
      this.passwordRequired.set(options.linkPasswordRequired);
      this.maxDays.set(options.linkMaxDays);
    } catch {
      // No list and no rules form: saving their defaults would erase the server's.
      this.failed.set(true);
    }
  }

  async saveRules(): Promise<void> {
    const days = this.maxDays();
    try {
      await this.settings.setBulk({
        'shares.link_password_required': String(this.passwordRequired()),
        'shares.link_max_days': days ? String(days) : '',
      });
      this.toast.success(this.translate.instant('common.saved'));
    } catch {
      // The global interceptor shows the error.
    }
  }

  edit(share: Share): void {
    this.dialog.open({ name: share.name, targets: share.targets, share });
  }

  async renew(share: Share): Promise<void> {
    if (!(await this.confirm('share.renew', 'share.renew_confirm'))) return;
    try {
      const renewed = await this.api.renewLink(share.id);
      this.replace(share.id, renewed);
      this.edit(renewed);
    } catch {
      // The global interceptor shows the error.
    }
  }

  async remove(share: Share): Promise<void> {
    if (!(await this.confirm('common.delete', 'share.delete_confirm'))) return;
    try {
      await this.api.remove(share.id);
      this.replace(share.id);
    } catch {
      // The global interceptor shows the error.
    }
  }

  private replace(id: number, by?: Share): void {
    this.items.update((list) => list && list.flatMap((s) => (s.id !== id ? [s] : by ? [by] : [])));
  }

  private confirm(title: string, message: string): Promise<boolean> {
    return this.confirmation.confirm({
      title: this.translate.instant(title),
      message: this.translate.instant(message),
      confirmLabel: this.translate.instant(title),
      variant: 'danger',
    });
  }
}
