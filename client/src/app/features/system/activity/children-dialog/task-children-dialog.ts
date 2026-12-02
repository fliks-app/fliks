import { Component, ElementRef, inject, signal, viewChild } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { TranslatePipe } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../../../core/pipes/translate-plural.pipe';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { TasksApiService } from '../../../../core/services/api/tasks-api.service';
import type { TaskRow } from '../../../../core/models/task';
import { TaskActionsService } from '../task-actions.service';
import { TaskRowComponent } from '../task-row/task-row';
import { TaskTextPipe } from '../task-text.pipe';

const PAGE = 25;

/** Every child of a task, in the server's order, with the row actions; the native dialog traps focus and returns it to the opener. */
@Component({
  selector: 'app-task-children-dialog',
  imports: [TranslatePipe, TranslatePluralPipe, TaskTextPipe, LucideDynamicIcon, TaskRowComponent],
  templateUrl: './task-children-dialog.html',
})
export class TaskChildrenDialogComponent {
  protected readonly icons = icons;
  protected readonly actions = inject(TaskActionsService);
  private readonly api = inject(TasksApiService);

  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  protected readonly parent = signal<TaskRow | null>(null);
  protected readonly rows = signal<TaskRow[]>([]);
  protected readonly total = signal(0);
  protected readonly loading = signal(false);

  constructor() {
    this.actions.done.pipe(takeUntilDestroyed()).subscribe(() => {
      if (this.parent()) void this.load(true);
    });
  }

  open(task: TaskRow) {
    this.parent.set(task);
    this.rows.set([]);
    this.total.set(0);
    void this.load(true);
    this.dialog().nativeElement.showModal();
  }

  protected close() {
    this.dialog().nativeElement.close();
    this.parent.set(null);
  }

  protected more() {
    void this.load(false);
  }

  private async load(reset: boolean) {
    const parent = this.parent();
    if (!parent) return;
    this.loading.set(true);
    try {
      const shown = reset ? Math.max(PAGE, this.rows().length) : this.rows().length;
      const page = reset ? 1 : Math.floor(shown / PAGE) + 1;
      const res = await this.api.children(parent.id, page, reset ? Math.min(100, shown) : PAGE);
      this.rows.set(reset ? res.data : [...this.rows(), ...res.data]);
      this.total.set(res.total);
      this.actions.refreshed();
    } catch {
      // the global interceptor shows the error
    } finally {
      this.loading.set(false);
    }
  }
}
