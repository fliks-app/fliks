import { describe, expect, it } from 'vitest';
import type { WhenContext } from '../../../core/plugin-ui/when-evaluator';
import { resolveMenuContributions } from '../../../core/plugin-ui/resolve-menu-contributions';
import { CORE_MEDIA_ACTIONS } from './core-media-actions';

/** The queue rows a menu would hold before its own guards. */
function queueRows(facts: Partial<WhenContext>): number {
  return resolveMenuContributions({
    contributions: CORE_MEDIA_ACTIONS.filter((c) => c.labelKey === 'queue.add'),
    ctx: { isAdmin: false, hasPermission: () => false, isTv: false, isTouch: false, serverSupports: () => true, ...facts },
    resolveAction: () => () => {},
    navigate: () => {},
  }).length;
}

describe('the "Add to queue" contributions', () => {
  it.each([
    ['a film with a file', { mediaType: 'movie', hasFiles: true }, 1],
    ['a film with none', { mediaType: 'movie', hasFiles: false }, 0],
    ['a series', { mediaType: 'series', hasFiles: false }, 1],
    ['an episode with a file', { mediaType: 'series', isEpisode: true, hasFiles: true }, 1],
    ['an episode with none', { mediaType: 'series', isEpisode: true, hasFiles: false }, 0],
    ['an album', { mediaType: 'album', hasFiles: true }, 0],
    ['a book', { mediaType: 'book', hasFiles: true }, 0],
  ] as const)('offers %s the right number of rows', (_what, facts, rows) => {
    expect(queueRows(facts)).toBe(rows);
  });

  it('offers none on a server without the queue', () => {
    expect(queueRows({ mediaType: 'movie', hasFiles: true, serverSupports: () => false })).toBe(0);
  });
});
