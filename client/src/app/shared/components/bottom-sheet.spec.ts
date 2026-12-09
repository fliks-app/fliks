import { Component, ElementRef, provideZonelessChangeDetection, signal, viewChild } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { BottomSheetComponent } from './bottom-sheet';
import { scrolledBetween } from './sheet-drag';
import { DismissableStackService } from '../../core/services/dismissable-stack.service';
import { TvService } from '../../core/services/tv.service';

function sheetWithList() {
  const sheet = document.createElement('div');
  const list = document.createElement('div');
  const row = document.createElement('button');
  list.appendChild(row);
  sheet.appendChild(list);
  return { sheet, list, row };
}

describe('scrolledBetween', () => {
  it('is false when neither the sheet nor an inner list is scrolled', () => {
    const { sheet, row } = sheetWithList();
    expect(scrolledBetween(row, sheet)).toBe(false);
  });

  it('sees an inner list scrolled down while the sheet itself is at its top', () => {
    const { sheet, list, row } = sheetWithList();
    Object.defineProperty(list, 'scrollTop', { value: 120 });
    expect(scrolledBetween(row, sheet)).toBe(true);
  });

  it('ignores scrolled containers outside the sheet', () => {
    const { sheet, row } = sheetWithList();
    const page = document.createElement('div');
    page.appendChild(sheet);
    Object.defineProperty(page, 'scrollTop', { value: 500 });
    expect(scrolledBetween(row, sheet)).toBe(false);
  });
});

@Component({
  imports: [BottomSheetComponent],
  template: `
    <app-bottom-sheet [open]="open()" [fullHeight]="full()" [aboveDock]="dock()">
      <div #list style="overflow-y: auto">
        <button #row type="button" aria-current="true">current</button>
      </div>
    </app-bottom-sheet>
  `,
})
class SheetHost {
  readonly open = signal(false);
  readonly full = signal(false);
  readonly dock = signal(false);
  readonly list = viewChild.required<ElementRef<HTMLElement>>('list');
  readonly row = viewChild.required<ElementRef<HTMLElement>>('row');
  readonly sheet = viewChild.required(BottomSheetComponent);
}

describe('BottomSheetComponent: scroll to the current choice', () => {
  it('scrolls the list to the selected row on open without moving focus', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: DismissableStackService, useValue: { push: () => {}, remove: () => {} } },
      ],
    });
    const fixture = TestBed.createComponent(SheetHost);
    fixture.detectChanges();
    const list = fixture.componentInstance.list().nativeElement;
    const row = fixture.componentInstance.row().nativeElement;
    const box = (top: number, height: number) => ({ top, bottom: top + height, height }) as DOMRect;
    Object.defineProperties(list, { clientHeight: { value: 300 }, scrollHeight: { value: 1000 } });
    list.getBoundingClientRect = () => box(100, 300);
    row.getBoundingClientRect = () => box(700, 40);
    const scrollTo = vi.fn();
    list.scrollTo = scrollTo as unknown as typeof list.scrollTo;

    fixture.componentInstance.open.set(true);
    fixture.detectChanges();
    await fixture.whenStable();

    expect(scrollTo).toHaveBeenCalledWith({ top: 470, behavior: 'instant' });
    expect(document.activeElement).not.toBe(row);
  });

  it('dims only the page above a sheet resting on the dock', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: DismissableStackService, useValue: { push: () => {}, remove: () => {} } },
      ],
    });
    const fixture = TestBed.createComponent(SheetHost);
    fixture.componentInstance.dock.set(true);
    fixture.componentInstance.open.set(true);
    fixture.detectChanges();
    await fixture.whenStable();

    const scrims = fixture.nativeElement.querySelectorAll('.bottom-sheet-backdrop') as NodeListOf<HTMLElement>;
    const sheet = fixture.nativeElement.querySelector('[data-tv-modal]') as HTMLElement;
    expect(scrims.length).toBe(1);
    expect(scrims[0].classList).toContain('sheet-dock-scrim');
    expect(scrims[0].nextElementSibling).toBe(sheet);
  });

  it('scopes D-pad navigation to the open sheet', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: DismissableStackService, useValue: { push: () => {}, remove: () => {} } },
      ],
    });
    const fixture = TestBed.createComponent(SheetHost);
    fixture.componentInstance.open.set(true);
    fixture.detectChanges();
    await fixture.whenStable();

    const modal = fixture.nativeElement.querySelector('[data-tv-modal]') as HTMLElement;
    expect(modal.contains(fixture.componentInstance.row().nativeElement)).toBe(true);
  });
});

