import { Injectable, inject } from '@angular/core';
import { PlaybackAccess } from '../playback/playback-access';
import { HttpClient, HttpContext } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../../interceptors/error.interceptor';
import { ServerConfigService } from '../server-config.service';
import type { ComicPageSize } from './comics.models';

@Injectable({ providedIn: 'root' })
export class ComicsApiService {
  private readonly http = inject(HttpClient);
  private readonly config = inject(ServerConfigService);
  private readonly playbackAccess = inject(PlaybackAccess);
  private get access() {
    return this.playbackAccess.current();
  }

  /** The reader reports a failure itself, and a PDF issue answers 404 by design. */
  async pages(itemId: number): Promise<ComicPageSize[]> {
    const res = await firstValueFrom(
      this.http.get<{ pages: ComicPageSize[] }>(`/api/comics/${itemId}/pages`, {
        context: new HttpContext().set(SKIP_ERROR_TOAST, true),
      }),
    );
    return res.pages;
  }

  /** Mints or renews the stream token of the issue's file, which page URLs carry where they name one. */
  async prepare(fileId: number): Promise<void> {
    if (this.access.sendsToken) await this.access.ensureStreamToken(fileId);
  }

  /** `index` is 0-based. Where URLs name a token, the file's stream token rides in the query. */
  pageUrl(itemId: number, fileId: number, index: number, width?: number): string {
    const q = new URLSearchParams();
    if (width) q.set('width', String(width));
    const token = this.access.sendsToken ? this.access.tokenFor(fileId) : null;
    if (token) q.set('token', token);
    const qs = q.toString();
    return this.config.resolveUrl(`/api/comics/${itemId}/pages/${index}${qs ? `?${qs}` : ''}`);
  }
}
