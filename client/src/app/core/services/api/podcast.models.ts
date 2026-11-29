export interface PodcastEpisode {
  itemId: number;
  guid: string | null;
  title: string;
  number: number | null;
  publishedAt: string | null;
  durationSeconds: number | null;
  hasFile: boolean;
  mediaFileId: number | null;
  monitored: boolean;
  /** The caller's progress. */
  positionSeconds: number;
  played: boolean;
  lastPlayedAt: string | null;
}

/** `podcast` of `GET /api/media/{id}`: episodes newest first. */
export interface PodcastDetail {
  author: string | null;
  feedUrl: string | null;
  language: string | null;
  refreshedAt: string | null;
  keepLast: number | null;
  deletePlayed: boolean;
  episodeCount: number;
  episodes: PodcastEpisode[];
}

export interface PodcastRetention {
  /** 1 to 10000, or null to keep every episode. */
  keepLast: number | null;
  deletePlayed: boolean;
}