describe('BottomSheetComponent: page cover', () => {
  async function host(tv: boolean, full: boolean) {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => tv } },
        { provide: DismissableStackService, useValue: { push: () => {}, remove: () => {} } },
      ],
    });
    const fixture = TestBed.createComponent(SheetHost);
    fixture.componentInstance.full.set(full);
    fixture.componentInstance.open.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    return fixture;
  }
  const covers = () => document.documentElement.classList.contains('sheet-covers');

  it('hides the page while a full-height sheet is open on TV and restores it on close', async () => {
    const fixture = await host(true, true);
    expect(covers()).toBe(true);
    fixture.componentInstance.open.set(false);
    fixture.detectChanges();
    await fixture.whenStable();
    expect(covers()).toBe(false);
  });

  it('leaves the page alone off TV or for a regular sheet', async () => {
    await host(false, true);
    expect(covers()).toBe(false);
    TestBed.resetTestingModule();
    await host(true, false);
    expect(covers()).toBe(false);
  });
});

describe('BottomSheetComponent: drag from the handle', () => {
  it('drags the sheet down from the title even when its list is scrolled', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: DismissableStackService, useValue: { push: () => {}, remove: () => {} } },
      ],
    });
    const fixture = TestBed.createComponent(SheetHost);
    fixture.componentInstance.open.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    const sheet = fixture.componentInstance.sheet();
    const el = sheet.sheet()!.nativeElement;
    Object.defineProperty(el, 'scrollTop', { value: 200 });
    const handle = el.querySelector('[data-sheet-handle]')!;
    const touch = (y: number) => ({ target: handle, touches: [{ clientY: y }], preventDefault: () => {} }) as unknown as TouchEvent;

    sheet.onTouchStart(touch(100));
    sheet.onTouchMove(touch(160));

    expect(sheet.dragOffset()).toBe(60);
  });
});

@Component({
  imports: [BottomSheetComponent],
  template: `
    <app-bottom-sheet [open]="outer()">
      @if (inner()) {
        <app-bottom-sheet [open]="true" />
      }
    </app-bottom-sheet>
  `,
})
class NestedSheetsHost {
  readonly outer = signal(true);
  readonly inner = signal(true);
}

describe('BottomSheetComponent: page scroll lock', () => {
  it('unlocks the page when a nested sheet is torn down after its parent closed', () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: DismissableStackService, useValue: { push: () => {}, remove: () => {} } },
      ],
    });
    const fixture = TestBed.createComponent(NestedSheetsHost);
    fixture.detectChanges();
    expect(document.body.style.overflow).toBe('hidden');

    fixture.componentInstance.outer.set(false);
    fixture.detectChanges();
    fixture.componentInstance.inner.set(false);
    fixture.detectChanges();

    expect(document.body.style.overflow).toBe('');
  });
});

describe('BottomSheetComponent: toast offset', () => {
  async function host(dock: boolean) {
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: TvService, useValue: { isTv: () => false } },
        { provide: DismissableStackService, useValue: { push: () => {}, remove: () => {} } },
      ],
    });
    const fixture = TestBed.createComponent(SheetHost);
    fixture.componentInstance.dock.set(dock);
    fixture.componentInstance.open.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    return fixture;
  }
  const sheetTop = () => document.documentElement.style.getPropertyValue('--sheet-top');

  it('publishes the panel height while open and clears it on destroy', async () => {
    const fixture = await host(false);
    expect(sheetTop()).toBe('calc(0px)');
    fixture.destroy();
    expect(sheetTop()).toBe('');
  });

  it('adds the dock for a sheet resting on it', async () => {
    const fixture = await host(true);
    expect(sheetTop()).toBe('calc(var(--dock-h, 0px) + 0px)');
    fixture.destroy();
  });
});
