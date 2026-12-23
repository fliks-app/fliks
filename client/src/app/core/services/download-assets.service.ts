import { Injectable, inject } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { StreamingApiService } from './api/streaming-api.service';
import { SubtitlesApiService } from './api/subtitles-api.service';
import { MediaService } from './api/media.service';
import { isImageBasedSubtitleCodec, isSingleFileImageSubtitle } from '../utils/subtitle-codecs';
import { embeddedSubtitleTag, embeddedSubtitleTitle, subtitleTrackKey } from '../utils/subtitle-tracks';
import { formatSubtitleLabel } from '../utils/player.utils';
import { DownloadCacheService, type DownloadTask, type OfflineSubtitle } from './download-cache.service';
import { BrowserDeviceProfileService } from './browser-device-profile.service';
import { AppSettingsService } from './app-settings.service';
import { ImageCacheService } from './image-cache.service';
import { type ImageSize, ImageUrls } from '../pipes/resolve-url.pipe';
import { sharesFile } from './download-transport/download-transport';
import { VIDEO_TRANSPORT } from './download-transport/video-transport';

/** What the player and the pages need beside the media itself: subtitles, seek previews, artwork. Fetched when a download starts. */
@Injectable({ providedIn: 'root' })
export class DownloadAssetsService {
  private readonly video = inject(VIDEO_TRANSPORT);
  private readonly cache = inject(DownloadCacheService);
  private readonly api = inject(StreamingApiService);
  private readonly subtitlesApi = inject(SubtitlesApiService);
  private readonly mediaService = inject(MediaService);
  private readonly deviceProfile = inject(BrowserDeviceProfileService);
  private readonly translate = inject(TranslateService);
  private readonly appSettings = inject(AppSettingsService);
  private readonly imageCache = inject(ImageCacheService);
  private readonly images = inject(ImageUrls);

  private readonly fetching = new Set<number>();

  /** Best effort: a file that fails is left out, the download does not. */
  async fetch(taskId: number): Promise<void> {
    const task = this.find(taskId);
    if (!task?.mediaId || !task.mediaFileId || this.fetching.has(taskId)) return;
    this.fetching.add(taskId);
    try {
      await Promise.all([this.subtitles(task), this.previews(task)]);
    } catch (e) {
      console.warn('[DL] Failed to fetch offline files:', e);
    } finally {
      this.fetching.delete(taskId);
    }
  }

  /** Removes the sidecars of a task, unless another one keeps the same file. */
  async remove(task: DownloadTask, others: readonly DownloadTask[]): Promise<void> {
    if (sharesFile(task, others)) return;
    const keys = (task.offlineSubtitles ?? []).map((s) => s.key);
    if (task.spriteKey) keys.push(task.spriteKey, `${task.spriteKey}-meta`);
    for (const key of keys) await this.video.sidecars.remove(key);
  }

  private find(taskId: number): DownloadTask | undefined {
    return this.cache.load().find((t) => t.id === taskId);
  }

  private patch(taskId: number, change: (t: DownloadTask) => Partial<DownloadTask>): void {
    this.cache.save(this.cache.load().map((t) => (t.id === taskId ? { ...t, ...change(t) } : t)));
  }

  /** Saves a sidecar of a task; false when not written, or when the task went meanwhile. */
  private async save(task: DownloadTask, url: string, key: string): Promise<boolean | 'gone'> {
    const stored = await this.video.sidecars.save(url, key);
    if (this.find(task.id)) return stored;
    // Deleted meanwhile: its cleanup ran without this file.
    if (stored && !sharesFile(task, this.cache.load())) await this.video.sidecars.remove(key);
    return 'gone';
  }

  private async previews(task: DownloadTask): Promise<void> {
    const key = `sprite-${task.mediaFileId}`;
    // The metadata first: a file without previews answers 404 there.
    if ((await this.save(task, this.api.getThumbnailMetadataUrl(task.mediaFileId), `${key}-meta`)) !== true) return;
    if ((await this.save(task, this.api.getThumbnailSpriteUrl(task.mediaFileId), key)) !== true) return;
    this.patch(task.id, () => ({ spriteKey: key }));
  }

  /** What an offline copy of a subtitle is: text as WebVTT; a bitmap, for an engine that loads one as a file,
   *  the track itself (a `.sup`, or the server's Matroska copy of an embedded track). */
  private subtitleUrl(
    fileId: number,
    sub: { id: number; codec?: string | null; streamIndex?: number | null; relativePath?: string | null },
  ): string | null {
    if (isImageBasedSubtitleCodec(sub.codec)) {
      if (!this.deviceProfile.engineTraits().sideloadsImageSubtitles) return null;
      if (sub.streamIndex != null) return this.api.getEmbeddedSubtitleDownloadUrl(fileId, sub.streamIndex);
      return sub.relativePath && isSingleFileImageSubtitle(sub.codec) ? this.api.getSubtitleDownloadUrl(fileId, sub.id) : null;
    }
    if (sub.streamIndex != null) return this.api.getEmbeddedSubtitleUrl(fileId, sub.streamIndex);
    return sub.relativePath ? this.api.getSubtitleUrl(fileId, sub.id) : null;
  }

