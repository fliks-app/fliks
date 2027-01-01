import { Injectable, computed, Signal, effect, inject, signal, untracked } from '@angular/core';
import { episodeLabel, seriesEpisodeLabel } from '../../../shared/utils/media-play.util';
import { MusicApiService } from '../api/music-api.service';
import type { MusicTrackRequest } from '../audio-player/music-queue';
import { downloadEpisode, type DownloadTask } from '../download-cache.service';
import type { MediaType } from '../../enums/media-type.enum';
import { PlaybackAccess, type PlaybackMedia } from './playback-access';

/** What identifies a playing item; every output exposes this and nothing more. */
export interface NowPlayingId {
  mediaId: number;
  episodeId?: number;
  /** The music track, whose media is the album. */
  itemId?: number;
}

/** Display metadata of a playing item; URLs are as the API gives them (resolve at the consumer). */
export interface NowPlayingMetadata {
  /** The track title for music, else the media title. */
  title: string;
  /** The track's artists, empty when not music. */
  artist: string;
  /** The album title, empty when not music. */
  album: string;
  /** The media's type, set even while a track lookup has not resolved. */
  kind: MediaType | null;
  /** `S1:E2 - title`, empty for a movie. */
  episodeLabel: string;
  logoUrl: string | null;
  posterUrl: string | null;
  fanartUrl: string | null;
  stillUrl: string | null;
  /** The episode still, else the media fanart. */
  backdropUrl: string | null;
}

export const NO_NOW_PLAYING: NowPlayingMetadata = {
  title: '',
  artist: '',
  album: '',
  kind: null,
  episodeLabel: '',
  logoUrl: null,
  posterUrl: null,
  fanartUrl: null,
  stillUrl: null,
  backdropUrl: null,
};

const TTL_MS = 10 * 60_000;

/** Display metadata of the item being played, whichever output plays it. */
export function describeNowPlaying(media: PlaybackMedia, episodeId?: number, track?: MusicTrackRequest): NowPlayingMetadata {
  const episode =
    episodeId != null
      ? media.seasons?.flatMap((s) => s.episodes ?? []).find((e) => e.id === episodeId)
      : undefined;
  const stillUrl = episode?.stillUrl ?? null;
  return {
    title: track?.title ?? media.title,
    artist: track?.artists ?? '',
    album: track ? media.title : '',
    kind: media.type,
    episodeLabel: (episodeId != null ? episodeLabel(media, episodeId) : null) ?? '',
    logoUrl: media.logoUrl ?? null,
    posterUrl: media.posterUrl ?? null,
    fanartUrl: media.fanartUrl ?? null,
    stillUrl,
    backdropUrl: stillUrl ?? media.fanartUrl ?? null,
  };
}

/** What an OS media session shows: a track and its artists, else the episode label with the media's title below it. */
export function mediaSessionText(meta: NowPlayingMetadata): { title: string; artist?: string } {
  if (meta.album) return { title: meta.title, artist: meta.artist };
  return meta.episodeLabel ? { title: meta.episodeLabel, artist: meta.title } : { title: meta.title };
}

/** One display line: the title and its artists, or the title alone. */
export function nowPlayingLine(meta: Pick<NowPlayingMetadata, 'title' | 'artist'> | null): string {
  return meta ? [meta.title, meta.artist].filter(Boolean).join(' · ') : '';
}

/** The one place that turns an item identity into display metadata: title, episode label, artwork. */
@Injectable({ providedIn: 'root' })
export class NowPlayingMetadataService {
  private readonly playbackAccess = inject(PlaybackAccess);
  private get access() {
    return this.playbackAccess.current();
  }
  /** Dropped when the source changes: ids say nothing across sources. */
  private readonly held = computed(() => {
    this.playbackAccess.current();
    return {
      cache: new Map<number, { media: PlaybackMedia; at: number }>(),
      inflight: new Map<number, Promise<PlaybackMedia>>(),
      tracks: new Map<number, { track: MusicTrackRequest | null; at: number }>(),
      trackInflight: new Map<number, Promise<MusicTrackRequest | null>>(),
    };
  });
  private readonly music = inject(MusicApiService);

  /** Keeps a media a caller already loaded, so the next read of it does not refetch. */
  prime(media: PlaybackMedia): void {
    this.held().cache.set(media.id, { media, at: Date.now() });
  }

