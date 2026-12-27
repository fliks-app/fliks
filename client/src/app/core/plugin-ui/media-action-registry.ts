/** Closed catalogue of `media.actions` ids core implements; a plugin contribution may only reference one, never ship its own handler. */
export type CoreMediaActionId =
  | 'media.recommend'
  | 'media.toggle-series-watched'
  | 'media.open-tracking'
  | 'media.request'
  | 'media.grab-best'
  | 'media.search-releases'
  | 'media.edit-profiles'
  | 'media.edit-library'
  | 'media.edit'
  | 'media.edit-subtitles'
  | 'media.refresh-metadata'
  | 'media.analyze'
  | 'media.optimize'
  | 'media.toggle-monitored'
  | `media.monitor-series-${'all' | 'future' | 'none'}`
  | `media.monitor-album-${'all' | 'none'}`
  | 'media.delete'
  | 'media.toggle-like'
  | 'media.download'
  | 'media.download-series'
  | `media.auto-download-${0 | 3 | 5 | 10}`
  | 'media.play'
  | 'media.open'
  | 'media.add-to-playlist'
  | 'media.add-to-queue'
  | 'media.watch-together'
  | 'media.toggle-watched'
  | 'media.remove'
  | 'media.identify'
  | 'media.edit-sources'
  | 'media.details'
  | 'media.request-deletion'
  | 'media.report-problem'
  | 'media.acquisition-history';

const CORE_MEDIA_ACTION_IDS: ReadonlySet<string> = new Set<CoreMediaActionId>([
  'media.recommend',
  'media.toggle-series-watched',
  'media.open-tracking',
  'media.request',
  'media.grab-best',
  'media.search-releases',
  'media.edit-profiles',
  'media.edit-library',
  'media.edit',
  'media.edit-subtitles',
  'media.refresh-metadata',
  'media.toggle-like',
  'media.download',
  'media.download-series',
  'media.auto-download-0',
  'media.auto-download-3',
  'media.auto-download-5',
  'media.auto-download-10',
  'media.play',
  'media.open',
  'media.add-to-playlist',
  'media.add-to-queue',
  'media.watch-together',
  'media.toggle-watched',
  'media.remove',
  'media.identify',
  'media.edit-sources',
  'media.details',
  'media.analyze',
  'media.optimize',
  'media.toggle-monitored',
  'media.monitor-series-all',
  'media.monitor-series-future',
  'media.monitor-series-none',
  'media.monitor-album-all',
  'media.monitor-album-none',
  'media.delete',
  'media.request-deletion',
  'media.report-problem',
  'media.acquisition-history',
]);

/** Handlers a surface supplies; partial since card and detail menus each serve a subset, and an id without one is dropped. */
export type MediaActionHandlers = Partial<Record<CoreMediaActionId, () => void>>;

/** Resolves an `actionId` to its handler; anything outside the catalogue returns `null` (fail closed: no row, never an inert button). */
export function resolveMediaAction(
  actionId: string,
  handlers: MediaActionHandlers,
): (() => void) | null {
  if (!CORE_MEDIA_ACTION_IDS.has(actionId)) return null;
  return handlers[actionId as CoreMediaActionId] ?? null;
}
