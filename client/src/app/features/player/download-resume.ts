import type { PendingUpdate } from '../../core/services/offline-playback-sync.service';
import type { PlaybackState } from '../../core/services/api/streaming-api.service';
import { resumeAt } from '../../core/utils/player.utils';

/** Where a download starts: this device's point, moved to the server's when that one is newer. */
export function downloadResume(local: PendingUpdate | null, server: Promise<PlaybackState | null> | undefined) {
  let newer: number | undefined;
  const answered = server?.then(
    (st) => {
      if (st && Date.parse(st.lastPlayedAt) > (local?.updatedAt ?? 0)) {
        newer = resumeAt(st.positionSeconds, st.durationSeconds, st.completed);
      }
    },
    // A file on the device plays whatever the server answers.
    () => {},
  );
  return {
    /** The position to load at now. */
    at: (): number | undefined => newer ?? (local ? resumeAt(local.positionSeconds, local.durationSeconds) || undefined : undefined),
    /** The server's newer point once it answers; undefined when it has none. */
    late: async (): Promise<number | undefined> => {
      await answered;
      return newer;
    },
  };
}
