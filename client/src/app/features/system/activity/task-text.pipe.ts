import { Pipe, PipeTransform, inject } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { translatePlural } from '../../../core/pipes/translate-plural.pipe';
import type { TaskText } from '../../../core/models/task';

const TIME_PARAMS = new Set(['at', 'until']);

/** Renders a server `{key, params}` text: instants become a local time, a `task` param a kind label.
 *  Impure so it follows a live language switch. */
@Pipe({ name: 'taskText', pure: false })
export class TaskTextPipe implements PipeTransform {
  private readonly translate = inject(TranslateService);

  transform(text: TaskText | null | undefined): string {
    if (!text) return '';
    const params: Record<string, string | number> = {};
    for (const [name, value] of Object.entries(text.params ?? {})) {
      if (TIME_PARAMS.has(name) && typeof value === 'string') {
        const d = new Date(value);
        params[name] = Number.isNaN(d.getTime()) ? value : d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
      } else if (name === 'task' && typeof value === 'string') {
        params[name] = this.translate.instant(`tasks.kind.${value}`);
      } else {
        params[name] = value;
      }
    }
    return typeof params['count'] === 'number'
      ? translatePlural(this.translate, text.key, params['count'], params)
      : this.translate.instant(text.key, params);
  }
}
