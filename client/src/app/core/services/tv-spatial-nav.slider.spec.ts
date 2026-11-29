import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { TvSpatialNavService } from './tv-spatial-nav.service';
import { DismissableStackService } from './dismissable-stack.service';

type Nav = { onKey(e: KeyboardEvent): void };

function press(nav: Nav, key: string): KeyboardEvent {
  const e = new KeyboardEvent('keydown', { key, cancelable: true });
  nav.onKey(e);
  return e;
}

describe('TvSpatialNavService slider edit mode', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('keeps the arrows for focus until Enter, then hands left/right to the slider until Enter or Back', () => {
    const nav = TestBed.inject(TvSpatialNavService) as unknown as Nav;
    const slider = document.body.appendChild(Object.assign(document.createElement('input'), { type: 'range' }));
    slider.focus();

    expect(press(nav, 'ArrowRight').defaultPrevented).toBe(true);

    press(nav, 'Enter');
    expect(slider.hasAttribute('data-tv-editing')).toBe(true);
    expect(press(nav, 'ArrowRight').defaultPrevented).toBe(false);
    expect(press(nav, 'ArrowDown').defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(slider);

    press(nav, 'Enter');
    expect(slider.hasAttribute('data-tv-editing')).toBe(false);

    const stack = TestBed.inject(DismissableStackService);
    expect(stack.hasAny()).toBe(false);
    press(nav, 'Enter');
    expect(stack.dismissTop()).toBe(true);
    expect(slider.hasAttribute('data-tv-editing')).toBe(false);
    expect(stack.dismissTop()).toBe(false);
  });
});
