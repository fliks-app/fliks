import { Injectable, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { TasksApiService } from '../../../core/services/api/tasks-api.service';
import { serverMessage } from '../../../core/utils/server-message';
import type { TaskRow } from '../../../core/models/task';
import type { TaskActionEvent } from './task-row/task-row';

/** Runs a row action and keeps its button busy until the next refresh (`refreshed()` ends it). */
@Injectable({ providedIn: 'root' })
export class TaskActionsService {
  private readonly api = inject(TasksApiService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);

  readonly busy = signal<ReadonlySet<number>>(new Set());
  /** Emits after an action went through: pages reload. */
  readonly done = new Subject<void>();

  async run({ task, action }: TaskActionEvent): Promise<void> {
    if (action === 'stop' && !(await this.confirmStop(task))) return;
    this.busy.update((s) => new Set(s).add(task.id));
    try {
      await this.api.act(task.id, action);
      this.done.next();
    } catch (err: unknown) {
      this.release(task.id);
      void this.confirmation.alert({
        title: this.translate.instant('common.error'),
        message: serverMessage(err, this.translate, 'activity_page.action_failed'),
        variant: 'danger',
      });
    }
  }

  /** Called once the page showed fresh data. */
  refreshed(): void {
    if (this.busy().size) this.busy.set(new Set());
  }

  private release(id: number) {
    this.busy.update((s) => {
      const next = new Set(s);
      next.delete(id);
      return next;
    });
  }

  private confirmStop(task: TaskRow): Promise<boolean> {
    const name = this.translate.instant(task.label.key, task.label.params);
    const note = task.stopNote ? this.translate.instant(task.stopNote.key, task.stopNote.params) : this.translate.instant('activity_page.stop_note_default');
    return this.confirmation.confirm({
      title: this.translate.instant('activity_page.stop_title', { name }),
      message: note,
      confirmLabel: this.translate.instant('activity_page.action.stop'),
      variant: 'danger',
    });
  }
}
