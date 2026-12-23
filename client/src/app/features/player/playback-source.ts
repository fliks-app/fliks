import type { MediaType } from '../../core/enums/media-type.enum';
import { isMediaKind } from '../../core/media-kinds';
import type { NativeSidecarSubtitle } from '../../core/plugins/native-player.plugin';
import type { PlaybackInfoResponse } from '../../core/services/api/streaming-api.service';
import type { DownloadTask } from '../../core/services/download-cache.service';
import type { AudioStreamChoice } from '../../core/services/player-settings.service';
import type { SubtitleOption } from '../../core/services/track-manager.service';
import type { CropRect } from '../../core/utils/player.utils';

/** What the player reads about what it plays, in playback-info's shape. */
export interface SourceInfo extends Pick<PlaybackInfoResponse, 'markers' | 'chapters' | 'edl' | 'videoCopyStream'> {
  source?: { width?: number; height?: number; crop?: CropRect };
}

/** What the player plays from: a server session, or a copy on this device. */
export interface PlaybackSource {
  /** A server session serves it: it can be renegotiated, and the server asked about it. */
  readonly served: boolean;
  /** Known without a media record, for the back target. */
  readonly mediaType?: MediaType;
  info(): SourceInfo | null;
  audioStreams(): AudioStreamChoice[];
  subtitles(): Promise<SubtitleOption[]>;
  /** The text files a native engine takes before load(). */
  sidecars(): Promise<NativeSidecarSubtitle[]>;
}

export interface LocalSource extends PlaybackSource {
  readonly url: string;
  readonly task: DownloadTask | undefined;
}

export function localSource(
  url: string,
  task: DownloadTask | undefined,
  subtitles: () => Promise<SubtitleOption[]>,
): LocalSource {
  const crop = task?.offlineCrop;
  const info: SourceInfo = {
    videoCopyStream: true,
    source: crop && { width: crop.sourceWidth, height: crop.sourceHeight, crop },
    markers: task?.offlineMarkers,
    edl: task?.offlineEdl,
  };
  const type = task?.media?.type;
  return {
    served: false,
    url,
    task,
    mediaType: isMediaKind(type) ? type : undefined,
    info: () => info,
    audioStreams: () => task?.audioStreams ?? [],
    subtitles,
    sidecars: async () =>
      (await subtitles()).map((s) => ({ url: s.url, language: s.language, label: s.label, forced: !!s.forced })),
  };
}
