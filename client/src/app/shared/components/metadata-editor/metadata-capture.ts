import { Component, computed, inject, input, output, signal, effect, untracked } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import type { SpriteMetadata } from '../../../core/utils/player.utils';
import { icons } from '../../icons';

/** `h:mm:ss` of a second count. */
export function clock(s: number): string {
  const n = Math.max(0, Math.floor(s));
  const h = Math.floor(n / 3600);
  const m = Math.floor((n % 3600) / 60);
  const sec = String(n % 60).padStart(2, '0');
  return `${h}:${String(m).padStart(2, '0')}:${sec}`;
}

/** Scrubs the thumbnail sprite sheet of a video file and hands back the second whose frame becomes the image. */
@Component({
  selector: 'app-metadata-capture',
  imports: [TranslatePipe, LucideDynamicIcon],
  templateUrl: './metadata-capture.html',
})
export class MetadataCaptureComponent {
  protected readonly icons = icons;
  private readonly streaming = inject(StreamingApiService);

  readonly fileId = input.required<number>();
  readonly busy = input(false);
  readonly capture = output<number>();
  readonly cancel = output<void>();

  protected readonly meta = signal<SpriteMetadata | null>(null);
  protected readonly failed = signal(false);
  protected readonly at = signal(0);
  protected readonly spriteUrl = computed(() => this.streaming.getThumbnailSpriteUrl(this.fileId()));
  protected readonly clock = clock;
  /** The measured length is the sprite's last tile; a frame closer to the end than one tile is the end. */
  protected readonly duration = computed(() => {
    const m = this.meta();
    return m ? m.count * m.interval : 0;
  });
  /** The tile of the second, as percentages of the sheet. */
  protected readonly tile = computed(() => {
    const m = this.meta();
    if (!m) return null;
    const i = Math.min(m.count - 1, Math.floor(this.at() / m.interval));
    const rows = Math.ceil(m.count / m.columns);
    const col = i % m.columns;
    const row = Math.floor(i / m.columns);
    return {
      size: `${m.columns * 100}% ${rows * 100}%`,
      position: `${m.columns > 1 ? (col / (m.columns - 1)) * 100 : 0}% ${rows > 1 ? (row / (rows - 1)) * 100 : 0}%`,
      ratio: `${m.thumbWidth} / ${m.thumbHeight}`,
    };
  });

  constructor() {
    effect(() => {
      const id = this.fileId();
      untracked(() => void this.load(id));
    });
  }

  protected step(by: number): void {
    this.at.set(Math.max(0, Math.min(this.duration(), this.at() + by)));
  }

  private async load(id: number): Promise<void> {
    this.meta.set(null);
    this.failed.set(false);
    try {
      const res = await fetch(this.streaming.getThumbnailMetadataUrl(id));
      if (!res.ok) throw new Error(String(res.status));
      const m = (await res.json()) as SpriteMetadata;
      if (id !== this.fileId()) return;
      this.meta.set(m);
      this.at.set(Math.floor((m.count * m.interval) / 10));
    } catch {
      this.failed.set(true);
    }
  }
}
