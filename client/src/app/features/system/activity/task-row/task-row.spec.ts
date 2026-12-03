import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { TaskRowComponent } from './task-row';
import type { TaskRow } from '../../../../core/models/task';

const EN = {
  activity_page: {
    origin: { watch: 'Watched · {{folder}}' },
    retried_automatically: 'resumed automatically · view',
    imported_finalising: 'Imported · finalizing paused',
    previous_attempt_failed: 'Previous attempt failed:',
  },
  tasks: { error: { worker: { io: 'A read or write failed during the job. {{reason}}' } } },
};

function mount(patch: Partial<TaskRow>): HTMLElement {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of(EN) } } }),
    ],
  });
  const fixture = TestBed.createComponent(TaskRowComponent);
  fixture.componentRef.setInput('task', {
    id: 1,
    kind: 'WatchSync',
    category: 'library',
    label: { key: 'x' },
    state: 'running',
    held: false,
    rootId: 1,
    exempt: false,
    attempt: 1,
    priority: 0,
    failedDescendants: 0,
    activeDescendants: 0,
    childCount: 0,
    createdAt: '2026-12-02T00:00:00Z',
    can: { stop: false, pause: false, resume: false, prioritize: false, retry: false, interrupt: false },
    ...patch,
  } as unknown as TaskRow);
  fixture.detectChanges();
  return fixture.nativeElement as HTMLElement;
}

const render = (patch: Partial<TaskRow>) => mount(patch).textContent ?? '';

describe('TaskRowComponent', () => {
  it('passes the watched folder to the origin translation', () => {
    const text = render({ origin: { kind: 'watch', ref: { libraryId: 1, folderId: 2, path: '/media/films' } } });
    expect(text).toContain('Watched · /media/films');
  });

  it('shows the automatic replay note for a replayed plugin import', () => {
    expect(render({ state: 'failed', retriedBy: 2, origin: { kind: 'download' } })).toContain('resumed automatically');
  });

  it('does not show it after a manual retry', () => {
    expect(render({ state: 'failed', retriedBy: 2, origin: { kind: 'scheduled' } })).not.toContain('resumed automatically');
  });

  it('shows the finalising note from the server held flag', () => {
    expect(render({ held: true })).toContain('Imported · finalizing paused');
  });

  it('hides the finalising note when the server does not hold the row', () => {
    expect(render({ held: false })).not.toContain('Imported · finalizing paused');
  });

  it('labels a queued retry error as the previous attempt and dates it by creation', () => {
    const text = render({
      state: 'queued',
      attempt: 2,
      startedAt: '2026-12-02T06:29:00Z',
      lastError: { key: 'boom' },
      origin: { kind: 'system' },
    });
    expect(text).toContain('Previous attempt failed: boom');
    expect(text).toContain('activity_page.created_at');
  });

  it('draws no indeterminate bar for a running task without a total', () => {
    expect(mount({ state: 'running' }).querySelector('progress')).toBeNull();
  });

  it('renders a worker error with its readable reason', () => {
    const text = render({
      state: 'failed',
      error: { key: 'tasks.error.worker.io', params: { reason: 'permission denied' } },
    });
    expect(text).toContain('A read or write failed during the job. permission denied');
  });
});
