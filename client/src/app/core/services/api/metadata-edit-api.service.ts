import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SERVER_SINCE } from '../server-version.service';
import type {
  EditBody,
  EditLevel,
  FieldSources,
  ImageCandidates,
  ImageLevel,
  ImageResult,
  ImageSlot,
} from './metadata-edit.models';

/** Every edit answers the updated row with its `fieldSources`. */
export type Edited<T> = T & { fieldSources: FieldSources };

@Injectable({ providedIn: 'root' })
export class MetadataEditApiService {
  private readonly http = inject(HttpClient);

  /** First release with the edit routes: an installed app can run ahead of its server. */
  static readonly since = SERVER_SINCE.metadataEditor;

  patch<T>(level: EditLevel, id: number, body: EditBody): Promise<Edited<T>> {
    return firstValueFrom(this.http.patch<Edited<T>>(`/api/${level}/${id}/metadata`, body));
  }

  candidates(level: ImageLevel, id: number, slot: ImageSlot): Promise<ImageCandidates> {
    return firstValueFrom(this.http.get<ImageCandidates>(`/api/${level}/${id}/images/${slot}/candidates`));
  }

  pick(level: ImageLevel, id: number, slot: ImageSlot, candidateId: string): Promise<ImageResult> {
    return firstValueFrom(this.http.put<ImageResult>(`/api/${level}/${id}/images/${slot}`, { candidateId }));
  }

  upload(level: ImageLevel, id: number, slot: ImageSlot, file: File): Promise<ImageResult> {
    const body = new FormData();
    body.append('file', file);
    return firstValueFrom(this.http.post<ImageResult>(`/api/${level}/${id}/images/${slot}`, body));
  }

  capture(level: ImageLevel, id: number, slot: ImageSlot, atSeconds: number): Promise<ImageResult> {
    return firstValueFrom(this.http.post<ImageResult>(`/api/${level}/${id}/images/${slot}/still`, { atSeconds }));
  }
}
