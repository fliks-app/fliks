import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { TvSpatialNavService } from './tv-spatial-nav.service';
import { restoreOpenerFocus } from './focusable.constants';

function rendered<T extends HTMLElement>(el: T, parent: HTMLElement): T {
  Object.defineProperty(el, 'offsetParent', { get: () => parent });
  el.getBoundingClientRect = () => ({ left: 0, top: 0, width: 40, height: 40, right: 40, bottom: 40, x: 0, y: 0, toJSON: () => ({}) });
  parent.append(el);
  return el;
}

/** A modal holding a dropdown menu that is open: the menu is the overlay on top. */
function stack() {
  const page = rendered(document.createElement('button'), document.body);
  // A fixed overlay (a modal <dialog>) has no offsetParent.
  const modal = document.body.appendChild(document.createElement('div'));
  modal.setAttribute('data-tv-modal', '');
  const behind = rendered(document.createElement('button'), modal);
  const dropdown = rendered(document.createElement('div'), modal);
  dropdown.className = 'dropdown dropdown-open';
  const content = rendered(document.createElement('div'), dropdown);
  content.className = 'dropdown-content';
  const item = rendered(document.createElement('button'), content);
  return { page, behind, item };
}

describe('TvSpatialNavService overlay on top', () => {
  afterEach(() => {
    document.body.innerHTML = '';
    document.documentElement.classList.remove('keyboard-modality');
  });

  it('sends keyboard focus that lands behind the top overlay back into it', () => {
    TestBed.inject(TvSpatialNavService);
    document.documentElement.classList.add('keyboard-modality');
    const { page, behind, item } = stack();
    behind.focus();
    expect(document.activeElement).toBe(item);
    page.focus();
    expect(document.activeElement).toBe(item);
  });

  it('lets an overlay hand focus back to its opener, and leaves pointer focus alone', () => {
    TestBed.inject(TvSpatialNavService);
    const { page, behind } = stack();
    behind.focus();
    expect(document.activeElement).toBe(behind);
    document.documentElement.classList.add('keyboard-modality');
    restoreOpenerFocus(page);
    expect(document.activeElement).toBe(page);
  });
});
