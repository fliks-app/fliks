import {
  Component,
  DestroyRef,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  signal,
  viewChild,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { restoreOpenerFocus } from '../../core/services/focusable.constants';
import { BottomSheetComponent } from './bottom-sheet';
import { DropdownToggleDirective } from '../directives/dropdown-toggle.directive';
import { DeviceService } from '../../core/services/device.service';
import { TvService } from '../../core/services/tv.service';
import { onParked } from '../../core/services/keep-route-fresh';

type Placement = 'bottom-end' | 'bottom-start' | 'top-end' | 'top-start';

/** Form-factor-aware menu: DaisyUI `.dropdown` on desktop, BottomSheetComponent on touch / TV; the `trigger` child is projected first.
 *  Both slots sit in <ng-template> + *ngTemplateOutlet because <ng-content> inside @if blocks doesn't project reliably. */
@Component({
  selector: 'app-dropdown-menu',
  imports: [NgTemplateOutlet, BottomSheetComponent, DropdownToggleDirective],
  templateUrl: './dropdown-menu.html',
})
export class DropdownMenuComponent {
  readonly placement = input<Placement>('bottom-end');
  /** Title for the sheet variant (touch / TV). The desktop dropdown ignores it. */
  readonly heading = input('');
  /** Height cap on the panel; an upward-opening panel near the page bottom needs a tighter one to keep its first options on screen. */
  readonly maxHeight = input('max-h-[70vh]');

  private readonly tv = inject(TvService);
  private readonly device = inject(DeviceService);

  readonly useDropdown = computed(() => !this.tv.isTv() && !this.device.isTouch());
  protected readonly open = signal(false);
  private readonly toggle = viewChild(DropdownToggleDirective);
  /** The menu is open, in either variant: a host keeps it mounted while so. */
  readonly shown = computed(() => this.open() || !!this.toggle()?.isOpen());
  /** Has been opened once: a host projects a long list under `@if (menu.built())`, since projected content is always created. */
  readonly built = linkedSignal<boolean, boolean>({ source: this.shown, computation: (shown, prev) => shown || !!prev?.value });

  /** The <app-bottom-sheet> (touch/TV), reparented under <html> so its `position: fixed` escapes the drawer's stacking context. */
  private readonly sheet = viewChild('sheet', { read: ElementRef });
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private wasOpen = false;
  /** The sheet host once it's been moved under <html> (see below). */
  private reparentedSheet: HTMLElement | null = null;
  /** Bumped when the tree is cached, so the sheet goes back under <html> on return. */
  private readonly parks = signal(0);

  constructor() {
    if (typeof document === 'undefined') return;
    effect(() => {
      this.parks();
      const ref = this.sheet();
      if (!ref || this.useDropdown()) return;
      queueMicrotask(() => {
        this.reparentedSheet = ref.nativeElement;
        document.documentElement.appendChild(ref.nativeElement);
      });
    });
    // The reparented sheet is outside Angular's DOM ownership; detach it so a mid-close teardown doesn't orphan its click-blocking backdrop.
    inject(DestroyRef).onDestroy(() => this.reparentedSheet?.remove());
    // Cached with its page: the sheet sits outside the detached DOM and would stay on screen.
    onParked(() => {
      this.open.set(false);
      this.reparentedSheet?.remove();
      this.reparentedSheet = null;
      this.parks.update((n) => n + 1);
    });
    // The sheet branch skips DropdownToggleDirective, so refocus the trigger on close for parity with the dropdown.
    effect(() => {
      const open = this.open();
      const justClosed = this.wasOpen && !open;
      this.wasOpen = open;
      if (!justClosed || this.useDropdown()) return;
      queueMicrotask(() => {
        restoreOpenerFocus(
          this.host.nativeElement.querySelector<HTMLElement>('[trigger]'),
        );
      });
    });
  }

  protected readonly dropdownClasses = computed(() => {
    const p = this.placement();
    const cls: string[] = [];
    if (p.endsWith('end')) cls.push('dropdown-end');
    if (p.startsWith('top')) cls.push('dropdown-top');
    return cls.join(' ');
  });

  /** Closes on a click on an `<a>` / `<button>` inside the sheet, as the desktop directive does; padding clicks are ignored. */
  protected onItemsClick(event: Event) {
    const target = event.target as HTMLElement | null;
    if (target?.closest('a, button') && !target.closest('[data-keep-open]')) {
      this.open.set(false);
    }
  }
}
