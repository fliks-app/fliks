import { Component, computed, inject } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { map } from 'rxjs';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { DataTableComponent } from '../../shared/components/data-table/data-table';
import { QueueListComponent } from './queue-list';
import type { TableRow } from '../../shared/components/data-table/data-table.types';
import { isMediaKind, mediaDetailLink } from '../../core/media-kinds';
import {
  HISTORY_ACTIONS,
  HISTORY_COLUMNS,
  HISTORY_FILTERS,
  HISTORY_LIST_ACTIONS,
  HISTORY_URL,
  REFRESH_ON,
} from './acquisition-queue.config';

/** The core-owned queue and history of every download provider (`route.data.view`). */
@Component({
  selector: 'app-acquisition-queue',
  imports: [TranslatePipe, DataTableComponent, LucideDynamicIcon, QueueListComponent],
  templateUrl: './acquisition-queue.html',
})
export class AcquisitionQueueComponent {
  protected readonly icons = icons;

  private readonly router = inject(Router);

  private readonly route = inject(ActivatedRoute);

  protected readonly isHistory = this.route.snapshot.data['view'] === 'history';
  /** `?mediaId=` narrows both lists to one title; anything but an id is ignored. */
  private readonly mediaId = toSignal(this.route.queryParamMap.pipe(map((q) => q.get('mediaId'))), {
    initialValue: this.route.snapshot.queryParamMap.get('mediaId'),
  });
  protected readonly fixedParams = computed((): Record<string, string> => {
    const id = this.mediaId() ?? '';
    return /^\d+$/.test(id) ? { mediaId: id } : {};
  });
  protected readonly historyUrl = HISTORY_URL;
  protected readonly historyColumns = HISTORY_COLUMNS;
  protected readonly historyFilters = HISTORY_FILTERS;
  protected readonly historyActions = HISTORY_ACTIONS;
  protected readonly historyListActions = HISTORY_LIST_ACTIONS;
  protected readonly refreshOn = REFRESH_ON;
  protected clearMedia(): void {
    void this.router.navigate([], { queryParams: { mediaId: null }, queryParamsHandling: 'merge', replaceUrl: true });
  }

  /** The title cell opens the row's media page; no media type, no link. */
  protected readonly resolveAction = (
    actionId: string,
    row: TableRow,
  ): (() => void) | undefined => {
    const type = row['mediaType'];
    if (actionId !== 'table.open-media' || row['mediaId'] == null || !isMediaKind(type)) {
      return undefined;
    }
    const url = mediaDetailLink(type, String(row['mediaId'])).join('/');
    return () => {
      void this.router.navigateByUrl(url);
    };
  };
}
