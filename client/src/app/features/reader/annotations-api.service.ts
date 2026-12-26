import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { TranslateService } from '@ngx-translate/core';
import { firstValueFrom, type Observable } from 'rxjs';
import { NetworkService } from '../../core/services/network.service';
import { ToastService } from '../../core/services/toast.service';

export type AnnotationColour = 'yellow' | 'green' | 'blue' | 'pink';
export const ANNOTATION_COLOURS: readonly AnnotationColour[] = ['yellow', 'green', 'blue', 'pink'];

export interface Annotation {
  id: number;
  itemId: number;
  kind: 'bookmark' | 'highlight';
  colour: AnnotationColour | null;
  note: string;
  locator: Record<string, unknown>;
  excerpt: string;
  createdAt: string;
  updatedAt: string;
}

export interface NewAnnotation {
  kind: Annotation['kind'];
  colour?: AnnotationColour;
  note?: string;
  locator: Record<string, unknown>;
  excerpt?: string;
}

/** `docs/spec/annotations.md`: the caller's own bookmarks and highlights of one text item. */
@Injectable({ providedIn: 'root' })
export class AnnotationsApiService {
  private readonly http = inject(HttpClient);
  private readonly network = inject(NetworkService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  list(itemId: number): Promise<Annotation[]> {
    return firstValueFrom(this.http.get<Annotation[]>(`/api/items/${itemId}/annotations`));
  }

  create(itemId: number, body: NewAnnotation): Promise<Annotation> {
    return this.change(this.http.post<Annotation>(`/api/items/${itemId}/annotations`, body));
  }

  update(id: number, patch: { colour?: AnnotationColour; note?: string }): Promise<Annotation> {
    return this.change(this.http.patch<Annotation>(`/api/annotations/${id}`, patch));
  }

  remove(id: number): Promise<void> {
    return this.change(this.http.delete<void>(`/api/annotations/${id}`));
  }

  /** The error interceptor says nothing about a change made once the server is known unreachable. */
  private change<T>(request: Observable<T>): Promise<T> {
    return firstValueFrom(request).catch((e: unknown) => {
      if (this.network.reach() !== 'online') this.toast.error(this.translate.instant('reader.not_saved_offline'));
      throw e;
    });
  }
}
