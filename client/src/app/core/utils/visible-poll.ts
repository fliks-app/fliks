import { filter, fromEvent, merge, timer } from 'rxjs';

/** A tick every `ms`, and one on the tab's return: nothing polls while it is hidden. */
export const visiblePoll = (ms: number, first = ms) =>
  merge(timer(first, ms), fromEvent(document, 'visibilitychange')).pipe(filter(() => !document.hidden));
