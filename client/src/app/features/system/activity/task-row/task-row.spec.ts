import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { TaskRowComponent } from './task-row';
import type { TaskRow } from '../../../../core/models/task';

describe('TaskRowComponent watch origin', () => {
  it('passes the watched folder to the origin translation', () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideRouter([]),
        provideTranslateService({
          lang: 'en',
          loader: {
            provide: TranslateLoader,
            useValue: { getTranslation: () => of({ activity_page: { origin: { watch: 'Watched · {{folder}}' } } }) },
          },
        }),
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
      origin: { kind: 'watch', ref: { libraryId: 1, folderId: 2, path: '/media/films' } },
    } as unknown as TaskRow);
    fixture.detectChanges();
    expect((fixture.nativeElement as HTMLElement).textContent).toContain('Watched · /media/films');
  });
});