  /** The metadata when the media is already cached (an episode it lacks counts as a miss). */
  peek(id: NowPlayingId): NowPlayingMetadata | null {
    const hit = this.held().cache.get(id.mediaId);
    if (!hit || Date.now() - hit.at > TTL_MS) return null;
    if (id.episodeId != null && !episodeLabel(hit.media, id.episodeId)) return null;
    if (!this.wantsTrack(hit.media, id)) return describeNowPlaying(hit.media, id.episodeId);
    const t = this.held().tracks.get(id.itemId!);
    if (!t || Date.now() - t.at > TTL_MS) return null;
    return describeNowPlaying(hit.media, id.episodeId, t.track ?? undefined);
  }

  /** Keeps tracks a caller already loaded, so the next read of them does not refetch. */
  primeTracks(rows: readonly MusicTrackRequest[]): void {
    const at = Date.now();
    for (const track of rows) this.held().tracks.set(track.itemId, { track, at });
  }

  private wantsTrack(media: PlaybackMedia, id: NowPlayingId): boolean {
    return media.type === 'album' && id.itemId != null;
  }

  /** The track, fetched once however many callers ask; null when it cannot be read. */
  private track1(itemId: number): Promise<MusicTrackRequest | null> {
    const { tracks, trackInflight } = this.held();
    const hit = tracks.get(itemId);
    if (hit && Date.now() - hit.at <= TTL_MS) return Promise.resolve(hit.track);
    let pending = trackInflight.get(itemId);
    if (!pending) {
      pending = this.music.trackRequests([itemId]).then(
        (rows) => rows[0] ?? null,
        () => null,
      ).then((track) => {
        tracks.set(itemId, { track, at: Date.now() });
        return track;
      });
      trackInflight.set(itemId, pending);
      void pending.then(() => trackInflight.delete(itemId));
    }
    return pending;
  }

  /** The media, fetched once however many callers ask; a `preloaded` one skips the fetch. */
  async media(mediaId: number, preloaded?: PlaybackMedia): Promise<PlaybackMedia> {
    if (preloaded) this.prime(preloaded);
    const { cache, inflight } = this.held();
    const hit = cache.get(mediaId);
    if (hit && Date.now() - hit.at <= TTL_MS) return hit.media;
    let pending = inflight.get(mediaId);
    if (!pending) {
      pending = this.access.media(mediaId);
      inflight.set(mediaId, pending);
      const done = () => inflight.delete(mediaId);
      pending.then((m) => { cache.set(m.id, { media: m, at: Date.now() }); done(); }, done);
    }
    return pending;
  }

  async load(id: NowPlayingId, preloaded?: PlaybackMedia): Promise<NowPlayingMetadata> {
    let media = await this.media(id.mediaId, preloaded);
    // The cached media predates the episode: read it again once.
    if (id.episodeId != null && !episodeLabel(media, id.episodeId)) {
      this.held().cache.delete(id.mediaId);
      media = await this.media(id.mediaId);
    }
    const track = this.wantsTrack(media, id) ? await this.track1(id.itemId!) : null;
    return describeNowPlaying(media, id.episodeId, track ?? undefined);
  }

  /** The header of a downloaded item, which has to show without the network. */
  describeDownload(task: DownloadTask): NowPlayingMetadata {
    const ep = downloadEpisode(task);
    return {
      ...NO_NOW_PLAYING,
      title: task.media?.title ?? '',
      episodeLabel: ep.season != null && ep.episode != null ? seriesEpisodeLabel(ep.season, ep.episode, ep.title) : ep.title,
      logoUrl: task.media?.logoUrl ?? null,
    };
  }

  /** Follows `id`: null while nothing plays or the media is loading, then its metadata. Call in an injection context. */
  track(id: () => NowPlayingId | null): Signal<NowPlayingMetadata | null> {
    const out = signal<NowPlayingMetadata | null>(null);
    let seq = 0;
    let shownMedia: number | null = null;
    effect(() => {
      const wanted = id();
      const key = wanted && { mediaId: wanted.mediaId, episodeId: wanted.episodeId, itemId: wanted.itemId };
      untracked(() => {
        const mine = ++seq;
        if (!key) {
          shownMedia = null;
          return out.set(null);
        }
        const hit = this.peek(key);
        // A track change inside one album keeps the shown value until the lookup resolves.
        if (hit || key.itemId == null || key.mediaId !== shownMedia) out.set(hit);
        shownMedia = key.mediaId;
        if (hit) return;
        void this.load(key).then(
          (m) => { if (mine === seq) out.set(m); },
          () => {},
        );
      });
    });
    return out;
  }
}
