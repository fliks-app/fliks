import type { PlaybackMedia } from './playback-source';

/** What `open` and `content` say of the share itself; `from` is for a member only. */
export interface ShareInfo {
  name: string;
  message: string | null;
  expiresAt: string | null;
  from?: { id: number; username: string; avatar: string | null };
}

export interface ShareEpisode {
  id: number;
  episodeNumber: number;
  endEpisodeNumber: number | null;
  title: string | null;
  overview: string | null;
  airDate: string | null;
  runtime: number | null;
  stillUrl: string | null;
  hasFile: boolean;
}

export interface ShareTrack {
  itemId: number;
  discNumber: number | null;
  trackNumber: number | null;
  title: string;
  artist: string;
  durationSeconds: number | null;
  coverUrl: string | null;
  mediaFileId: number;
}

export interface ShareEdition {
  itemId: number;
  family: 'text' | 'audio';
  format: string | null;
  language: string | null;
  narrators: string[];
  coverUrl: string | null;
  durationSeconds: number | null;
  pageCount: number | null;
  fileIds: number[];
}

export interface ShareIssue {
  itemId: number;
  mediaFileId: number;
  format: string;
  number: string | null;
  title: string | null;
  coverUrl: string | null;
  pageCount: number | null;
}

export interface ShareFile {
  id: number;
  episodeId: number | null;
  quality: string;
  streamInfo: NonNullable<PlaybackMedia['files']>[number]['streamInfo'];
  subtitles: {
    id: number;
    language: string;
    forced: boolean;
    hearingImpaired: boolean;
    codec: string | null;
    streamIndex: number | null;
    external: boolean;
    burnIn: boolean;
  }[];
}

/** A title of a share. The names follow `Media`, so the player and the queue read it unchanged. */
export interface ShareTitle extends Omit<PlaybackMedia, 'seasons' | 'files'> {
  year: number | null;
  overview: string | null;
  runtime: number | null;
  artist?: string;
  authors?: string[];
  seasons?: { id: number; seasonNumber: number; posterUrl: string | null; overview: string | null; episodes?: ShareEpisode[] }[];
  tracks?: ShareTrack[];
  editions?: ShareEdition[];
  issues?: ShareIssue[];
  files?: ShareFile[];
}
