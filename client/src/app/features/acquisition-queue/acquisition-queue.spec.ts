import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, convertToParamMap } from '@angular/router';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { BehaviorSubject, of } from 'rxjs';
import { vi } from 'vitest';
import { By } from '@angular/platform-browser';
import { AppResumeService } from '../../core/services/app-resume.service';
import { SseService } from '../../core/services/sse.service';
import { AcquisitionQueueComponent } from './acquisition-queue';
import { QueueListComponent } from './queue-list';

function setup(view: 'queue' | 'history', query: Record<string, string> = {}) {
  const navigateByUrl = vi.fn();
  const navigate = vi.fn();
  const params = new BehaviorSubject(convertToParamMap(query));
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideHttpClient(),
      provideHttpClientTesting(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: ActivatedRoute, useValue: { snapshot: { data: { view }, queryParamMap: params.value }, queryParamMap: params } },
      { provide: Router, useValue: { navigateByUrl, navigate } },
    ],
  });
  const fixture = TestBed.createComponent(AcquisitionQueueComponent);
  fixture.detectChanges();
  return { fixture, http: TestBed.inject(HttpTestingController), navigateByUrl, navigate, params };
}

describe('AcquisitionQueueComponent', () => {
  it('groups the open rows: what needs a hand, what moves, what waits', async () => {
    const { fixture, http } = setup('queue');
    const req = http.expectOne((r) => r.url === '/api/acquisition/queue');
    expect(req.request.params.get('pageSize')).toBe('100');
    const row = (id: number, state: string) => ({ id, title: `t${id}`, state, progress: 10 });
    req.flush({ data: [row(1, 'active'), row(2, 'stalled'), row(3, 'import_failed'), row(4, 'queued'), row(5, 'importing')], total: 5, page: 1, pageSize: 100 });
    await fixture.whenStable();
    fixture.detectChanges();
    const count = (section: string, item: string) => fixture.nativeElement.querySelectorAll(`[data-testid="${section}"] ${item}`).length;
    expect(count('queue-attention', 'article')).toBe(2);
    expect(count('queue-moving', 'li')).toBe(2);
    expect(count('queue-waiting', 'li')).toBe(1);
    http.verify();
  });

  it('lists the history on the history route', () => {
    const { http } = setup('history');
    http
      .expectOne((r) => r.url === '/api/acquisition/history')
      .flush({ data: [], total: 0, page: 1, pageSize: 25 });
    http.verify();
  });

  it('narrows the history to one title from the query string, with a chip that removes the filter', async () => {
    const { fixture, http, navigate, params } = setup('history', { mediaId: '42' });
    http.expectOne((r) => r.url === '/api/acquisition/history' && r.params.get('mediaId') === '42').flush({ data: [], total: 0, page: 1, pageSize: 25 });
    const chip = fixture.nativeElement.querySelector('[data-testid="media-filter"] button') as HTMLButtonElement;
    chip.click();
    expect(navigate).toHaveBeenCalledWith([], expect.objectContaining({ queryParams: { mediaId: null } }));

    params.next(convertToParamMap({}));
    fixture.detectChanges();
    await fixture.whenStable();
    http.expectOne((r) => r.url === '/api/acquisition/history' && !r.params.has('mediaId')).flush({ data: [], total: 0, page: 1, pageSize: 25 });
    expect(fixture.nativeElement.querySelector('[data-testid="media-filter"]')).toBeNull();
  });

  it('ignores a mediaId that is not an id', () => {
    const { http } = setup('history', { mediaId: 'x' });
    http.expectOne((r) => r.url === '/api/acquisition/history' && !r.params.has('mediaId')).flush({ data: [], total: 0, page: 1, pageSize: 25 });
  });

  it('opens the media page of a history row, and nothing without a media type', () => {
    const { fixture, http, navigateByUrl } = setup('history');
    http.expectOne((r) => r.url === '/api/acquisition/history').flush({ data: [], total: 0, page: 1, pageSize: 25 });
    const resolve = (
      fixture.componentInstance as unknown as {
        resolveAction: (id: string, row: Record<string, unknown>) => (() => void) | undefined;
      }
    ).resolveAction;
    expect(resolve('table.open-media', { id: 1, mediaId: 7 })).toBeUndefined();
    resolve('table.open-media', { id: 1, mediaId: 7, mediaType: 'movie' })!();
    expect(navigateByUrl).toHaveBeenCalledWith(expect.stringContaining('7'));
  });

  it('patches the rows a provider report names and reloads on a report without rows', async () => {
    const { fixture, http } = setup('queue');
    const row = (id: number, progress: number) => ({ id, title: `t${id}`, state: 'active', progress });
    http
      .expectOne((r) => r.url === '/api/acquisition/queue')
      .flush({ data: [row(1, 10), row(2, 20)], total: 2, page: 1, pageSize: 25 });
    await fixture.whenStable();
    const list = fixture.debugElement.query(By.directive(QueueListComponent)).componentInstance as QueueListComponent;
    const sse = TestBed.inject(SseService);
    sse.queueEvents.next({ type: 'acquisition.queue', payload: { rows: [row(2, 55)] } });
    expect(list['rows']().map((r) => r.progress)).toEqual([10, 55]);
    http.verify();
    sse.queueEvents.next({ type: 'acquisition.queue', payload: { rows: null } });
    http.expectOne((r) => r.url === '/api/acquisition/queue').flush({ data: [], total: 0, page: 1, pageSize: 25 });
  });

  it('rereads the queue once back from background or offline: missed events are not replayed', async () => {
    const { fixture, http } = setup('queue');
    http.expectOne((r) => r.url === '/api/acquisition/queue').flush({ data: [{ id: 1, title: 't1', state: 'stalled', progress: 10 }], total: 1, page: 1, pageSize: 100 });
    await fixture.whenStable();
    const list = fixture.debugElement.query(By.directive(QueueListComponent)).componentInstance as QueueListComponent;
    list['openMenu'](list['rows']()[0], document.body);
    expect(list['menuRow']()?.id).toBe(1);

    TestBed.inject(AppResumeService).refresh();
    http.expectOne((r) => r.url === '/api/acquisition/queue').flush({ data: [{ id: 2, title: 't2', state: 'active', progress: 1 }], total: 1, page: 1, pageSize: 100 });
    await fixture.whenStable();
    expect(list['rows']().map((r) => r.id)).toEqual([2]);
    expect(list['menuRow']()).toBeNull();
  });

  it('rereads the queue when the server refuses an action on a row closed since', async () => {
    const { fixture, http } = setup('queue');
    http.expectOne((r) => r.url === '/api/acquisition/queue').flush({ data: [{ id: 1, title: 't1', state: 'stalled', progress: 10 }], total: 1, page: 1, pageSize: 100 });
    await fixture.whenStable();
    const list = fixture.debugElement.query(By.directive(QueueListComponent)).componentInstance as QueueListComponent;
    void list['pause'](list['rows']()[0]);
    http.expectOne('/api/acquisition/queue/1/pause').flush({ message: 'Queue entry not found' }, { status: 404, statusText: 'Not Found' });
    await vi.waitFor(() => http.expectOne((r) => r.url === '/api/acquisition/queue').flush({ data: [], total: 0, page: 1, pageSize: 100 }));
    await vi.waitFor(() => expect(list['rows']()).toEqual([]));
  });

  it('keeps the newest answer when two reads cross', async () => {
    const { fixture, http } = setup('queue');
    const older = http.expectOne((r) => r.url === '/api/acquisition/queue');
    TestBed.inject(AppResumeService).refresh();
    http.expectOne((r) => r.url === '/api/acquisition/queue').flush({ data: [], total: 0, page: 1, pageSize: 100 });
    older.flush({ data: [{ id: 1, title: 't1', state: 'stalled', progress: 10 }], total: 1, page: 1, pageSize: 100 });
    await fixture.whenStable();
    const list = fixture.debugElement.query(By.directive(QueueListComponent)).componentInstance as QueueListComponent;
    expect(list['rows']()).toEqual([]);
  });
});
