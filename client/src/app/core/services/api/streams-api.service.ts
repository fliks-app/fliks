import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { exhaustMap, filter, firstValueFrom, fromEvent, merge, shareReplay, timer } from 'rxjs';
import { StreamQoe } from './qoe-api.service';

export interface ActiveStream {
  sessionId: string;
  userId: number | null;
  username: string | null;
  mediaId: number;
  mediaFileId: number;
  mediaTitle: string;
  mediaType: string;
  episodeId: number | null;
  episodeLabel: string | null;
  posterUrl: string | null;
  mode: 'transcode' | 'remux' | 'directplay';
  quality: string;
  hwAccel: string;
  /** The playback node running the session; null on the server's own engine. */
  node: { id: string; name: string; device?: string | null } | null;
  /** Raw User-Agent captured server-side; fed to the device-label formatter. */
  device: string | null;
  /** Real host OS name+version ("macOS 26") sent by the client; overrides the
   *  UA-derived OS (which the browser freezes) in the device label. */
  systemName: string | null;
  /** Client build version ("1.15.2"); only native/TV/desktop clients report it, null for browsers. */
  appVersion: string | null;
  startedAt: string;
  lastActivity: string;
  positionSeconds: number;
  durationSeconds: number;
  container: string | null;
  videoCodec: string | null;
  videoResolution: string | null;
  videoBitrate: number | null;
  audioCodec: string | null;
  audioChannels: string | null;
  audioLanguage: string | null;
  outputContainer: string | null;
  outputBitrate: number | null;
  /** Real audio output codec emitted by ffmpeg (e.g. `'aac'`, `'ac3'`).
   *  `null` when audio is direct-played / copy-remuxed without transcode. */
  audioOutputCodec: string | null;
  audioOutputBitrateBps: number | null;
  /** `'direct'` = source file served as-is; `'copy'` = container changed
   *  but audio bitstream verbatim; `'transcode'` = ffmpeg re-encoded. */
  audioMode: 'direct' | 'copy' | 'transcode';
  transcodePercent: number | null;
  /** HDR served untouched to a client that tone-maps it to its SDR display. */
  clientTonemap: boolean;
  /** An offline download transferring, not a playback. */
  download: boolean;
  videoReasons: string[];
  audioReasons: string[];
  containerReasons: string[];
  /** Served outside the home; absent from a server older than `SERVER_SINCE.dashboard`. */
  remote?: boolean;
  /** Ids of the reason groups behind the decision, deduplicated; absent from a server older than `SERVER_SINCE.dashboard`. */
  reasonGroups: string[];
  /** Playback-quality diagnosis; null until the client has reported. */
  qoe: StreamQoe | null;
}

@Injectable({ providedIn: 'root' })
export class StreamsApiService {
  private readonly http = inject(HttpClient);

  list() {
    return firstValueFrom(
      this.http.get<ActiveStream[]>('/api/system/streams'),
    );
  }

  /** One shared 5 s poll for every subscriber: it stops with the last one and while the tab is hidden. `null` is a failed poll. */
  readonly live$ = merge(timer(0, 5_000), fromEvent(document, 'visibilitychange')).pipe(
    filter(() => !document.hidden),
    exhaustMap(() => this.list().then((s): ActiveStream[] | null => s, () => null)),
    shareReplay({ bufferSize: 1, refCount: true }),
  );

  sendCommand(
    sessionId: string,
    action: 'pause' | 'play' | 'stop' | 'message',
    message?: string,
  ) {
    return firstValueFrom(
      this.http.post<void>(`/api/system/streams/${sessionId}/command`, {
        action,
        message,
      }),
    );
  }

  transcodeCacheStats() {
    return firstValueFrom(
      this.http.get<{ entries: number; bytes: number }>(
        '/api/system/transcode-cache',
      ),
    );
  }

  purgeTranscodeCache() {
    return firstValueFrom(
      this.http.delete<{ ok: true; entries: number; bytes: number }>(
        '/api/system/transcode-cache',
      ),
    );
  }
}
