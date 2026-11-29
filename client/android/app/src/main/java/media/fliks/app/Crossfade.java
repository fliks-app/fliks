package media.fliks.app;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import androidx.annotation.Nullable;
import androidx.annotation.OptIn;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.RenderersFactory;
import androidx.media3.exoplayer.source.MediaSource;

import java.util.function.BooleanSupplier;

/**
 * Fades the end of the queue player's track into the next one, played by a second player.
 * The queue player reaches the next item muted, then seeks to the incoming player's position.
 */
@OptIn(markerClass = UnstableApi.class)
final class Crossfade {
    static final int MAX_S = 12;
    static final long PREPARE_MS = 10_000;
    private static final long IDLE_TICK_MS = 250, RAMP_TICK_MS = 50, SETTLE_MS = 60, LEAD_MS = 150;
    private static final int SETTLE_TRIES = 3;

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

    private enum State { IDLE, PREPARED, FADING, HANDOVER }

    private final Context context;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final ExoPlayer main;
    private final RenderersFactory renderers;
    private final MediaSource.Factory source;
    private final BooleanSupplier eligible;
    private final Runnable changed;
    private final Runnable tick = this::tick;
    @Nullable private ExoPlayer incoming;
    private State state = State.IDLE;
    private int seconds;
    private long fadeMs;
    private int tries;
    @Nullable private MediaItem item;
    @Nullable private String gaveUp;
    private float out = 1f, in = 0f;

    Crossfade(Context context, ExoPlayer main, RenderersFactory renderers, MediaSource.Factory source,
              BooleanSupplier eligible, Runnable changed) {
        this.context = context;
        this.main = main;
        this.renderers = renderers;
        this.source = source;
        this.eligible = eligible;
        this.changed = changed;
        main.addListener(new Player.Listener() {
            @Override
            public void onMediaItemTransition(@Nullable MediaItem next, int reason) {
                if (state == State.FADING && reason == Player.MEDIA_ITEM_TRANSITION_REASON_AUTO
                        && next != null && item != null && next.mediaId.equals(item.mediaId)) {
                    state = State.HANDOVER;
                    tries = 0;
                    out = 0f;
                    in = 1f;
                    changed.run();
                    main.seekTo(incoming.getCurrentPosition() + LEAD_MS);
                } else if (state != State.IDLE) cancel();
            }

            @Override
            public void onPositionDiscontinuity(Player.PositionInfo a, Player.PositionInfo b, int reason) {
                boolean ahead = state == State.PREPARED || state == State.FADING;
                if (ahead && reason != Player.DISCONTINUITY_REASON_AUTO_TRANSITION) cancel();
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
                if ((state == State.FADING || state == State.HANDOVER) && incoming != null) {
                    incoming.setPlayWhenReady(playWhenReady);
                }
            }
        });
    }

    /** The queue player is buffering on the seek that lands it on the incoming player's position. */
    boolean handingOver() {
        return state == State.HANDOVER;
    }

    float outLevel() {
        return out;
    }

    float inLevel() {
        return in;
    }

    /** The track playing in the incoming player, while there is one. */
    @Nullable
    MediaItem item() {
        return state == State.IDLE ? null : item;
    }

    void setSeconds(int seconds) {
        this.seconds = Math.max(0, Math.min(MAX_S, seconds));
        handler.removeCallbacks(tick);
        if (this.seconds == 0) cancel();
        else handler.post(tick);
    }

    /** Back to a hard cut: the queue player keeps what it plays, at full level. */
    void cancel() {
        state = State.IDLE;
        item = null;
        out = 1f;
        in = 0f;
        if (incoming != null) {
            incoming.stop();
            incoming.clearMediaItems();
        }
        changed.run();
    }

    private ExoPlayer incoming() {
        if (incoming == null) {
            incoming = new ExoPlayer.Builder(context, renderers)
                    .setMediaSourceFactory(source)
                    .setAudioAttributes(new AudioAttributes.Builder()
                            .setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), false)
                    .setLooper(Looper.getMainLooper())
                    .build();
            incoming.addListener(new Player.Listener() {
                @Override
                public void onPlayerError(PlaybackException error) {
                    giveUp();
                }
            });
        }
        return incoming;
    }

    private String here() {
        return main.getCurrentMediaItemIndex() + ":" + main.getCurrentMediaItem().mediaId;
    }

    /** No fade for this track: the incoming player was not ready in time, and a hard cut never waits. */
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
            case HANDOVER: settle(); next = RAMP_TICK_MS; break;
        }
        if (state == State.HANDOVER || (main.isPlaying() && (seconds > 0 || state != State.IDLE))) {
            handler.postDelayed(tick, next);
        }
    }

    private void arm() {
        if (seconds == 0 || !main.isPlaying() || !eligible.getAsBoolean()) return;
        long duration = main.getDuration();
        int n = clampSeconds(seconds, duration);
        int nextIndex = main.getNextMediaItemIndex();
        if (n == 0 || nextIndex == C.INDEX_UNSET || nextIndex == main.getCurrentMediaItemIndex()) return;
        if (duration - main.getCurrentPosition() > n * 1000L + PREPARE_MS || here().equals(gaveUp)) return;
        item = main.getMediaItemAt(nextIndex);
        ExoPlayer p = incoming();
        p.setPlayWhenReady(false);
        p.setMediaItem(item);
        p.prepare();
        state = State.PREPARED;
    }

    private void start() {
        long remaining = main.getDuration() - main.getCurrentPosition();
        if (!main.isPlaying() || remaining > clampSeconds(seconds, main.getDuration()) * 1000L) return;
        if (incoming.getPlaybackState() != Player.STATE_READY) {
            giveUp();
            return;
        }
        long both = Math.min(main.getDuration(), incoming.getDuration());
        if (remaining > clampSeconds(seconds, both) * 1000L) return;
        fadeMs = remaining;
        incoming.setPlaybackParameters(main.getPlaybackParameters());
        incoming.setPlayWhenReady(true);
        state = State.FADING;
        ramp();
    }

    private void ramp() {
        float p = progress(main.getDuration() - main.getCurrentPosition(), fadeMs);
        out = outLevel(p);
        in = inLevel(p);
        changed.run();
    }

    /** The queue player, muted at the start of the next item, seeks to where the incoming player is. */
    private void settle() {
        MediaItem cur = main.getCurrentMediaItem();
        if (cur == null || item == null || !cur.mediaId.equals(item.mediaId)) {
            cancel();
            return;
        }
        if (main.getPlaybackState() != Player.STATE_READY) return;
        long drift = incoming.getCurrentPosition() - main.getCurrentPosition();
        if (Math.abs(drift) > SETTLE_MS && tries++ < SETTLE_TRIES) {
            main.seekTo(main.getCurrentPosition() + drift + LEAD_MS);
            return;
        }
        cancel();
    }
}
