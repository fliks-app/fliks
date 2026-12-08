import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { TaskTextPipe } from './task-text.pipe';

const EN = {
  not_found: { title: 'Page not found' },
  tasks: {
    kind: { Backup: 'Create a backup' },
    wait: { retry_at: 'Retry at {{at}}', after: 'After {{task}}' },
    step: { finalising_one: 'Finalizing {{count}} item', finalising_other: 'Finalizing {{count}} items' },
    error: { worker: { io: 'A read or write failed during the job. {{reason}}' } },
  },
};

function pipe(): TaskTextPipe {
  TestBed.configureTestingModule({
    providers: [
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of(EN) } } }),
    ],
  });
  return TestBed.runInInjectionContext(() => new TaskTextPipe());
}

describe('TaskTextPipe', () => {
  it('renders an empty text as an empty string', () => {
    expect(pipe().transform(null)).toBe('');
  });

  it('turns an instant param into a local time', () => {
    const at = '2026-12-02T10:30:00Z';
    const expected = new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    expect(pipe().transform({ key: 'tasks.wait.retry_at', params: { at } })).toBe(`Retry at ${expected}`);
  });

  it('keeps an unparsable instant as it came', () => {
    expect(pipe().transform({ key: 'tasks.wait.retry_at', params: { at: 'soon' } })).toBe('Retry at soon');
  });

  it('turns a task param into the kind label', () => {
    expect(pipe().transform({ key: 'tasks.wait.after', params: { task: 'Backup' } })).toBe('After Create a backup');
  });

  it('picks the plural form from a numeric count', () => {
    const p = pipe();
    expect(p.transform({ key: 'tasks.step.finalising', params: { count: 1 } })).toBe('Finalizing 1 item');
    expect(p.transform({ key: 'tasks.step.finalising', params: { count: 3 } })).toBe('Finalizing 3 items');
  });

  it('leaves the reason of a worker error untouched', () => {
    const reason = 'open /media/a.mkv: permission denied';
    expect(pipe().transform({ key: 'tasks.error.worker.io', params: { reason } })).toBe(
      `A read or write failed during the job. ${reason}`,
    );
  });

  it('shows a key that names a namespace as the text itself', () => {
    expect(pipe().transform({ key: 'not_found' })).toBe('not_found');
  });
});
