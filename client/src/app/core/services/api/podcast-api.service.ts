import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom } from 'rxjs';
import type { Media } from './media.service';
import type { PodcastRetention } from './podcast.models';

@Injectable({ providedIn: 'root' })
export class PodcastApiService {
  private readonly http = inject(HttpClient);

  setRetention(mediaId: number, body: PodcastRetention) {
    return firstValueFrom(this.http.put<PodcastRetention>(`/api/media/${mediaId}/retention`, body));
  }

  /** The show is followed (monitored) on creation. */
  add(provider: string, externalId: string, libraryId?: number) {
    return firstValueFrom(this.http.post<Media>('/api/media/import', { type: 'podcast', provider, externalId, ...(libraryId != null && { libraryId }) }));
  }
}
