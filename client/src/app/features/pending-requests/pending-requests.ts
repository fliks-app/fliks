import {
  Component,
  OnInit,
  inject,
  signal,
} from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { Router } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AuthService, PairingLookup, PendingRequest } from '../../core/services/auth.service';
import { ToastService } from '../../core/services/toast.service';
import { SseService } from '../../core/services/sse.service';
import { UserRow, UsersApiService } from '../../core/services/api/users-api.service';
import { BoxesApiService } from '../../core/services/api/boxes-api.service';
import { SelectFieldComponent } from '../../shared/components/forms/select-field/select-field';
import { LoadFailedComponent } from '../../shared/components/load-failed/load-failed';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';

@Component({
  selector: 'app-pending-requests',
  imports: [
    TranslatePipe,
    LoadFailedComponent, LucideDynamicIcon, SelectFieldComponent],
  templateUrl: './pending-requests.html',
})
export class PendingRequestsComponent implements OnInit {
  protected readonly icons = icons;

  private readonly auth = inject(AuthService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly router = inject(Router);
  private readonly sse = inject(SseService);
  private readonly usersApi = inject(UsersApiService);
  private readonly boxes = inject(BoxesApiService);

  /** The other accounts an administrator may sign the device in for; empty hides the choice. */
  readonly accounts = signal<UserRow[]>([]);
  /** 0 is the approver's own account. */
  readonly forUser = signal(0);

  readonly requests = signal<PendingRequest[]>([]);
  readonly loading = signal(true);
  readonly error = signal('');
  /** pairingId being denied: disables its button. */
  readonly busy = signal<string | null>(null);
  readonly code = signal('');
  readonly approving = signal(false);
  /** The request the typed code names, shown for confirmation before it is approved. */
  readonly found = signal<{ code: string; req: PairingLookup } | null>(null);

  /** Refreshes on a pairing event for the current user; filtered client-side since the SSE channel isn't per-user (a foreign row would 403 on approve). */
  private readonly pairingSub = this.sse.pairingEvents.pipe(takeUntilDestroyed()).subscribe((ev) => {
    if (ev['userId'] === this.auth.user()?.id) void this.refresh();
  });

  ngOnInit(): void {
    void this.refresh();
    void this.loadAccounts();
  }

  private async loadAccounts(): Promise<void> {
    if (!this.auth.hasPermission('manage:all') || !(await this.boxes.supported())) return;
    try {
      const me = this.auth.user();
      // An `isAdmin` account is named by another one only: the server answers 403.
      this.accounts.set((await this.usersApi.list()).filter((u) => u.enabled && u.id !== me?.id && (me?.isAdmin || !u.isAdmin)));
    } catch {
      // The approval still works for one's own account.
    }
  }

  async refresh() {
    this.loading.set(true);
    this.error.set('');
    try {
      const list = await this.auth.pairingPending();
      this.requests.set(list);
    } catch {
      this.error.set('pending_requests.load_error');
    } finally {
      this.loading.set(false);
    }
  }

  async lookup(event: Event) {
    event.preventDefault();
    const code = this.code().trim();
    if (this.approving() || !code) return;
    this.approving.set(true);
    try {
      this.forUser.set(0);
      this.found.set({ code, req: await this.auth.pairingLookup(code) });
    } catch (err) {
      this.toastFailure(err);
    } finally {
      this.approving.set(false);
    }
  }

  async approve() {
    const found = this.found();
    if (this.approving() || !found) return;
    this.approving.set(true);
    try {
      await this.auth.pairingApprove(found.code, found.req.pairingId, this.forUser() || undefined);
      this.found.set(null);
      this.code.set('');
      this.toast.success(this.translate.instant('pending_requests.approved_toast'));
      void this.refresh();
    } catch (err) {
      this.toastFailure(err);
    } finally {
      this.approving.set(false);
    }
  }

  cancelLookup() {
    this.found.set(null);
  }

  private toastFailure(err: unknown) {
    const status = err instanceof HttpErrorResponse ? err.status : 0;
    const expired = status === 400 && (err as HttpErrorResponse).error?.message === 'Pairing request expired';
    const key =
      status === 404 ? 'pending_requests.wrong_code'
      : expired ? 'pending_requests.expired'
      : status === 429 ? 'pending_requests.too_many'
      : 'pending_requests.action_error';
    this.toast.error(this.translate.instant(key));
  }

  async deny(req: PendingRequest) {
    this.busy.set(req.pairingId);
    try {
      await this.auth.pairingDeny(req.pairingId);
      this.requests.set(this.requests().filter((r) => r.pairingId !== req.pairingId));
      this.toast.success(this.translate.instant('pending_requests.denied_toast'));
    } catch {
      this.toast.error(this.translate.instant('pending_requests.action_error'));
    } finally {
      this.busy.set(null);
    }
  }

  /** Pick a relevant icon — best-effort match on the device name string. */
  iconFor(name: string): 'tv' | 'tablet' | 'phone' | 'monitor' {
    const n = name.toLowerCase();
    if (/tv|bravia|shield|fire ?tv|google ?tv/.test(n)) return 'tv';
    if (/tab|tablet|ipad/.test(n)) return 'tablet';
    if (/phone|iphone|pixel|galaxy/.test(n)) return 'phone';
    return 'monitor';
  }

  formatRelative(iso: string): string {
    const diffMs = Date.now() - new Date(iso).getTime();
    const min = Math.round(diffMs / 60000);
    if (min < 1) return this.translate.instant('server_history.relative.just_now');
    if (min < 60) return this.translate.instant('server_history.relative.minutes', { n: min });
    const hours = Math.round(min / 60);
    if (hours < 24) return this.translate.instant('server_history.relative.hours', { n: hours });
    const days = Math.round(hours / 24);
    return this.translate.instant('server_history.relative.days', { n: days });
  }

  back() {
    void this.router.navigate(['/']);
  }
}
