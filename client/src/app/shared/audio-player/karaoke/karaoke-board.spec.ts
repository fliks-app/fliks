import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Board } from '../../../core/services/karaoke/karaoke.service';
import { KaraokeService } from '../../../core/services/karaoke/karaoke.service';
import { KaraokeBoardComponent } from './karaoke-board';

// Other specs replace these on the shared prototype with no-ops: this one sets and restores its own.
const native = { showModal: HTMLDialogElement.prototype.showModal, close: HTMLDialogElement.prototype.close };
beforeEach(() => {
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
    this.setAttribute('open', '');
  };
  HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
    this.removeAttribute('open');
    this.dispatchEvent(new Event('close'));
  };
});
afterEach(() => Object.assign(HTMLDialogElement.prototype, native));

describe('KaraokeBoardComponent', () => {
  it('shows the scores of the last song on its own, and dismisses them on close', async () => {
    const board = signal<Board | null>(null);
    const dismissBoard = vi.fn(() => board.set(null));
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
        { provide: KaraokeService, useValue: { board, dismissBoard } },
      ],
    });
    const f = TestBed.createComponent(KaraokeBoardComponent);
    await f.whenStable();
    const dialog = (f.nativeElement as HTMLElement).querySelector('dialog')!;
    expect(dialog.open).toBe(false);
    board.set({ title: 'Song', rows: [{ userId: 1, name: 'Ana', score: 900, lineBonus: 2 } as never] });
    await f.whenStable();
    expect(dialog.open).toBe(true);
    expect(dialog.textContent).toContain('Ana');
    dialog.querySelector<HTMLButtonElement>('.modal-action button')!.click();
    expect(dismissBoard).toHaveBeenCalled();
    expect(dialog.open).toBe(false);
  });
});
