package media.fliks.app;

import android.os.Handler;
import android.os.Looper;

import androidx.annotation.Nullable;
import androidx.annotation.OptIn;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.common.Timeline;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.source.ShuffleOrder;

import java.util.ArrayList;
import java.util.List;
import java.util.function.BooleanSupplier;
import java.util.function.Consumer;

/**
 * Fades the end of the queue player's track into the next one. The standby player plays the next
 * item from 0 and takes over the queue; the old player fades out its tail, then becomes the standby.
 */
@OptIn(markerClass = UnstableApi.class)
final class Crossfade {
    static final int MAX_S = 12;
    static final long PREPARE_MS = 10_000;
    private static final long IDLE_TICK_MS = 250, RAMP_TICK_MS = 50;

    /** A track shorter than twice the fade shortens it, so both halves fit. */
    static int clampSeconds(int seconds, long durationMs) {
        if (durationMs <= 0) return 0;
        return (int) Math.max(0, Math.min(Math.min(seconds, MAX_S), durationMs / 2000));
    }

    /** 0 at the start of the fade, 1 at the end of the track. */
    static float progress(long remainingMs, long fadeMs) {
        if (fadeMs <= 0) return 1f;
        return Math.max(0f, Math.min(1f, 1f - (float) remainingMs / fadeMs));
    }

    /** Equal-power curves keep the loudness steady across the overlap. */
    static float outLevel(float progress) {
        return (float) Math.cos(progress * Math.PI / 2);
    }

    static float inLevel(float progress) {
        return (float) Math.sin(progress * Math.PI / 2);
    }

    private enum State { IDLE, PREPARED, FADING }

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final BooleanSupplier eligible;
    private final Runnable changed;
    private final Consumer<ExoPlayer> swapped;
    private final Runnable tick = this::tick;
    private final Player.Listener queueListener = new Player.Listener() {
        @Override
        public void onMediaItemTransition(@Nullable MediaItem next, int reason) {
            if (state != State.IDLE) cancel();
        }

        @Override
        public void onPositionDiscontinuity(Player.PositionInfo a, Player.PositionInfo b, int reason) {
            if (state != State.IDLE && reason != Player.DISCONTINUITY_REASON_AUTO_TRANSITION) cancel();
        }

        @Override
        public void onIsPlayingChanged(boolean playing) {
            if (playing && seconds > 0) {
                handler.removeCallbacks(tick);
                handler.post(tick);
            }
        }

        @Override
        public void onPlayWhenReadyChanged(boolean playWhenReady, int reason) {
            followActive();
        }

        @Override
        public void onPlaybackSuppressionReasonChanged(int reason) {
            followActive();
        }
    };
    private ExoPlayer active, standby;
    private State state = State.IDLE;
    private int seconds;
    private long fadeMs;
    @Nullable private String gaveUp;
    private float out = 0f, in = 1f;

    Crossfade(ExoPlayer active, ExoPlayer standby, BooleanSupplier eligible, Runnable changed,
              Consumer<ExoPlayer> swapped) {
        this.active = active;
        this.standby = standby;
        this.eligible = eligible;
        this.changed = changed;
        this.swapped = swapped;
        active.addListener(queueListener);
        Player.Listener failures = new Player.Listener() {
            @Override
            public void onPlayerError(PlaybackException error) {
                if (state == State.PREPARED && Crossfade.this.standby.getPlayerError() != null) giveUp();
            }
        };
        active.addListener(failures);
        standby.addListener(failures);
    }

    /** The tail pauses and resumes with the queue player, focus loss included. */
    private void followActive() {
        if (state != State.FADING) return;
        standby.setPlayWhenReady(active.getPlayWhenReady()
                && active.getPlaybackSuppressionReason() == Player.PLAYBACK_SUPPRESSION_REASON_NONE);
    }

    /** The level of the queue player: 1 outside a fade, rising during one. */
    float inLevel() {
        return in;
    }

    /** The level of the player fading out its tail. */
    float outLevel() {
        return out;
    }

    /** The player fading out, while there is one. */
    @Nullable
    ExoPlayer tail() {
        return state == State.FADING ? standby : null;
    }

    void setSeconds(int seconds) {
        this.seconds = Math.max(0, Math.min(MAX_S, seconds));
        handler.removeCallbacks(tick);
        if (this.seconds == 0) cancel();
        else handler.post(tick);
    }

