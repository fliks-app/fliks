import { signal } from '@angular/core';
import { Subject, filter } from 'rxjs';
import type { PushNotification } from '../core/services/push.service';
import type { SseEvent, SseStreamType } from '../core/services/sse.service';

const STREAMS = [
  'commands', 'subtitleSynced', 'subtitleSyncFailed', 'subtitleSyncCancelled', 'stopped', 'sessionEvents', 'likeEvents',
  'partyEvents', 'optimizeEvents', 'karaokeEvents', 'pairingEvents', 'grabBestEvents', 'queueEvents', 'remoteStates',
];

/** The part of `SseService` that consumers subscribe to, with `deliver` to push a frame the way the wire does. */
export function sseStub(over: Record<string, unknown> = {}) {
  const events = new Subject<SseEvent>();
  const notifications = new Subject<PushNotification>();
  return {
    events,
    notifications,
    connected: signal(false),
    connectionId: signal<string | null>(null),
    targetId: signal<string | null>(null),
    remoteState: signal(null),
    suspend: (_suspended: boolean) => {},
    ...Object.fromEntries(STREAMS.map((k) => [k, new Subject<unknown>()])),
    on: (...types: SseStreamType[]) => events.pipe(filter((e) => (types as string[]).includes(e.type))),
    deliver: (event: SseEvent & { type: SseStreamType | `plugin.${string}` }) => events.next(event),
    ...over,
  };
}
