package media.fliks.app;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import androidx.annotation.Nullable;
import androidx.annotation.OptIn;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.Timeline;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.RenderersFactory;
import androidx.media3.exoplayer.source.MediaSource;

import java.util.function.BooleanSupplier;

/**
 * Fades the end of the queue player's track into the next one. The queue player moves to the next
 * item when the fade starts; a second player plays out the old track's tail underneath. Both feed
 * the {@link PcmMixer}, which splices the tail onto the old track at the frame where the queue player stops.
 */
@OptIn(markerClass = UnstableApi.class)
final class Crossfade {
    private static final String TAG = "Crossfade";
    static final int MAX_S = 12;
    static final long PREPARE_MS = 10_000;
    private static final long IDLE_TICK_MS = 250, RAMP_TICK_MS = 50, GRACE_MS = 1500, CUE_LEAD_MS = 300, RECUE_MS = 500;

    /** A track shorter than twice the fade shortens it, so both halves fit. */
    static int clampSeconds(int seconds, long durationMs) {
        if (durationMs <= 0) return 0;
        return (int) Math.max(0, Math.min(Math.min(seconds, MAX_S), durationMs / 2000));
    }

    /** How long the track's tail is handed to the next one: 0 without a fade; an unknown next duration does not bound it. */
    static long fadeOutMs(boolean allowed, boolean hasNext, int seconds, long currentMs, long nextMs) {
        if (!allowed || !hasNext || currentMs <= 0) return 0;
        return clampSeconds(seconds, nextMs > 0 ? Math.min(currentMs, nextMs) : currentMs) * 1000L;
    }

    /** The duration of the queue entry at `index`, from its timeline window or its metadata; unset when unknown. */
    static long durationMs(Player player, int index) {
        Timeline.Window w = player.getCurrentTimeline().getWindow(index, new Timeline.Window());
        if (w.getDurationMs() != C.TIME_UNSET) return w.getDurationMs();
        Long d = w.mediaItem.mediaMetadata.durationMs;
        return d == null ? C.TIME_UNSET : d;
    }

    /** A track entered or resumed after the fade start plays out whole: the fade is only taken at its natural start. */
    static boolean pastGrace(long remainingMs, long fadeMs) {
        return fadeMs > 0 && remainingMs < fadeMs - GRACE_MS;
    }

    /** 0 at the start of the fade, 1 at the end of the track. */
    static float progress(long remainingMs, long fadeMs) {
        if (fadeMs <= 0) return 1f;
        return Math.max(0f, Math.min(1f, 1f - (float) remainingMs / fadeMs));
    }

    /** Equal-power curves keep the loudness steady across the overlap: `out` is the old track's tail. */
    static float outLevel(float progress) {
        return (float) Math.cos(progress * Math.PI / 2);
    }

    static float inLevel(float progress) {
        return (float) Math.sin(progress * Math.PI / 2);
    }

    private enum State { IDLE, PREPARED, FADING }

    private final Context context;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final ExoPlayer main;
    private final RenderersFactory renderers;
    private final MediaSource.Factory source;
    private final BooleanSupplier eligible;
    private final Runnable changed;
    private final Runnable refused;
    private final BooleanSupplier splice;
    private final Runnable tick = this::tick;
    @Nullable private ExoPlayer tail;
    private State state = State.IDLE;
    private int seconds;
    private long fadeMs, cued;
    private boolean switching;
    @Nullable private MediaItem item;
    @Nullable private String gaveUp;
    private float out = 1f, in = 1f;

    Crossfade(Context context, ExoPlayer main, RenderersFactory renderers, MediaSource.Factory source,
              BooleanSupplier eligible, Runnable changed, Runnable refused, BooleanSupplier splice) {
        this.context = context;
        this.main = main;
        this.renderers = renderers;
        this.source = source;
        this.eligible = eligible;
        this.changed = changed;
        this.refused = refused;
        this.splice = splice;
        main.addListener(new Player.Listener() {
            @Override
            public void onMediaItemTransition(@Nullable MediaItem next, int reason) {
                if (state != State.IDLE && !switching) cancel();
            }

            @Override
            public void onPositionDiscontinuity(Player.PositionInfo a, Player.PositionInfo b, int reason) {
                if (state != State.IDLE && !switching) cancel();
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
                if (state == State.FADING && tail != null) tail.setPlayWhenReady(playWhenReady);
            }
        });
    }

    /** Level of the queue player: rises over the fade. */
    float inLevel() {
        return in;
    }

    /** Level of the tail player: falls over the fade. */
    float outLevel() {
        return out;
    }

    /** The old track, while the tail player holds it. */
    @Nullable
    MediaItem item() {
        return state == State.IDLE ? null : item;
    }

    int seconds() {
        return seconds;
    }

    void setSeconds(int seconds) {
        this.seconds = Math.max(0, Math.min(MAX_S, seconds));
        handler.removeCallbacks(tick);
        if (this.seconds == 0) cancel();
        else handler.post(tick);
    }

