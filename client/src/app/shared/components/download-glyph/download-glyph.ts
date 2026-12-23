import { Component, computed, inject, input } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import type { DownloadTask } from '../../../core/services/download-cache.service';
import { NetworkService } from '../../../core/services/network.service';
import { describeStatus, isTransferring } from '../../../core/services/download-status';

export const TONE_TEXT = { info: 'text-info', warning: 'text-warning', error: 'text-error', muted: '' } as const;

/** A download's state on a card. */
@Component({
  selector: 'app-download-glyph',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './download-glyph.html',
  host: { class: 'flex' },
})
export class DownloadGlyphComponent {
  protected readonly icons = icons;
  private readonly network = inject(NetworkService);

  readonly task = input.required<DownloadTask>();

  protected readonly look = computed(() => describeStatus(this.task(), this.network.isOnline()));
  protected readonly toneText = computed(() => TONE_TEXT[this.look().tone]);
  protected readonly ring = computed(() => isTransferring(this.task().status));
}
