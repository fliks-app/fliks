import { Injectable, signal } from '@angular/core';
import { Capacitor } from '@capacitor/core';
import { Keyboard } from '@capacitor/keyboard';

/** Whether the native soft keyboard is up, mirrored as `html.keyboard-open`. Native only. */
@Injectable({ providedIn: 'root' })
export class SoftKeyboardService {
  readonly open = signal(false);

  constructor() {
    if (!Capacitor.isNativePlatform()) return;
    Keyboard.addListener('keyboardWillShow', () => this.set(true));
    Keyboard.addListener('keyboardWillHide', () => this.set(false));
    // Android's settled state (MainActivity), which the plugin misses when a back
    // gesture over the keyboard is cancelled.
    addEventListener('ime', (e) => this.set((e as CustomEvent<{ visible: boolean }>).detail.visible));
    // The height before the keyboard took its share, for what must hold still over it.
    const recordHeight = () => {
      if (!this.open()) document.documentElement.style.setProperty('--keyboard-closed-height', `${innerHeight}px`);
    };
    recordHeight();
    addEventListener('resize', recordHeight);
  }

  private set(open: boolean): void {
    this.open.set(open);
    document.documentElement.classList.toggle('keyboard-open', open);
  }
}
