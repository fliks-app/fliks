import { computed, inject } from '@angular/core';
import { AddToPlaylistService } from './add-to-playlist.service';
import type { CardAction } from './card-actions.service';
import { SERVER_SINCE, ServerVersionService } from './server-version.service';
import { WatchQueueService } from './watch-queue.service';

/** "Add to queue" and "Add to list" for a whole collection; none on a server that does not take one. */
export function injectCollectionActions(): (collectionId: number) => CardAction[] {
  const queue = inject(WatchQueueService);
  const playlists = inject(AddToPlaylistService);
  const server = inject(ServerVersionService);
  const build = (collectionId: number): CardAction[] => [
    ...(queue.offered() ? [{ labelKey: 'queue.add', icon: 'list-end', run: () => void queue.add({ collectionId }) }] : []),
    { labelKey: 'media_detail.add_to_list', icon: 'list-plus', run: () => playlists.open({ collectionId }) },
  ];
  // The same array between changes: templates bind it as an input.
  const cache = computed(() => {
    queue.offered();
    return new Map<number, CardAction[]>();
  });
  const none: CardAction[] = [];
  return (collectionId) => {
    if (!server.supports(SERVER_SINCE.watchQueue)) return none;
    const rows = cache().get(collectionId) ?? build(collectionId);
    cache().set(collectionId, rows);
    return rows;
  };
}
