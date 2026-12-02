import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpContext, HttpParams } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import type {
  TaskAction, TaskOnDemand, TaskPage, TaskQuery, TaskRow, TaskSchedule, TaskSummary,
} from '../../models/task';

@Injectable({ providedIn: 'root' })
export class TasksApiService {
  private readonly http = inject(HttpClient);

  list(q: TaskQuery) {
    let params = new HttpParams().set('view', q.view);
    for (const [key, value] of Object.entries(q)) {
      if (key === 'view' || value === undefined || value === '' || value === false) continue;
      params = params.set(key, String(value));
    }
    return firstValueFrom(this.http.get<TaskPage>('/api/tasks', { params }));
  }

  get(id: number) {
    return firstValueFrom(this.http.get<TaskRow>(`/api/tasks/${id}`));
  }

  children(id: number, page: number, limit: number) {
    return firstValueFrom(
      this.http.get<{ data: TaskRow[]; total: number }>(`/api/tasks/${id}/children`, { params: { page, limit } }),
    );
  }

  summary(since: string | null) {
    const params = since ? new HttpParams().set('since', since) : undefined;
    return firstValueFrom(this.http.get<TaskSummary>('/api/tasks/summary', { params }));
  }

  /** The caller shows the refusal in a dialog, so the global toast is skipped. */
  act(id: number, action: TaskAction) {
    const context = new HttpContext().set(SKIP_ERROR_TOAST, true);
    return firstValueFrom(this.http.post<void>(`/api/tasks/${id}/${action}`, {}, { context }));
  }

  pauseAll(until?: string) {
    return firstValueFrom(this.http.post<{ active: boolean; until: string | null }>('/api/tasks/pause', until ? { until } : {}));
  }

  resumeAll() {
    return firstValueFrom(this.http.post<{ active: boolean; until: string | null }>('/api/tasks/resume', {}));
  }

  schedules() {
    return firstValueFrom(this.http.get<TaskSchedule[]>('/api/tasks/schedules'));
  }

  onDemand() {
    return firstValueFrom(this.http.get<TaskOnDemand[]>('/api/tasks/on-demand'));
  }

  runSchedule(name: string) {
    return firstValueFrom(this.http.post<TaskRow>(`/api/tasks/schedules/${encodeURIComponent(name)}/run`, {}));
  }

  runOnDemand(name: string) {
    return firstValueFrom(this.http.post<TaskRow>(`/api/tasks/on-demand/${encodeURIComponent(name)}/run`, {}));
  }

  setSchedule(name: string, enabled: boolean) {
    return firstValueFrom(this.http.put<void>(`/api/tasks/schedules/${encodeURIComponent(name)}`, { enabled }));
  }

  clearHistory() {
    return firstValueFrom(this.http.delete<{ deleted: number }>('/api/tasks/history'));
  }
}
