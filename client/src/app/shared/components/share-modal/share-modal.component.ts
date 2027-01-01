import { Component, ElementRef, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { SocialApiService } from '../../../core/services/api/social-api.service';
import {
  Share,
  ShareBody,
  ShareOptions,
  ShareTarget,
  ShareUser,
  SharesApiService,
} from '../../../core/services/api/shares-api.service';
import { ShareRequest, ShareService, ShareTabs } from '../../../core/services/share.service';
import { ToastService } from '../../../core/services/toast.service';
import { TvRowDirective } from '../../directives/tv-row.directive';
import { TvSelectDirective } from '../../directives/tv-select.directive';
import { ModalComponent } from '../modal';
import { ModalFooterComponent } from '../modal-footer';
import { ModalHeaderComponent } from '../modal-header';
import { UserAvatarComponent } from '../user-avatar/user-avatar';

/** Days a share lasts, forever, or what it already had. */
type Expiry = number | 'never' | 'keep';

const DAYS = [1, 7, 30, 90];
const DAY_MS = 86_400_000;

/** The share dialog, mounted once at the root and opened through {@link ShareService}. */
@Component({
  selector: 'app-share-modal',
  imports: [
    ModalComponent,
    ModalHeaderComponent,
    ModalFooterComponent,
    FormsModule,
    TranslatePipe,
    LucideDynamicIcon,
    TvRowDirective,
    TvSelectDirective,
    UserAvatarComponent,
  ],
  templateUrl: './share-modal.component.html',
})
export class ShareModalComponent {
  protected readonly icons = icons;
  protected readonly canCopy = !!navigator.clipboard;

  private readonly social = inject(SocialApiService);
  private readonly api = inject(SharesApiService);
  private readonly shares = inject(ShareService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  private readonly dialogEl = viewChild<string, ElementRef<HTMLDialogElement>>('dialog', { read: ElementRef });

  readonly request = signal<ShareRequest | null>(null);
  readonly tabs = signal<ShareTabs>({ member: null, link: false });
  readonly tab = signal<'member' | 'link'>('member');
  readonly options = signal<ShareOptions | null>(null);
  readonly message = signal('');
  readonly query = signal('');
  readonly results = signal<ShareUser[]>([]);
  readonly members = signal<ShareUser[]>([]);
  readonly password = signal('');
  readonly removePassword = signal(false);
  readonly days = signal<Expiry>('never');
  readonly viewers = signal(2);
  /** Items picked among the request's `choices`. */
  readonly picked = signal<ReadonlySet<number>>(new Set());
  readonly created = signal<Share | null>(null);
  readonly busy = signal(false);

  readonly editing = computed(() => this.request()?.share ?? null);
  /** A plain recommendation: a click on a member sends it. */
  readonly recommending = computed(() => this.tab() === 'member' && this.tabs().member === 'recommend');
  readonly people = computed(() => {
    const members = this.members();
    return [...members, ...this.results().filter((u) => !members.some((m) => m.id === u.id))];
  });
  readonly expiryChoices = computed<Expiry[]>(() => {
    const max = this.tab() === 'link' ? this.options()?.linkMaxDays : null;
    const choices: Expiry[] = max ? [...DAYS.filter((d) => d < max), max] : [...DAYS, 'never'];
    return this.editing() ? ['keep', ...choices] : choices;
  });
  readonly expiry = computed(() => {
    const choices = this.expiryChoices();
    return choices.includes(this.days()) ? this.days() : choices[choices.length - 1];
  });
  readonly targets = computed<ShareTarget[]>(() => {
    const r = this.request();
    if (!r?.choices) return r?.targets ?? [];
    return r.choices.filter((c) => this.picked().has(c.target.itemId!)).map((c) => c.target);
  });
  readonly passwordMissing = computed(() => {
    const kept = this.editing()?.hasPassword && !this.removePassword();
    return !!this.options()?.linkPasswordRequired && !this.password() && !kept;
  });
  readonly ready = computed(() => {
    if (this.busy() || (!this.editing() && !this.targets().length)) return false;
    if (this.tab() === 'member') return this.members().length > 0;
    const length = this.password().length;
    return !this.passwordMissing() && (length === 0 || length >= 8);
  });

  constructor() {
    effect(() => {
      const request = this.shares.request();
      if (!request || !this.dialogEl()) return;
      untracked(() => {
        this.shares.clear();
        void this.open(request.share);
      });
    });
  }

  async open(request: ShareRequest): Promise<void> {
    const share = request.share;
    const tabs: ShareTabs = share
      ? { member: share.kind === 'members' ? 'share' : null, link: share.kind === 'link' }
      : this.shares.tabs(request);
    this.request.set(request);
    this.tabs.set(tabs);
    this.tab.set(tabs.member ? 'member' : 'link');
    this.message.set(share?.message ?? '');
    this.query.set('');
    this.results.set([]);
    this.members.set(share?.members ?? []);
    this.password.set('');
    this.removePassword.set(false);
    this.days.set(share ? 'keep' : 'never');
    this.viewers.set(share?.maxViewers ?? 2);
    this.picked.set(new Set(request.targets.map((t) => t.itemId!)));
    this.created.set(null);
    this.options.set(null);
    this.dialogEl()?.nativeElement.showModal();
    // Members are proposed before anything is typed.
    if (tabs.member) void this.onQuery('');
    if (tabs.link) {
      // The link rules of the server; on failure it still checks them at submit.
      this.options.set(await this.api.list().then((r) => r.options, () => null));
    }
  }

  close(): void {
    this.dialogEl()?.nativeElement.close();
  }

  async onQuery(q: string): Promise<void> {
    this.query.set(q);
    const query = q.trim();
    try {
      const found = await this.social.searchConnectable(query, true);
      if (this.query().trim() !== query) return; // stale response
      this.results.set(found);
    } catch {
      this.results.set([]);
    }
  }

  isMember(user: ShareUser): boolean {
    return this.members().some((m) => m.id === user.id);
  }

  toggleChoice(itemId: number): void {
    const next = new Set(this.picked());
    if (!next.delete(itemId)) next.add(itemId);
    this.picked.set(next);
  }

  async pick(user: ShareUser): Promise<void> {
    if (!this.recommending()) {
      this.members.update((list) => (this.isMember(user) ? list.filter((m) => m.id !== user.id) : [...list, user]));
      return;
    }
    const target = this.request()?.recommend;
    if (!target || this.busy()) return;
    this.busy.set(true);
    try {
      await this.social.recommend({ recipientId: user.id, ...target, message: this.message().trim() || undefined });
      this.toast.success(this.translate.instant('share.sent_toast', { username: user.username }));
      this.close();
    } catch {
      // The global interceptor shows the error.
    } finally {
      this.busy.set(false);
    }
  }

  async submit(): Promise<void> {
    if (!this.ready()) return;
    const share = this.editing();
    const link = this.tab() === 'link';
    const expiry = this.expiry();
    const expiresAt =
      typeof expiry === 'number' ? new Date(Date.now() + expiry * DAY_MS).toISOString() : expiry === 'never' ? null : undefined;
    const message = this.message().trim();
    const password = this.password();
    const memberIds = this.members().map((m) => m.id);
    this.busy.set(true);
    try {
      if (share) {
        await this.api.update(share.id, {
          message: message || null,
          maxViewers: this.viewers(),
          ...(expiresAt !== undefined && { expiresAt }),
          ...(link ? (password ? { password } : this.removePassword() && { password: null }) : { memberIds }),
        });
      } else {
        const body: ShareBody = {
          kind: link ? 'link' : 'members',
          targets: this.targets(),
          maxViewers: this.viewers(),
          ...(message && { message }),
          ...(expiresAt && { expiresAt }),
          ...(link ? password && { password } : { memberIds }),
        };
        const created = await this.api.create(body);
        if (link) this.created.set(created);
      }
      this.shares.changed.update((n) => n + 1);
      if (!this.created()) {
        this.toast.success(this.translate.instant(share ? 'common.saved' : 'share.shared_toast'));
        this.close();
      }
    } catch {
      // The global interceptor shows the error.
    } finally {
      this.busy.set(false);
    }
  }

  async copy(url: string): Promise<void> {
    await navigator.clipboard.writeText(url);
    this.toast.success(this.translate.instant('share.copied'));
  }
}
