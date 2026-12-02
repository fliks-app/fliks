import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TranslatePluralPipe, translatePlural } from '../../../../core/pipes/translate-plural.pipe';
import { ConfirmationService } from '../../../../core/services/confirmation.service';
import { ToastService } from '../../../../core/services/toast.service';
import {
  LibrariesApiService,
  LibraryWatch,
  WatchMode,
} from '../../../../core/services/api/libraries-api.service';
import { ImportsApiService } from '../../../../core/services/api/imports-api.service';
import { SelectFieldComponent } from '../../../../shared/components/forms/select-field/select-field';
import { InputFieldComponent } from '../../../../shared/components/forms/input-field/input-field';
import { isVideoKind } from '../../../../core/media-kinds';
import { LibraryDetailState } from './library-detail.state';

const MODES: WatchMode[] = ['off', 'auto', 'notifications', 'polling'];
const MIN_POLL_SECONDS = 60;
const SETTLE_RANGE = [10, 3600] as const;

@Component({
  selector: 'app-library-watch',
  imports: [TranslatePipe, TranslatePluralPipe, SelectFieldComponent, InputFieldComponent],
  templateUrl: './library-watch.html',
})
export class LibraryWatchComponent implements OnInit {
  private readonly api = inject(LibrariesApiService);
  private readonly imports = inject(ImportsApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  readonly state = inject(LibraryDetailState);

  readonly modes = MODES;
  readonly mode = signal<WatchMode>('off');
  readonly poll = signal('');
  readonly settle = signal('');
  readonly status = signal<LibraryWatch | null>(null);
  readonly statusLoading = signal(false);
  readonly statusError = signal(false);
  readonly busy = signal(false);

  readonly pollValid = computed(() => {
    const n = Number(this.poll());
    return Number.isInteger(n) && n >= MIN_POLL_SECONDS;
  });
  readonly settleValid = computed(() => {
    const n = Number(this.settle());
    return Number.isInteger(n) && n >= SETTLE_RANGE[0] && n <= SETTLE_RANGE[1];
  });
  /** The intervals only matter, and are only shown, while the watch is on. */
  readonly valid = computed(() => this.mode() === 'off' || (this.pollValid() && this.settleValid()));
  readonly dirty = computed(() => {
    const lib = this.state.library();
    if (!lib) return false;
    if (lib.watchMode !== this.mode()) return true;
    return (
      this.mode() !== 'off' &&
      (lib.watchPollSeconds !== Number(this.poll()) || lib.watchSettleSeconds !== Number(this.settle()))
    );
  });
  /** Removals wait for one confirmation, library-wide. */
  readonly attention = computed(
    () => this.status()?.folders.filter((f) => (f.attention?.removals.length ?? 0) > 0) ?? [],
  );

  ngOnInit(): Promise<void> {
    this.hydrate();
    return this.loadStatus();
  }

  private hydrate() {
    const lib = this.state.library();
    if (!lib) return;
    this.mode.set(lib.watchMode);
    this.poll.set(String(lib.watchPollSeconds));
    this.settle.set(String(lib.watchSettleSeconds));
  }

  async loadStatus() {
    const lib = this.state.library();
    this.statusError.set(false);
    if (!lib || lib.watchMode === 'off') {
      this.status.set(null);
      return;
    }
    this.statusLoading.set(true);
    try {
      this.status.set(await this.api.watch(lib.id));
    } catch {
      this.status.set(null);
      this.statusError.set(true);
    } finally {
      this.statusLoading.set(false);
    }
  }

  setMode(value: string) {
    this.mode.set(value as WatchMode);
  }

  /** The folder's orphans are imported once the watch runs: say how many, and ask. */
  private async confirmSwitchOn(libraryId: number): Promise<boolean> {
    let count = 0;
    try {
      const scan = await this.imports.scanOrphans(libraryId);
      count = scan.groups
        .filter((g) => isVideoKind(g.mediaType))
        .reduce((n, g) => n + g.files.length, 0);
    } catch {
      // The count is informative: the switch-on stays possible without it.
    }
    const key = count > 0 ? 'settings.watch.confirm_on_orphans' : 'settings.watch.confirm_on';
    return this.confirmation.confirm({
      title: this.translate.instant('settings.watch.confirm_on_title'),
      message:
        count > 0 ? translatePlural(this.translate, key, count) : this.translate.instant(key),
    });
  }

  async apply() {
    const lib = this.state.library();
    if (!lib || !this.valid()) return;
    this.busy.set(true);
    try {
      if (lib.watchMode === 'off' && this.mode() !== 'off' && !(await this.confirmSwitchOn(lib.id))) return;
      const body =
        this.mode() === 'off'
          ? { watchMode: this.mode() }
          : {
              watchMode: this.mode(),
              watchPollSeconds: Number(this.poll()),
              watchSettleSeconds: Number(this.settle()),
            };
      this.state.library.set(await this.api.update(lib.id, body));
      this.hydrate();
      this.toast.success(this.translate.instant('settings.libraries.saved'));
    } catch {
      // The global interceptor toasts the reason; the draft stays for a retry.
      return;
    } finally {
      this.busy.set(false);
    }
    await this.loadStatus();
  }

  async confirmRemovals() {
    const lib = this.state.library();
    if (!lib) return;
    this.busy.set(true);
    try {
      const { confirmed } = await this.api.confirmWatch(lib.id);
      if (confirmed > 0) this.toast.success(this.translate.instant('settings.watch.confirmed'));
      else this.toast.info(this.translate.instant('settings.watch.already_confirmed'));
    } catch {
      return;
    } finally {
      this.busy.set(false);
    }
    await this.loadStatus();
  }

  /** The translation of a stable reason code, or the code itself when none exists. */
  reasonText(code: string): string {
    const key = `settings.watch.reason_${code}`;
    const text = this.translate.instant(key);
    return text === key ? code : text;
  }
}
