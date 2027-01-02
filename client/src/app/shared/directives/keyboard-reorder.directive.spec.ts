import { Component, provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { CdkDrag, CdkDragHandle, CdkDropList } from '@angular/cdk/drag-drop';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DismissableStackService } from '../../core/services/dismissable-stack.service';
import { TvService } from '../../core/services/tv.service';
import { KeyboardReorderDirective, type ReorderEvent } from './keyboard-reorder.directive';

abstract class Host {
  readonly items = signal(['a', 'b', 'c']);
  readonly moves: ReorderEvent[] = [];
  readonly pinned = signal('');
  readonly busy = signal(false);
  move(e: ReorderEvent) {
    this.moves.push(e);
    const list = [...this.items()];
    list.splice(e.currentIndex, 0, ...list.splice(e.previousIndex, 1));
    this.items.set(list);
  }
  remove(i: number) {
    this.items.set(this.items().filter((_, k) => k !== i));
  }
}

@Component({
  imports: [KeyboardReorderDirective, CdkDropList, CdkDrag],
  template: `<div cdkDropList cdkDropListOrientation="horizontal" appKeyboardReorder removable (moved)="move($event)" (removed)="remove($event)">
    @for (i of items(); track i) {
      <div cdkDrag><button data-reorder-handle>{{ i }}</button></div>
    }
  </div>`,
})
class Bar extends Host {}

@Component({
  imports: [KeyboardReorderDirective, CdkDropList, CdkDrag, CdkDragHandle],
  template: `<div cdkDropList appKeyboardReorder (moved)="move($event)">
    @for (i of items(); track i) {
      <div cdkDrag>
        <a href="#">{{ i }}</a>
        @if (i !== pinned()) {
          <button cdkDragHandle [attr.aria-disabled]="busy()">{{ i }}</button>
        }
      </div>
    }
  </div>`,
})
class Rows extends Host {}

describe('KeyboardReorderDirective', () => {
  beforeEach(() => {
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    Element.prototype.animate = vi.fn(() => ({ cancel: vi.fn() })) as unknown as Element['animate'];
    Element.prototype.scrollIntoView = vi.fn();
  });

  function setup<T extends Host>(type: new () => T, isTv = true) {
    TestBed.configureTestingModule({
      providers: [provideZonelessChangeDetection(), { provide: TvService, useValue: { isTv: signal(isTv) } }],
    });
    const f = TestBed.createComponent(type);
    document.body.replaceChildren(f.nativeElement);
    f.detectChanges();
    const press = async (key: string, init: KeyboardEventInit = {}) => {
      const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init });
      (document.activeElement as HTMLElement).dispatchEvent(e);
      await f.whenStable();
      return e;
    };
    const buttons = () => Array.from(f.nativeElement.querySelectorAll('button') as NodeListOf<HTMLButtonElement>);
    const held = () => f.nativeElement.querySelector('.reorder-held, .reorder-held-y') as HTMLElement | null;
    return { f, host: f.componentInstance as T, press, buttons, held };
  }

  it('moves a row with up and down, and saves once on the second Enter', async () => {
    const { host, press, buttons, held } = setup(Rows);
    buttons()[0].focus();
    expect((await press('Enter')).defaultPrevented).toBe(true);
    expect(held()).not.toBeNull();
    await press('ArrowDown');
    await press('ArrowDown');
    expect((await press('ArrowDown')).defaultPrevented).toBe(true);
    expect(host.moves).toEqual([]);
    await press('Enter');
    expect(host.moves).toEqual([{ previousIndex: 0, currentIndex: 2 }]);
    expect(host.items()).toEqual(['b', 'c', 'a']);
    expect(held()).toBeNull();
    expect(document.activeElement).toBe(buttons()[2]);
    expect((await press('ArrowUp')).defaultPrevented).toBe(false);
  });

  it('puts the row back on Back, Escape or a lost focus', async () => {
    const { host, press, buttons, held } = setup(Rows);
    const stack = TestBed.inject(DismissableStackService);
    const leave = [() => stack.dismissTop(), () => press('Escape'), () => buttons()[2].focus()];
    for (const go of leave) {
      buttons()[0].focus();
      await press('Enter');
      await press('ArrowDown');
      await go();
      expect(held()).toBeNull();
      expect(stack.hasAny()).toBe(false);
    }
    expect(host.moves).toEqual([]);
    expect(host.items()).toEqual(['a', 'b', 'c']);
  });

  it('never crosses a row without a handle', async () => {
    const { host, press, buttons } = setup(Rows);
    host.pinned.set('a');
    await new Promise((r) => setTimeout(r));
    buttons()[1].focus();
    for (const key of ['Enter', 'ArrowUp', 'ArrowUp', 'Enter']) await press(key);
    expect(host.items()).toEqual(['a', 'c', 'b']);
  });

  it('leaves the other controls of a row, a busy list and a held key alone', async () => {
    const { f, host, press, buttons, held } = setup(Rows);
    (f.nativeElement.querySelector('a') as HTMLElement).focus();
    expect((await press('Enter')).defaultPrevented).toBe(false);
    buttons()[0].focus();
    await press('Enter', { repeat: true });
    expect(held()).toBeNull();
    host.busy.set(true);
    await f.whenStable();
    await press('Enter');
    expect(held()).toBeNull();
  });

  it('takes a pointer click on TV only', async () => {
    const tv = setup(Rows);
    tv.buttons()[0].click();
    await tv.press('ArrowDown');
    tv.buttons()[0].click();
    expect(tv.host.items()).toEqual(['b', 'a', 'c']);
    TestBed.resetTestingModule();
    const desktop = setup(Rows, false);
    desktop.buttons()[0].click();
    expect(desktop.held()).toBeNull();
  });

  it('slides a row from where it was on screen when the page scrolls with it', async () => {
    const { f, press, buttons } = setup(Rows);
    let scrolled = 0;
    const rows = Array.from(f.nativeElement.querySelectorAll('.cdk-drag') as NodeListOf<HTMLElement>);
    rows.forEach((row, i) => {
      Object.defineProperties(row, { offsetTop: { value: i * 100 }, offsetHeight: { value: 100 } });
      row.getBoundingClientRect = () => new DOMRect(0, i * 100 - scrolled + (Number.parseFloat(row.style.transform.slice(11)) || 0), 9, 100);
    });
    Element.prototype.scrollIntoView = vi.fn(() => (scrolled = 100));
    buttons()[0].focus();
    await press('Enter');
    await press('ArrowDown');
    const animate = vi.mocked(Element.prototype.animate);
    expect(rows[0].style.transform).toBe('translateY(100px)');
    expect(animate.mock.contexts).not.toContain(rows[0]);
    expect(animate.mock.contexts).toContain(rows[1]);
    expect(animate.mock.calls[0][0]).toEqual([
      { transform: 'translate(0px, 200px) translateY(-100px)' },
      { transform: 'translate(0px, 0px) translateY(-100px)' },
    ]);
  });

  it('moves along a horizontal list, and removes the item over the trash', async () => {
    const { host, press, buttons } = setup(Bar);
    buttons()[2].focus();
    for (const key of ['Enter', 'ArrowUp', 'ArrowLeft', 'Enter']) await press(key);
    expect(host.items()).toEqual(['a', 'c', 'b']);
    buttons()[1].focus();
    for (const key of ['Enter', 'ArrowRight', 'ArrowRight', 'Enter']) await press(key);
    expect(host.items()).toEqual(['a', 'b']);
    expect(document.activeElement).toBe(buttons()[1]);
  });
});
