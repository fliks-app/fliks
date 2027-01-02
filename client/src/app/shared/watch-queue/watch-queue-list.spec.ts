import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { initialOverlayFocus } from '../../core/services/focusable.constants';
import { TvService } from '../../core/services/tv.service';
import { WatchQueueService } from '../../core/services/watch-queue.service';
import { WatchQueueListComponent } from './watch-queue-list';

const row = (itemId: number, title: string) => ({ itemId, media: { id: itemId * 10, title }, episode: null, progressPercent: 0 });
const ROWS = [row(1, 'A'), row(2, 'B'), row(3, 'C')];

async function setup(only: number[] | null = null) {
  const queue = { rows: signal(ROWS), reorder: vi.fn(), remove: vi.fn() };
  TestBed.configureTestingModule({
    providers: [
      provideTranslateService(),
      { provide: WatchQueueService, useValue: queue },
      { provide: TvService, useValue: { isTv: signal(true) } },
    ],
  });
  const fixture = TestBed.createComponent(WatchQueueListComponent);
  fixture.componentRef.setInput('only', only);
  await fixture.whenStable();
  return { fixture, queue };
}

const titles = (f: ComponentFixture<unknown>) =>
  [...(f.nativeElement as HTMLElement).querySelectorAll('li .truncate')].map((e) => e.textContent);
const press = async (f: ComponentFixture<unknown>, label: string, index: number) => {
  const button = (f.nativeElement as HTMLElement).querySelectorAll<HTMLElement>(`[aria-label="${label}"]`)[index];
  button.focus();
  button.click();
  await f.whenStable();
};

const keys = async (f: ComponentFixture<unknown>, index: number, ...names: string[]) => {
  (f.nativeElement as HTMLElement).querySelectorAll<HTMLElement>('[cdkDragHandle]')[index].focus();
  for (const key of names) {
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    await f.whenStable();
  }
};

describe('WatchQueueListComponent', () => {
  it('removes a row at once and leaves the focus on the next one', async () => {
    const { fixture, queue } = await setup();
    document.body.appendChild(fixture.nativeElement);
    await press(fixture, 'queue.remove', 1);
    expect(titles(fixture)).toEqual(['A', 'C']);
    expect(queue.remove).toHaveBeenCalledWith(ROWS[1]);
    expect(document.activeElement).toBe(fixture.nativeElement.querySelectorAll('[aria-label="queue.remove"]')[1]);
  });

  it('shows the row again when the server refuses', async () => {
    const { fixture, queue } = await setup();
    await press(fixture, 'queue.remove', 0);
    queue.rows.set([...ROWS]);
    await fixture.whenStable();
    expect(titles(fixture)).toEqual(['A', 'B', 'C']);
  });

  it('sends the whole order, a row not shown keeping its place', async () => {
    const { fixture, queue } = await setup([1, 3]);
    document.body.appendChild(fixture.nativeElement);
    expect(titles(fixture)).toEqual(['A', 'C']);
    await keys(fixture, 0, 'Enter', 'ArrowDown', 'Enter');
    expect(queue.reorder).toHaveBeenCalledWith([3, 2, 1]);
    expect(titles(fixture)).toEqual(['C', 'A']);
  });

  it('opens on the first title, not on its handle', async () => {
    const { fixture } = await setup();
    expect(initialOverlayFocus(fixture.nativeElement)?.textContent).toContain('A');
  });

  it('ignores a move past either end', async () => {
    const { fixture, queue } = await setup();
    document.body.appendChild(fixture.nativeElement);
    await keys(fixture, 0, 'Enter', 'ArrowUp', 'Enter');
    await keys(fixture, 2, 'Enter', 'ArrowDown', 'Enter');
    expect(queue.reorder).not.toHaveBeenCalled();
  });
});
