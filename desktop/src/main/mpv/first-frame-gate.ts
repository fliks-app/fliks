/** Cap on a load()'s first-frame wait: a file that never opens (dead stream, bad
 *  URL) must not hang the caller. */
export const FIRST_FRAME_TIMEOUT_MS = 15_000;
/** A seek may wait on a transcode restarting. */
export const SEEK_TIMEOUT_MS = 30_000;

/** Holds a libmpv backend's load() or seek() open until playback restarts. A load must: the addons only
 *  queue `loadfile`, and a caller's follow-up `sub-add` is rejected while no file is open. */
export class FirstFrameGate {
  private current: (() => void) | null = null;

  /** Releases any superseded wait, then waits for {@link release} or the timeout. */
  wait(timeoutMs = FIRST_FRAME_TIMEOUT_MS): Promise<void> {
    this.release();
    return new Promise<void>((resolve) => {
      const done = (): void => {
        clearTimeout(timer);
        if (this.current === done) this.current = null;
        resolve();
      };
      const timer = setTimeout(done, timeoutMs);
      this.current = done;
    });
  }

  /** Called on first frame, error, stop and teardown so no load() is left hanging. */
  release(): void {
    this.current?.();
  }
}
