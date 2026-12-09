import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { TasksApiService } from '../../../../core/services/api/tasks-api.service';
import type { TaskRow } from '../../../../core/models/task';
import { ActivityHistoryComponent } from './activity-history';

const root = { id: 1, rootId: 1, state: 'done', childCount: 1, can: {}, createdAt: '2026-12-08T17:00:00Z' } as unknown as TaskRow;
const child = { id: 2, rootId: 1, parentId: 1, state: 'failed', can: {}, createdAt: '2026-12-08T17:00:00Z' } as unknown as TaskRow;

describe('ActivityHistoryComponent', () => {
  it('keeps the rows of an open group while a refresh fetches them again', async () => {
    let release: (v: unknown) => void = () => undefined;
    const api = {
      list: vi.fn().mockResolvedValue({ data: [root], total: 1, counts: {} }),
      children: vi.fn().mockResolvedValueOnce({ data: [child] }).mockReturnValue(new Promise((r) => (release = r))),
    };
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
        { provide: TasksApiService, useValue: api },
      ],
    });
    const fixture = TestBed.createComponent(ActivityHistoryComponent);
    const view = fixture.componentInstance as unknown as {
      toggleChildren(r: TaskRow): void;
      children(): ReadonlyMap<number, TaskRow[]>;
    };
    await fixture.whenStable();
    view.toggleChildren(root);
    await fixture.whenStable();
    expect(view.children().get(1)).toEqual([child]);

    fixture.componentRef.setInput('reloadKey', 1);
    fixture.detectChanges();
    await vi.waitFor(() => expect(api.children).toHaveBeenCalledTimes(2));
    expect(view.children().get(1)).toEqual([child]);

    release({ data: [] });
    await vi.waitFor(() => expect(view.children().get(1)).toEqual([]));
  });
});
