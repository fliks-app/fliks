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
import { AuthService } from './auth.service';
import { NetworkService } from './network.service';
import { OfflinePlaybackSyncService } from './offline-playback-sync.service';
import { type ImageSize, ImageUrls } from '../pipes/resolve-url.pipe';
import { sharesFile } from './download-transport/download-transport';
import { VIDEO_TRANSPORT } from './download-transport/video-transport';

/** What the player needs beside the media: subtitles, previews, timeline, artwork. A call fetches what is still missing. */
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
  private readonly auth = inject(AuthService);
  private readonly network = inject(NetworkService);
  private readonly sync = inject(OfflinePlaybackSyncService);

  /** The last fetch of each task: a call made while one runs looks again after it. */
  private readonly runs = new Map<number, Promise<void>>();
  /** Files the server has no previews of: not asked again before the next launch. */
  private readonly withoutPreviews = new Set<number>();

  /** Best effort: a file that fails is left out until the next call, the download goes on. */
  fetch(taskId: number): Promise<void> {
    const run = (this.runs.get(taskId) ?? Promise.resolve()).then(() => this.fetchMissing(taskId));
    this.runs.set(taskId, run);
    return run;
  }

  /** One task after the other: a start-up may find many of them incomplete. */
  async fetchAll(tasks: readonly DownloadTask[]): Promise<void> {
    for (const task of tasks) await this.fetch(task.id);
  }

  private async fetchMissing(taskId: number): Promise<void> {
    const task = this.find(taskId);
    if (!task?.mediaId || !task.mediaFileId || task.book) return;
    // The native file download is not held back by the offline interceptor.
    if (this.network.reach() === 'offline_mode') return;
    try {
      await this.resumePoint(task);
      // An older server has no timeline route: settled until it changes version.
      const wantsTimeline = !task.chapters && (await this.api.hasTimeline());
      const previewsSettled = !!task.spriteKey || this.withoutPreviews.has(task.mediaFileId);
      if (task.subtitlesComplete && previewsSettled && !wantsTimeline) return;
      // The sidecar URLs carry this token, which a restart of the app forgets.
      await this.auth.ensureStreamToken(task.mediaFileId);
      // All settled before the run ends, or the next one would overlap a fetch still going.
      const done = await Promise.allSettled([this.subtitles(task), this.previews(task), wantsTimeline ? this.timeline(task) : null]);
      for (const r of done) if (r.status === 'rejected') console.warn('[DL] Failed to fetch offline files:', r.reason);
    } catch (e) {
      console.warn('[DL] Failed to fetch offline files:', e);
    }
  }

  /** Removes the sidecars of a task, unless another one keeps the same file. */
  async remove(task: DownloadTask, others: readonly DownloadTask[]): Promise<void> {
    if (task.book || sharesFile(task, others)) return;
    const sprite = this.spriteKeyOf(task);
    const keys = [...(task.offlineSubtitles ?? []).map((s) => s.key), sprite, `${sprite}-meta`];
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

  private spriteKeyOf(task: DownloadTask): string {
    return `sprite-${task.mediaFileId}`;
  }

  private async previews(task: DownloadTask): Promise<void> {
    if (task.spriteKey || this.withoutPreviews.has(task.mediaFileId)) return;
    // Asked first: a failed file write does not say whether there is anything to fetch.
    if (!(await this.api.hasThumbnails(task.mediaFileId))) {
      this.withoutPreviews.add(task.mediaFileId);
      return;
    }
    const key = this.spriteKeyOf(task);
    if ((await this.save(task, this.api.getThumbnailMetadataUrl(task.mediaFileId), `${key}-meta`)) !== true) return;
    if ((await this.save(task, this.api.getThumbnailSpriteUrl(task.mediaFileId), key)) !== true) return;
    this.patch(task.id, () => ({ spriteKey: key }));
  }

  /** A title this device never played takes the server's position, so that it resumes there offline. */
  private async resumePoint(task: DownloadTask): Promise<void> {
    if (this.sync.resumePositionFor(task.mediaId, task.episodeId)) return;
    const state = await this.api.getPlaybackState(task.mediaId, task.episodeId, undefined, { silent: true }).catch(() => null);
    if (!state || state.completed || state.positionSeconds <= 0) return;
    const { positionSeconds, durationSeconds, lastPlayedAt } = state;
    const { mediaId, mediaFileId, episodeId } = task;
    this.sync.record({ mediaId, mediaFileId, episodeId, positionSeconds, durationSeconds, updatedAt: Date.parse(lastPlayedAt) });
  }

  /** For a copy that did not store it at the start: an older download, a desktop original. */
  private async timeline(task: DownloadTask): Promise<void> {
    const read = await this.api.getTimeline(task.mediaFileId);
    this.patch(task.id, () => ({ offlineMarkers: read.markers ?? undefined, chapters: read.chapters ?? [] }));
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
    if (task.subtitlesComplete) return;
    const allSubs = await this.subtitlesApi.getForMedia(task.mediaId);
    const subs = allSubs.filter((s) => s.mediaFileId === task.mediaFileId);
    const media = await this.mediaService.getOne(task.mediaId, { silent: true }).catch(() => null);
    const si = (media?.files?.find((f: any) => f.id === task.mediaFileId) as any)?.streamInfo;
    const logoUrl = media?.logoUrl ?? null;
    this.pinArtwork(task.id, task.media?.posterUrl, media?.fanartUrl ?? null, logoUrl);
    // Audio stream info feeds the offline audio track picker.
    this.patch(task.id, (t) => ({
      offlineSubtitles: t.offlineSubtitles ?? [],
      ...(si?.audio?.length > 1 ? { audioStreams: si.audio } : {}),
      // A desktop original opens no playback session to read its length from.
      ...(!t.durationS && si?.durationSeconds ? { durationS: si.durationSeconds } : {}),
      ...(t.media ? { media: { ...t.media, logoUrl } } : {}),
    }));
    const stored: OfflineSubtitle[] = [...(this.find(task.id)?.offlineSubtitles ?? [])];
    // Without the media the titles and audio tracks are unknown: looked at again later.
    let missing = !media;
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
      if (stored.some((s) => s.key === key)) continue;
      // Only a written file is recorded: a dangling entry gives offline playback a track that renders nothing.
      const saved = await this.save(task, url, key);
      if (saved === 'gone') return;
      if (!saved) {
        missing = true;
        continue;
      }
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
    if (!missing) this.patch(task.id, () => ({ subtitlesComplete: true }));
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
      const media = await this.mediaService.getOne(id, { silent: true }).catch(() => null);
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
