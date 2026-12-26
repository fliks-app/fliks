import { Component, DestroyRef, computed, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import { BottomSheetComponent } from '../components/bottom-sheet';
import { RemoteService, type RemoteKey } from '../../core/services/remote.service';
import { TvRemoteService } from '../../core/services/tv-remote.service';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';

/** A held arrow waits this long before repeating, then never faster than the second. */
const HOLD_DELAY_MS = 400;
const REPEAT_MS = 120;

@Component({
  selector: 'app-tv-remote-sheet',
  imports: [TranslatePipe, LucideDynamicIcon, BottomSheetComponent, ResolveUrlPipe],
  templateUrl: './tv-remote-sheet.html',
})
export class TvRemoteSheetComponent {
  protected readonly icons = icons;
  protected readonly tvRemote = inject(TvRemoteService);
  private readonly remote = inject(RemoteService);

  protected readonly arrows = [
    { key: 'up', icon: icons.ChevronUp, place: 'left-18 top-0' },
    { key: 'down', icon: icons.ChevronDown, place: 'left-18 bottom-0' },
    { key: 'left', icon: icons.ChevronLeft, place: 'left-0 top-18' },
    { key: 'right', icon: icons.ChevronRight, place: 'right-0 top-18' },
  ] as const;

  /** With what was just asked of the TV while this device follows it, else its row. */
  protected readonly playing = computed(() => {
    const tv = this.tvRemote.tv();
    if (!tv) return null;
    return this.remote.observedTargetId() === tv.targetId ? this.remote.targetState() : tv.nowPlaying;
  });

  private holding = 0;

  constructor() {
    inject(DestroyRef).onDestroy(() => this.release());
  }

  protected press(key: RemoteKey): void {
    void this.tvRemote.press(key);
  }

  /** Repeats only once the previous press was answered. */
  protected async hold(key: RemoteKey, event: PointerEvent): Promise<void> {
    if (event.button !== 0) return;
    // Touch captures the pointer, which would keep `pointerleave` from firing.
    (event.target as Element).releasePointerCapture?.(event.pointerId);
    const held = ++this.holding;
    let wait = HOLD_DELAY_MS;
    while (held === this.holding && this.tvRemote.sheet() === 'remote') {
      await Promise.all([this.tvRemote.press(key), new Promise((done) => setTimeout(done, wait))]);
      wait = REPEAT_MS;
    }
  }

  protected release(): void {
    this.holding++;
  }

  /** A keyboard activation has no pointer events behind it. */
  protected onArrowClick(key: RemoteKey, event: MouseEvent): void {
    if (event.detail === 0) this.press(key);
  }

  protected onClosed(): void {
    if (this.tvRemote.sheet() === 'remote') this.tvRemote.sheet.set(null);
  }
}
