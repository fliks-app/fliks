import { Component, Injector, afterNextRender, inject, input, output } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { CdkDrag, CdkDragHandle, CdkDragPlaceholder, CdkDropList, moveItemInArray } from '@angular/cdk/drag-drop';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { TvService } from '../../../core/services/tv.service';
import { DropListSettleDirective } from '../../directives/drop-list-settle.directive';

export interface ProviderRow {
  namespace: string;
  name: string;
}

/** `items` in the stored order; the ones it does not name follow, in their own order. */
export function ranked<T>(items: T[], stored: string[], key: (t: T) => string = (t) => t as string): T[] {
  const rank = (t: T) => {
    const i = stored.indexOf(key(t));
    return i < 0 ? Number.MAX_SAFE_INTEGER : i;
  };
  return items.map((t, i) => ({ t, i })).sort((a, b) => rank(a.t) - rank(b.t) || a.i - b.i).map((x) => x.t);
}

/** `stored` with the `shown` namespaces moved `from` to `to`; the slots of namespaces not shown keep their place. */
export function moveInOrder(stored: string[], shown: string[], from: number, to: number): string[] | null {
  if (from === to || to < 0 || to >= shown.length) return null;
  const names = [...shown];
  moveItemInArray(names, from, to);
  const set = new Set(names);
  const base = [...stored, ...shown.filter((n) => !stored.includes(n))];
  return base.map((n) => (set.has(n) ? names.shift()! : n));
}

/** Draggable provider list (up/down buttons on TV); an on/off toggle when `disabled` is given. */
@Component({
  selector: 'app-provider-order',
  imports: [TranslatePipe, CdkDropList, DropListSettleDirective, CdkDrag, CdkDragHandle, CdkDragPlaceholder, LucideDynamicIcon],
  templateUrl: './provider-order.html',
})
export class ProviderOrderComponent {
  protected readonly icons = icons;
  protected readonly tv = inject(TvService);
  private readonly injector = inject(Injector);

  readonly rows = input.required<ProviderRow[]>();
  readonly disabled = input<ReadonlySet<string> | null>(null);
  readonly emptyText = input('');
  readonly move = output<{ from: number; to: number }>();
  readonly toggle = output<{ namespace: string; on: boolean }>();

  /** The edge buttons stay focusable so the D-pad keeps its place; the re-render moves the row, so focus is put back. */
  protected step(e: Event, from: number, to: number): void {
    if (to < 0 || to >= this.rows().length) return;
    const button = e.currentTarget as HTMLElement;
    this.move.emit({ from, to });
    afterNextRender(() => button.focus(), { injector: this.injector });
  }
}