    /** Back to a hard cut: the queue player keeps what it plays, at full level, and the tail stops. */
    void cancel() {
        state = State.IDLE;
        item = null;
        out = 1f;
        in = 1f;
        if (tail != null) {
            tail.stop();
            tail.clearMediaItems();
        }
        changed.run();
    }

    private ExoPlayer tail() {
        if (tail == null) {
            tail = new ExoPlayer.Builder(context, renderers)
                    .setMediaSourceFactory(source)
                    .setAudioAttributes(new AudioAttributes.Builder()
                            .setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), false)
                    .setLooper(Looper.getMainLooper())
                    .build();
            tail.addListener(new Player.Listener() {
                @Override
                public void onPlayerError(PlaybackException error) {
                    giveUp();
                }
            });
        }
        return tail;
    }

    private String here() {
        return main.getCurrentMediaItemIndex() + ":" + main.getCurrentMediaItem().mediaId;
    }

    /** No fade for this track: it plays out whole, and the session shows its full duration. */
    private void skip() {
        gaveUp = here();
        Log.d(TAG, "no fade for " + gaveUp);
        if (state != State.IDLE) cancel();
        refused.run();
    }

    private void giveUp() {
        if (state != State.IDLE) skip();
    }

    /** No fade will run for the current track: it was entered past the fade start, or the tail could not take over. */
    boolean gaveUp() {
        return main.getCurrentMediaItem() != null && (here().equals(gaveUp) || pastGrace());
    }

    private long fadeLengthMs() {
        long duration = main.getDuration();
        int next = main.getNextMediaItemIndex();
        long nextMs = next == C.INDEX_UNSET ? C.TIME_UNSET : durationMs(main, next);
        return clampSeconds(seconds, nextMs > 0 ? Math.min(duration, nextMs) : duration) * 1000L;
    }

    private boolean pastGrace() {
        long duration = main.getDuration();
        return state != State.FADING && duration > 0 && pastGrace(duration - main.getCurrentPosition(), fadeLengthMs());
    }

    private void tick() {
        long next = IDLE_TICK_MS;
        if (state != State.IDLE && !eligible.getAsBoolean()) cancel();
        if (state != State.FADING && seconds > 0 && eligible.getAsBoolean() && pastGrace() && !here().equals(gaveUp)) skip();
        switch (state) {
            case IDLE: arm(); break;
            case PREPARED: start(); next = RAMP_TICK_MS; break;
            case FADING: ramp(); next = RAMP_TICK_MS; break;
        }
        boolean fading = state == State.FADING && main.getPlayWhenReady();
        if (fading || (main.isPlaying() && (seconds > 0 || state != State.IDLE))) handler.postDelayed(tick, next);
    }

    /** Readies the tail player on the current track, ahead of the fade. */
    private void arm() {
        if (seconds == 0 || !main.isPlaying() || !eligible.getAsBoolean()) return;
        long duration = main.getDuration();
        int n = clampSeconds(seconds, duration);
        int nextIndex = main.getNextMediaItemIndex();
        if (n == 0 || nextIndex == C.INDEX_UNSET || nextIndex == main.getCurrentMediaItemIndex()) return;
        if (duration - main.getCurrentPosition() > n * 1000L + PREPARE_MS || here().equals(gaveUp) || pastGrace()) return;
        item = main.getCurrentMediaItem();
        ExoPlayer p = tail();
        p.setPlayWhenReady(false);
        cued = cueMs();
        p.setMediaItem(item, cued);
        p.prepare();
        state = State.PREPARED;
        Log.d(TAG, "armed on " + item.mediaId);
        changed.run();
    }

    /** The mixer continues the old track from the tail player, and the queue player moves on to the next track. */
    /** Where the paused tail waits: at the fade start, so its sink buffers the audio the splice needs. */
    private long cueMs() {
        return Math.max(main.getDuration() - fadeLengthMs(), main.getCurrentPosition() + CUE_LEAD_MS);
    }

    private void start() {
        long remaining = main.getDuration() - main.getCurrentPosition();
        int nextIndex = main.getNextMediaItemIndex();
        if (!main.isPlaying() || nextIndex == C.INDEX_UNSET) return;
        if (remaining > fadeLengthMs() + RECUE_MS && Math.abs(cueMs() - cued) > RECUE_MS) {
            cued = cueMs();
            tail.seekTo(cued);
            Log.d(TAG, "tail recued at " + cued + " ms");
        }
        if (remaining > fadeLengthMs()) return;
        if (!splice.getAsBoolean()) {
            if (remaining <= 0) giveUp();
            return;
        }
        Log.d(TAG, "fade starts: remaining=" + remaining + " ms");
        fadeMs = remaining;
        in = 0f;
        out = 1f;
        state = State.FADING;
        changed.run();
        tail.setPlayWhenReady(true);
        switching = true;
        main.seekTo(nextIndex, 0);
        switching = false;
        ramp();
    }

    private void ramp() {
        float p = progress(tail.getDuration() - tail.getCurrentPosition(), fadeMs);
        if (p >= 1f) {
            Log.d(TAG, "fade ends");
            cancel();
            return;
        }
        out = outLevel(p);
        in = inLevel(p);
        changed.run();
    }
}
