import { Injectable, computed, effect, inject, linkedSignal, signal, untracked } from '@angular/core';
import { Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { KEY_LIFE_MS, RemoteService, type RemoteKey, type RemoteTarget } from './remote.service';
import { DeviceService } from './device.service';
import { DismissableStackService } from './dismissable-stack.service';
import { FullPlayerState } from './playback/full-player-state';
import { deviceLabelText } from '../utils/format-device-label';
import { ToastService } from './toast.service';

const TEXT_COALESCE_MS = 120;

type TextCommand = { targetId: string; fieldId: string; text: string; submit?: boolean };

/** The phone as keyboard and remote of the account's own TV. The TV's state stays on its `RemoteService` row. */
@Injectable({ providedIn: 'root' })
export class TvRemoteService {
  private readonly remote = inject(RemoteService);
  private readonly device = inject(DeviceService);
  private readonly router = inject(Router);
  private readonly fullPlayer = inject(FullPlayerState);
  private readonly dismissables = inject(DismissableStackService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);

  private readonly tvs = computed(() =>
    this.device.isTv() ? [] : this.remote.targets().filter((t) => !t.ownerUsername && t.screen?.active && t.actions?.includes('key')),
  );
  /** The one chosen in Cast, else the one already driven, else the first listed. Never another account's, never from a TV. */
  readonly tv = linkedSignal<RemoteTarget[], RemoteTarget | null>({
    source: this.tvs,
    computation: (tvs, previous) => {
      const row = (id?: string | null) => tvs.find((t) => t.targetId === id);
      return row(this.remote.selectedTargetId()) ?? row(previous?.value?.targetId) ?? tvs[0] ?? null;
    },
  }).asReadonly();
  readonly name = computed(() => {
    const tv = this.tv();
    return tv ? (deviceLabelText(this.translate, tv.userAgent, tv.systemName, tv.deviceName) ?? tv.targetId) : '';
  });
  readonly field = computed(() => this.tv()?.screen?.field ?? null);
  readonly sheet = signal<'remote' | 'text' | null>(null);

  /** The remote was opened while this TV stayed in use. */
  private used = false;
  private closedField: string | null = null;
  private backToRemote = false;
  private nextText: TextCommand | null = null;
  private textTimer: ReturnType<typeof setTimeout> | null = null;
  private sendingText = false;
  private presses: Promise<void> = Promise.resolve();

  constructor() {
    // What was opened for one TV never drives another.
    const tvId = computed(() => this.tv()?.targetId ?? null);
    effect(() => {
      tvId();
      this.used = false;
      this.backToRemote = false;
      this.closedField = null;
      untracked(() => this.sheet.set(null));
    });

    const fieldId = computed(() => this.field()?.id ?? null);
    const nearby = computed(() => !!this.tv()?.screen?.nearby);
    effect(() => {
      tvId();
      const id = fieldId();
      const near = nearby() && this.device.isTouch();
      untracked(() => {
        if (!id) {
          if (this.sheet() === 'text') this.leaveText();
        } else if ((near || this.used) && id !== this.closedField && this.uncovered()) {
          this.openText();
        }
      });
    });
  }

  /** The shell is on screen, nothing over it, and nobody types in it. */
  private uncovered(): boolean {
    const typing = document.activeElement;
    return (
      this.router.routerState.snapshot.root.firstChild?.routeConfig?.path === '' &&
      !this.fullPlayer.open() &&
      (this.sheet() !== null || !this.dismissables.hasAny()) &&
      !(typing?.matches('input, textarea, [contenteditable]') && !typing.closest('app-tv-text-sheet'))
    );
  }

  openRemote(): void {
    this.used = true;
    this.sheet.set('remote');
    // For what it plays and `nearby`, which no event carries.
    void this.remote.refreshTargets();
  }

  openText(): void {
    if (!this.field()) return;
    if (this.sheet() === 'remote') this.backToRemote = true;
    this.sheet.set('text');
  }

  /** Closed by the person or by OK: it does not reopen by itself for this field. */
  closeText(): void {
    this.closedField = this.field()?.id ?? null;
    this.leaveText();
  }

  private leaveText(): void {
    this.sheet.set(this.backToRemote ? 'remote' : null);
    this.backToRemote = false;
  }

  /** One after the other, in order; a press the link held up is dropped. */
  press(key: RemoteKey): Promise<void> {
    const targetId = this.tv()?.targetId;
    const at = Date.now();
    return (this.presses = this.presses.then(async () => {
      if (targetId && Date.now() - at < KEY_LIFE_MS) await this.remote.post(targetId, { action: 'key', key }, false);
    }));
  }

  /** The whole text of the field: coalesced, the last one wins. */
  type(text: string): void {
    if (!this.queueText(text)) return;
    this.textTimer ??= setTimeout(() => void this.flushText(), TEXT_COALESCE_MS);
  }

  submit(text: string): void {
    if (!this.queueText(text, true)) return;
    void this.flushText();
    this.closeText();
  }

  private queueText(text: string, submit?: boolean): boolean {
    const targetId = this.tv()?.targetId;
    const fieldId = this.field()?.id;
    if (!targetId || !fieldId) return false;
    this.nextText = { targetId, fieldId, text, ...(submit && { submit }) };
    return true;
  }

  /** One request at a time, so an older text never lands last. */
  private async flushText(): Promise<void> {
    clearTimeout(this.textTimer ?? undefined);
    this.textTimer = null;
    if (this.sendingText) return;
    this.sendingText = true;
    while (this.nextText && !this.textTimer) {
      const { targetId, ...command } = this.nextText;
      this.nextText = null;
      const sent = await this.remote.post(targetId, { action: 'text', ...command });
      // OK already closed the sheet: nothing else says the text was lost.
      if (!sent && command.submit) this.toast.error(this.translate.instant('remote.error_command_failed'));
    }
    this.sendingText = false;
  }
}