    /** Back to a hard cut: the queue player stays at full level, the tail or prepared item is dropped. */
    void cancel() {
        state = State.IDLE;
        out = 0f;
        in = 1f;
        standby.stop();
        standby.clearMediaItems();
        changed.run();
    }

    private String here() {
        return active.getCurrentMediaItemIndex() + ":" + active.getCurrentMediaItem().mediaId;
    }

    /** No fade for this track: the standby player was not ready in time, and a hard cut never waits. */
    private void giveUp() {
        if (state == State.IDLE) return;
        gaveUp = here();
        cancel();
    }

    private void tick() {
        long next = IDLE_TICK_MS;
        if (state != State.IDLE && !eligible.getAsBoolean()) cancel();
        switch (state) {
            case IDLE: arm(); break;
            case PREPARED: start(); next = RAMP_TICK_MS; break;
            case FADING: ramp(); next = RAMP_TICK_MS; break;
        }
        handler.removeCallbacks(tick);
        if (active.isPlaying() && (seconds > 0 || state != State.IDLE)) handler.postDelayed(tick, next);
    }

    private void arm() {
        if (seconds == 0 || !active.isPlaying() || !eligible.getAsBoolean()) return;
        long duration = active.getDuration();
        int n = clampSeconds(seconds, duration);
        int nextIndex = active.getNextMediaItemIndex();
        if (n == 0 || nextIndex == C.INDEX_UNSET || nextIndex == active.getCurrentMediaItemIndex()) return;
        if (duration - active.getCurrentPosition() > n * 1000L + PREPARE_MS || here().equals(gaveUp)) return;
        standby.setPlayWhenReady(false);
        standby.setMediaItem(active.getMediaItemAt(nextIndex));
        standby.prepare();
        state = State.PREPARED;
    }

    private void start() {
        long remaining = active.getDuration() - active.getCurrentPosition();
        if (!active.isPlaying() || remaining > clampSeconds(seconds, active.getDuration()) * 1000L) return;
        if (standby.getPlaybackState() != Player.STATE_READY) {
            giveUp();
            return;
        }
        long both = Math.min(active.getDuration(), standby.getDuration());
        if (remaining > clampSeconds(seconds, both) * 1000L) return;
        ExoPlayer old = active;
        int at = old.getNextMediaItemIndex(), cur = old.getCurrentMediaItemIndex(), count = old.getMediaItemCount();
        if (at == C.INDEX_UNSET || at == cur || !old.getMediaItemAt(at).mediaId.equals(standby.getCurrentMediaItem().mediaId)) {
            cancel();
            return;
        }
        fadeMs = remaining;
        List<MediaItem> queue = new ArrayList<>();
        for (int i = 0; i < count; i++) queue.add(old.getMediaItemAt(i));
        standby.addMediaItems(0, queue.subList(0, at));
        standby.addMediaItems(queue.subList(at + 1, count));
        standby.setRepeatMode(old.getRepeatMode());
        if (old.getShuffleModeEnabled()) {
            Timeline t = old.getCurrentTimeline();
            int[] order = new int[count];
            for (int i = 0, w = t.getFirstWindowIndex(true); i < count; i++, w = t.getNextWindowIndex(w, Player.REPEAT_MODE_OFF, true)) {
                order[i] = w;
            }
            standby.setShuffleModeEnabled(true);
            standby.setShuffleOrder(new ShuffleOrder.DefaultShuffleOrder(order, System.nanoTime()));
        }
        standby.setPlaybackParameters(old.getPlaybackParameters());
        standby.setVolume(0f);
        standby.setPlayWhenReady(true);
        old.removeListener(queueListener);
        active = standby;
        standby = old;
        active.addListener(queueListener);
        state = State.FADING;
        in = 0f;
        out = 1f;
        swapped.accept(active);
        // Alone and without repeat, the old player ends silent instead of entering the next item.
        old.setRepeatMode(Player.REPEAT_MODE_OFF);
        old.setShuffleModeEnabled(false);
        old.removeMediaItems(cur + 1, count);
        old.removeMediaItems(0, cur);
        ramp();
    }

    private void ramp() {
        int s = standby.getPlaybackState();
        if (s == Player.STATE_ENDED || s == Player.STATE_IDLE) {
            cancel();
            return;
        }
        float p = progress(standby.getDuration() - standby.getCurrentPosition(), fadeMs);
        out = outLevel(p);
        in = inLevel(p);
        changed.run();
    }
}
