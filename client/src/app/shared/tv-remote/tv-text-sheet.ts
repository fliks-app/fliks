import { Component, ElementRef, effect, inject, linkedSignal, signal, viewChild } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import { BottomSheetComponent } from '../components/bottom-sheet';
import type { RemoteField } from '../../core/services/remote.service';
import { TvRemoteService } from '../../core/services/tv-remote.service';

@Component({
  selector: 'app-tv-text-sheet',
  imports: [TranslatePipe, LucideDynamicIcon, BottomSheetComponent],
  templateUrl: './tv-text-sheet.html',
})
export class TvTextSheetComponent {
  protected readonly icons = icons;
  protected readonly tvRemote = inject(TvRemoteService);

  /** Kept while the sheet slides out after the field went away. */
  protected readonly field = linkedSignal<RemoteField | null, RemoteField | null>({
    source: this.tvRemote.field,
    computation: (field, previous) => field ?? previous?.value ?? null,
  });
  protected readonly reveal = signal(false);
  private readonly input = viewChild<ElementRef<HTMLInputElement>>('input');
  private shown: { input: HTMLInputElement; fieldId: string } | null = null;

  constructor() {
    effect(() => {
      const input = this.input()?.nativeElement;
      const field = this.field();
      if (!input || !field) return;
      if (this.shown?.input !== input || this.shown.fieldId !== field.id) {
        this.shown = { input, fieldId: field.id };
        this.reveal.set(false);
        input.value = field.text ?? '';
        input.focus({ preventScroll: true });
      } else if (field.text !== null && document.activeElement !== input) {
        input.value = field.text;
      }
    });
  }

  protected submit(event: Event, text: string): void {
    event.preventDefault();
    this.tvRemote.submit(text);
  }

  protected onClosed(): void {
    if (this.tvRemote.sheet() === 'text') this.tvRemote.closeText();
  }
}
