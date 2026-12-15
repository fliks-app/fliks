import { Component, inject, input, output } from '@angular/core';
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

  readonly rows = input.required<ProviderRow[]>();
  readonly disabled = input<ReadonlySet<string> | null>(null);
  readonly emptyText = input('');
  readonly move = output<{ from: number; to: number }>();
  readonly toggle = output<{ namespace: string; on: boolean }>();
}
