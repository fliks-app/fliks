import type { MediaType } from '../../core/enums/media-type.enum';
import { isMediaKind } from '../../core/media-kinds';
import type { NativeSidecarSubtitle } from '../../core/plugins/native-player.plugin';
import type { PlaybackInfoResponse } from '../../core/services/api/streaming-api.service';
import type { DownloadTask } from '../../core/services/download-cache.service';
import type { LocalCopy } from '../../core/services/download-transport/download-transport';
import type { AudioStreamChoice } from '../../core/services/player-settings.service';
import type { SubtitleOption } from '../../core/services/track-manager.service';
import type { CropRect } from '../../core/utils/player.utils';

/** What the player reads about what it plays, in playback-info's shape. */
export interface SourceInfo extends Pick<PlaybackInfoResponse, 'markers' | 'chapters' | 'edl' | 'videoCopyStream'> {
  source?: { width?: number; height?: number; crop?: CropRect };
}

interface Source {
  /** Known without a media record, for the back target. */
  readonly mediaType?: MediaType;
  /** Set on an unfinished copy: what plays without loading it again. */
  readonly playableUntilS?: number;
  info(): SourceInfo | null;
  audioStreams(): AudioStreamChoice[];
  subtitles(): Promise<SubtitleOption[]>;
  /** The text files a native engine takes before load(). */
  sidecars(): Promise<NativeSidecarSubtitle[]>;
  /** The seek preview sheet and its description, as URLs the page reads. */
  previews(): Promise<{ sheet: string; metadata: string } | null>;
}

/** A server session: it can be renegotiated, and the server asked about it. */
export interface StreamSource extends Source {
  readonly served: true;
}

/** What the player plays from. */
export type PlaybackSource = StreamSource | LocalSource;

/** How close to the end of an unfinished copy a stall means it ran out. */
export const COPY_END_MARGIN_S = 3;

export const copyCovers = (copy: { playableUntilS?: number }, at: number): boolean =>
  copy.playableUntilS === undefined || at < copy.playableUntilS - COPY_END_MARGIN_S;

const isMediaEnd = (at: number, durationS: number | undefined): boolean =>
  !!durationS && at >= durationS - COPY_END_MARGIN_S;

/** Where a copy stops: undefined once that is the end of the media. */
const copyEnd = (end: number | undefined, durationS: number | undefined): number | undefined =>
  end === undefined || isMediaEnd(end, durationS) ? undefined : end;

/** Whether the copy that plays ran out at `at`. The media's own end is not the copy's, whatever it held at load. */
export const copyRanOut = (source: PlaybackSource, at: number): boolean =>
  !source.served && !copyCovers(source, at) && !isMediaEnd(at, source.durationS);

/** How far the copy of `task` reaches now: Infinity for the whole media, undefined without a copy. */
export const copyReach = (task: DownloadTask | undefined): number | undefined =>
  task && (task.status === 'ready' ? Infinity : (copyEnd(task.playableUntilS ?? 0, task.durationS) ?? Infinity));

/** A copy on this device. */
export interface LocalSource extends Source {
  readonly served: false;
  readonly url: string;
  readonly task: DownloadTask | undefined;
  /** Where the copy stopped when it was taken; undefined for a whole one. */
  readonly loadedUntilS?: number;
  /** The media's length, whatever the part on the device. */
  readonly durationS?: number;
}

export function localSource(
  copy: LocalCopy,
  task: DownloadTask | undefined,
  subtitles: () => Promise<SubtitleOption[]>,
  fileUrl: (key: string) => Promise<string | null> = async () => null,
  reach: () => number | undefined = () => undefined,
): LocalSource {
  const loadedUntilS = copyEnd(copy.playableUntilS, task?.durationS);
  const crop = task?.offlineCrop;
  const info: SourceInfo = {
    videoCopyStream: true,
    source: crop && { width: crop.sourceWidth, height: crop.sourceHeight, crop },
    markers: task?.offlineMarkers,
    edl: task?.offlineEdl,
    chapters: task?.chapters,
  };
  const type = task?.media?.type;
  return {
    served: false,
    url: copy.url,
    loadedUntilS,
    get playableUntilS() {
      const now = copy.grows && loadedUntilS !== undefined ? reach() : undefined;
      return now === undefined ? loadedUntilS : now === Infinity ? undefined : now;
    },
    durationS: task?.durationS,
    task,
    mediaType: isMediaKind(type) ? type : undefined,
    info: () => info,
    audioStreams: () => task?.audioStreams ?? [],
    subtitles,
    sidecars: async () =>
      (await subtitles()).map((s) => ({ url: s.url, language: s.language, label: s.label, forced: !!s.forced })),
    previews: async () => {
      const key = task?.spriteKey;
      const [sheet, metadata] = key ? await Promise.all([fileUrl(key), fileUrl(`${key}-meta`)]) : [null, null];
      return sheet && metadata ? { sheet, metadata } : null;
    },
  };
}