  private async subtitles(task: DownloadTask): Promise<void> {
    const allSubs = await this.subtitlesApi.getForMedia(task.mediaId);
    const subs = allSubs.filter((s) => s.mediaFileId === task.mediaFileId);
    const media = await this.mediaService.getOne(task.mediaId).catch(() => null);
    const si = (media?.files?.find((f: any) => f.id === task.mediaFileId) as any)?.streamInfo;
    const logoUrl = media?.logoUrl ?? null;
    this.pinArtwork(task.id, task.media?.posterUrl, media?.fanartUrl ?? null, logoUrl);
    // Audio stream info feeds the offline audio track picker.
    this.patch(task.id, (t) => ({
      offlineSubtitles: [],
      ...(si?.audio?.length > 1 ? { audioStreams: si.audio } : {}),
      ...(t.media ? { media: { ...t.media, logoUrl } } : {}),
    }));
    const stored: OfflineSubtitle[] = [];
    // Text first, each saved as it lands: the server reads the whole video for every bitmap track.
    const ordered = [...subs].sort((a, b) => Number(isImageBasedSubtitleCodec(a.codec)) - Number(isImageBasedSubtitleCodec(b.codec)));
    for (const row of ordered) {
      const sub = {
        ...row,
        title: embeddedSubtitleTitle(row, si?.subtitles),
        languageTag: embeddedSubtitleTag(row, si?.subtitles),
      };
      const url = this.subtitleUrl(task.mediaFileId, sub);
      if (!url) continue;
      const key = `sub-${task.mediaFileId}-${sub.id}`;
      // Only a written file is recorded: a dangling entry gives offline playback a track that renders nothing.
      const saved = await this.save(task, url, key);
      if (saved === 'gone') return;
      if (!saved) continue;
      stored.push({
        key,
        language: sub.language,
        // Same normalized label as online playback (localized language name + HI/Forced).
        label: formatSubtitleLabel(sub, this.translate, stored.length + 1, { showFormat: this.appSettings.showSubtitleFormat() }),
        forced: sub.forced,
        hearingImpaired: !!sub.hearingImpaired,
        codec: sub.codec,
        relativePath: sub.relativePath,
        providerType: sub.providerType,
        title: sub.title,
        languageTag: sub.languageTag,
        trackKey: subtitleTrackKey(sub)?.key,
      });
      this.patch(task.id, () => ({ offlineSubtitles: [...stored] }));
    }
  }

  private artworkUrls(posterUrl?: string | null, fanartUrl?: string | null, logoUrl?: string | null): string[] {
    const wanted: [string | null | undefined, ImageSize][] = [
      [posterUrl, 'thumb'],
      [posterUrl, 'medium'],
      [fanartUrl, 'medium'],
      [logoUrl, 'medium'],
    ];
    return wanted.filter(([url]) => !!url).map(([url, size]) => this.images.resolve(url!, size));
  }

  /** Pins the artwork on disk so the downloads page and detail header render offline. */
  pinArtwork(taskId: number, posterUrl?: string | null, fanartUrl?: string | null, logoUrl?: string | null): void {
    const urls = this.artworkUrls(posterUrl, fanartUrl, logoUrl);
    this.imageCache.pin(`dl:${taskId}`, urls);
    for (const url of urls) void this.imageCache.prefetch(url);
  }

  /** The downloads page: fetches the media of each ready download and swaps in its current artwork. */
  async refreshAllArtwork(): Promise<void> {
    const ids = new Set(this.cache.load().filter((t) => t.status === 'ready' && !t.book && t.mediaId).map((t) => t.mediaId));
    for (const id of ids) {
      const media = await this.mediaService.getOne(id).catch(() => null);
      if (media) await this.refreshArtwork(media);
    }
  }

  /** A fresh media DTO carries the current (re-keyed) artwork URLs: store them, then swap them into the downloads
   *  of that title and pin them, so what the task points at is on disk. */
  async refreshArtwork(media: { id: number; posterUrl?: string | null; fanartUrl?: string | null; logoUrl?: string | null }): Promise<void> {
    const posterUrl = media.posterUrl ?? null;
    const logoUrl = media.logoUrl ?? null;
    const urls = this.artworkUrls(posterUrl, media.fanartUrl, logoUrl);
    for (const task of this.cache.load().filter((t) => t.mediaId === media.id && t.media && t.status === 'ready')) {
      if (task.media!.posterUrl === posterUrl && (task.media!.logoUrl ?? null) === logoUrl) continue;
      const stored = await Promise.all(urls.map((u) => this.imageCache.prefetch(u)));
      if (!stored.every(Boolean)) continue;
      this.imageCache.pin(`dl:${task.id}`, urls);
      this.patch(task.id, (t) => (t.media ? { media: { ...t.media, posterUrl, logoUrl } } : {}));
    }
  }
}
