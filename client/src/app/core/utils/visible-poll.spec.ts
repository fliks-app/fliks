import { afterEach, describe, expect, it, vi } from 'vitest';
import { visiblePoll } from './visible-poll';

describe('visiblePoll', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('ticks only while the tab is visible, and at once on its return', () => {
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    const tick = vi.fn();
    const sub = visiblePoll(1_000).subscribe(tick);
    vi.advanceTimersByTime(3_000);
    expect(tick).not.toHaveBeenCalled();
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(tick).toHaveBeenCalledTimes(1);
    sub.unsubscribe();
  });
});
