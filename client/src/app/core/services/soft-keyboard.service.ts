import { Injectable, signal } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { Keyboard } from '@capacitor/keyboard';

/** Whether the native soft keyboard is up, mirrored as `html.keyboard-open`. Native only. */
@Injectable({ providedIn: 'root' })
export class SoftKeyboardService {
  readonly open = signal(false);
  /** The height before the keyboard took its share, for what must hold still over it. */
  private closedHeight = 0;

  constructor() {
    if (!Capacitor.isNativePlatform()) return;
    Keyboard.addListener('keyboardWillShow', () => this.set(true));
    Keyboard.addListener('keyboardWillHide', () => this.set(false));
    // Android's settled state (MainActivity), which the plugin misses when a back
    // gesture over the keyboard is cancelled.
    addEventListener('ime', (e) => this.set((e as CustomEvent<{ visible: boolean }>).detail.visible));
    const recordHeight = () => {
      if (!this.open()) this.closedHeight = innerHeight;
    };
    recordHeight();
    addEventListener('resize', recordHeight);
  }

  private set(open: boolean): void {
    this.open.set(open);
    // Written on opening only: a root variable restyles the whole page, which a rotation must not pay for.
    if (open) document.documentElement.style.setProperty('--keyboard-closed-height', `${this.closedHeight}px`);
    document.documentElement.classList.toggle('keyboard-open', open);
  }
}
