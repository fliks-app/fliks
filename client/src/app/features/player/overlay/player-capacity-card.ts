import { Component, ElementRef, Injector, afterNextRender, inject, input, output, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import type { PlaybackCapacity } from '../../../core/services/playback-engine/playback-error';

/** Shown instead of the error card when the account's session limit refuses this playback: lists the sessions to stop. */
@Component({
  selector: 'app-player-capacity-card',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './player-capacity-card.html',
})
export class PlayerCapacityCardComponent {
  protected readonly icons = icons;
  private readonly streamingApi = inject(StreamingApiService);
  private readonly translate = inject(TranslateService);
  private readonly host: ElementRef<HTMLElement> = inject(ElementRef);
  private readonly injector = inject(Injector);

  readonly capacity = input.required<PlaybackCapacity>();
  /** A session was stopped: the player starts this playback again. */
  readonly stopped = output<void>();
  readonly back = output<void>();
  protected readonly busy = signal(false);

  constructor() {
    this.focusFirst();
  }

  /** A disabled button drops focus, so the first action takes it back once the card is enabled again. */
  private focusFirst(): void {
    afterNextRender(() => this.host.nativeElement.querySelector<HTMLElement>('[autofocus]')?.focus(), { injector: this.injector });
  }

  protected since(startedAt: number | null): string {
    if (startedAt == null) return '';
    const lang = this.translate.currentLang() || 'en';
    return new Date(startedAt).toLocaleTimeString(lang, { hour: '2-digit', minute: '2-digit' });
  }

  protected async stop(s: PlaybackCapacity['sessions'][number]): Promise<void> {
    this.busy.set(true);
    try {
      await Promise.all((s.sids?.length ? s.sids : [s.sid]).map((sid) => this.streamingApi.stopSession(sid)));
      this.stopped.emit();
    } catch {
      // the card stays up for another try
    } finally {
      this.busy.set(false);
      this.focusFirst();
    }
  }
}
