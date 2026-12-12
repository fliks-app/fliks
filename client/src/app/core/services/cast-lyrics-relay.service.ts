import { Injectable, computed, effect, inject, untracked } from '@angular/core';
import { LyricsApiService } from './api/lyrics-api.service';
import { AudioPlayerService } from './audio-player/audio-player.service';
import { KaraokeRequestsService } from './karaoke/karaoke-requests.service';
import { KaraokeService } from './karaoke/karaoke.service';
import { CastService } from './cast.service';
import { chunkLyrics } from './cast-lyrics';
import { mainLyrics } from '../../shared/audio-player/lyrics/lyrics-logic';

/** Sends the playing track's lyrics to the Chromecast receiver, wherever the phone is in the app. */
@Injectable({ providedIn: 'root' })
export class CastLyricsRelayService {
  private readonly api = inject(LyricsApiService);
  private readonly audio = inject(AudioPlayerService);
  private readonly cast = inject(CastService);
  private readonly karaoke = inject(KaraokeService);
  private readonly requests = inject(KaraokeRequestsService);
  private seq = 0;
  /** Each push rebuilds the receiver's lyrics: only a new track or a karaoke switch sends one. */
  private readonly itemId = computed(() => (this.cast.isConnected() && this.audio.musicMode() ? this.audio.track()?.itemId : undefined));

  constructor() {
    effect(() => {
      const itemId = this.itemId();
      const karaoke = this.karaoke.stage();
      untracked(() => void this.push(itemId, karaoke));
    });
    // The receiver's strip under the lyrics, only while the karaoke stage is up; empty rows clear it.
    effect(() => {
      const connected = this.cast.isConnected();
      const rows = !this.karaoke.stage() ? [] : this.requests.upNext().map(({ title, singer, request }) => ({
        title,
        singer,
        ...(request ? { state: request.state, ...(request.progress !== null ? { progress: request.progress } : {}) } : {}),
      }));
      if (connected) untracked(() => this.cast.sendFliks({ kind: 'up_next', rows }));
    });
    // A preparation that ends writes the generated lyrics the receiver should show.
    this.karaoke.prepared.subscribe((id) => {
      if (id === this.itemId()) void this.push(id, this.karaoke.stage());
    });
  }

  /** Sends the playing track's lyrics again, e.g. after a saved offset. */
  resend(): void {
    void this.push(this.itemId(), this.karaoke.stage());
  }

  private async push(itemId: number | undefined, karaoke: boolean): Promise<void> {
    const seq = ++this.seq;
    if (itemId === undefined) return this.cast.sendFliks({ kind: 'lyrics_clear' });
    try {
      const doc = mainLyrics((await this.api.get(itemId)).structuredLyrics, karaoke);
      if (seq !== this.seq) return;
      if (!doc) return this.cast.sendFliks({ kind: 'lyrics_clear' });
      for (const m of chunkLyrics(doc, itemId, seq, karaoke)) this.cast.sendFliks(m);
    } catch {
      if (seq === this.seq) this.cast.sendFliks({ kind: 'lyrics_clear' });
    }
  }
}
