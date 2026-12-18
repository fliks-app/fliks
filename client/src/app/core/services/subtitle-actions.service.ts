import { Injectable, inject, signal, WritableSignal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { SubtitlesApiService, SubtitleFileRow, SyncOptions } from './api/subtitles-api.service';
import { SseService } from './sse.service';
import { ToastService } from './toast.service';

/** Subtitle actions shared by media-detail and episode-detail; each method takes the signals it updates to avoid coupling. */
@Injectable({ providedIn: 'root' })
export class SubtitleActionsService {
  private readonly subtitlesApi = inject(SubtitlesApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  /** Ids of the subtitles whose sync is queued or running on the server. */
  readonly syncing = signal<ReadonlySet<number>>(new Set());

  constructor() {
    const sse = inject(SseService);
    const stop = (id: number) => this.setSyncing(id, false);
    sse.subtitleSynced.subscribe(stop);
    sse.subtitleSyncFailed.subscribe(({ subtitleId }) => stop(subtitleId));
    sse.subtitleSyncCancelled.subscribe(stop);
  }

  private setSyncing(id: number, on: boolean) {
    this.syncing.update((s) => {
      if (s.has(id) === on) return s;
      const next = new Set(s);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  /** Reads the server queue, the source of truth after a reload or a reopen. */
  async refreshSyncing() {
    try {
      const queue = await this.subtitlesApi.getSyncQueue();
      this.syncing.set(new Set(queue.filter((i) => i.status === 'queued' || i.status === 'running').map((i) => i.subtitleId)));
    } catch { /* global interceptor */ }
  }

  async sync(mediaId: number, subtitleId: number, options: SyncOptions) {
    try {
      await this.subtitlesApi.sync(mediaId, subtitleId, options);
      this.setSyncing(subtitleId, true);
    } catch { /* global interceptor */ }
  }

  async cancelSync(mediaId: number, subtitleId: number) {
    try {
      await this.subtitlesApi.cancelSync(mediaId, subtitleId);
      this.setSyncing(subtitleId, false);
    } catch { /* global interceptor */ }
  }

  async postProcess(mediaId: number, subtitleId: number, action: string, params?: Record<string, unknown>) {
    try {
      await this.subtitlesApi.postProcess(mediaId, subtitleId, action, params);
      this.toast.success(this.translate.instant('media_detail.post_process_success'));
    } catch { /* global interceptor */ }
  }

  async blacklist(mediaId: number, sub: SubtitleFileRow, subtitles: WritableSignal<SubtitleFileRow[]>) {
    if (!sub.providerFileId) return;
    try {
      await this.subtitlesApi.addToBlacklist({
        providerType: sub.providerType,
        providerFileId: sub.providerFileId,
        mediaId,
        language: sub.language,
        sourceTitle: sub.providerFileId,
        reason: 'Manually blacklisted',
      });
      await this.subtitlesApi.delete(mediaId, sub.id);
      this.toast.success(this.translate.instant('media_detail.blacklist_success'));
      subtitles.update(list => list.filter(s => s.id !== sub.id));
    } catch { /* global interceptor */ }
  }

  async remove(mediaId: number, subtitleId: number, subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>) {
    busy.set(true);
    try {
      await this.subtitlesApi.delete(mediaId, subtitleId);
      subtitles.update(list => list.filter(s => s.id !== subtitleId));
    } finally {
      busy.set(false);
    }
  }

  async searchMissing(
    mediaId: number, mediaFileId: number,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.searchMissing(mediaId, { mediaFileId });
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }

  async ocr(
    mediaId: number, subtitleId: number,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
    language?: string,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.ocr(mediaId, subtitleId, language);
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }

  async toSrt(
    mediaId: number, subtitleId: number,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.toSrt(mediaId, subtitleId);
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }

  async transcribe(
    mediaId: number, fileId: number, audioIndex: number,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
    language?: string,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.transcribe(fileId, audioIndex, language);
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }

  async translateSubtitle(
    mediaId: number, subtitleId: number,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
    targetLanguage: string, providerId?: number, removeHiTags = false,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.translate(mediaId, subtitleId, targetLanguage, providerId, removeHiTags);
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }

  async validate(
    mediaId: number, subtitleId: number,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.validate(mediaId, subtitleId);
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }

  async setLanguage(
    mediaId: number, subtitleId: number,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
    language: string,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.setLanguage(mediaId, subtitleId, language);
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }

  async search(mediaId: number, language: string, episodeId?: number) {
    return this.subtitlesApi.search(mediaId, language, episodeId);
  }

  async download(
    mediaId: number, mediaFileId: number, result: any,
    subtitles: WritableSignal<SubtitleFileRow[]>, busy: WritableSignal<boolean>,
    episodeId?: number,
  ) {
    busy.set(true);
    try {
      await this.subtitlesApi.download(mediaId, { searchResult: result, mediaFileId, episodeId });
      subtitles.set(await this.subtitlesApi.getForMedia(mediaId));
    } finally {
      busy.set(false);
    }
  }
}
