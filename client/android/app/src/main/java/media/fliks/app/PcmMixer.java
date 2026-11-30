package media.fliks.app;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioTimestamp;
import android.media.AudioTrack;
import android.os.Process;
import android.util.Log;

import androidx.annotation.Nullable;
import androidx.annotation.OptIn;
import androidx.media3.common.C;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.PlaybackParameters;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.common.util.Util;
import androidx.media3.exoplayer.audio.AudioOutput;
import androidx.media3.exoplayer.audio.AudioOutputProvider;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.audio.DefaultAudioSink;
import androidx.media3.exoplayer.audio.ForwardingAudioSink;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * The one output of music playback: a single AudioTrack fed by a render thread that sums the queue
 * player's stream and the tail player's stream. Each ExoPlayer renders into it through its own
 * {@link AudioOutputProvider}, so a crossfade is a splice and a sum at frame level, never two devices.
 */
@OptIn(markerClass = UnstableApi.class)
final class PcmMixer {
    enum Role { QUEUE, TAIL }

    private static final String TAG = "PcmMixer";
    private static final int CYCLE_MS = 10, RING_MS = 2500, RAMP_MS = 20, IDLE_EXIT_MS = 3000, MIN_LEAD_MS = 100;
    private static final int TRACK_MS = 100, HISTORY = 256, STAMP_EVERY = 10;

    private final Object lock = new Object();
    private final Context context;
    private final Slot[] slots = {new Slot(), new Slot()};
    private final List<Stream> dying = new ArrayList<>();
    private int sessionId = C.AUDIO_SESSION_ID_UNSET;
    private int rate;
    @Nullable private AudioTrack track;
    @Nullable private Thread thread;
    private boolean rebuild, openFailed, live;
    private long written, realUntil;
    private long headFrames, headNanos, rawHead;
    private float[] mix = new float[0];
    private final AudioTimestamp stamp = new AudioTimestamp();

    PcmMixer(Context context) {
        this.context = context.getApplicationContext();
    }

    private static final class Slot {
        @Nullable Stream stream;
        float gain = 1f;
        long offsetUs;
    }

    /** Levels are the caller's: replay gain, ducking and fade, all in one number per role. */
    void setGain(Role role, float gain) {
        synchronized (lock) {
            slots[role.ordinal()].gain = gain;
        }
    }

    /** A sink for one ExoPlayer, writing into the mixer; it also learns the renderer's media-time offset. */
    AudioSink sink(Context c, boolean enableFloat, Role role) {
        AudioSink sink = new DefaultAudioSink.Builder(c)
                .setEnableFloatOutput(enableFloat)
                .setAudioOutputProvider(new Provider(role))
                .build();
        return new ForwardingAudioSink(sink) {
            @Override
            public void setOutputStreamOffsetUs(long offsetUs) {
                if (offsetUs != C.TIME_UNSET) synchronized (lock) { slots[role.ordinal()].offsetUs = offsetUs; }
                super.setOutputStreamOffsetUs(offsetUs);
            }
        };
    }

    /**
     * Continues the queue stream's track from the tail stream at the frame where the queue stream
     * stops, and drops the queue stream. False when the tail cannot take over from there.
     */
    boolean splice() {
        synchronized (lock) {
            Stream q = slots[Role.QUEUE.ordinal()].stream, t = slots[Role.TAIL.ordinal()].stream;
            if (q == null || t == null || q.released || t.released || !q.clock.anchored() || !t.clock.anchored()
                    || q.rate != t.rate) {
                Log.d(TAG, "splice refused: queue=" + (q != null) + " tail=" + (t != null));
                return false;
            }
            long qUs = q.clock.timeUsAt(q.consumed, q.rate), tUs = t.clock.timeUsAt(t.consumed, t.rate);
            long drop = MixerMath.spliceDrop(qUs, tUs, t.rate, t.size, (long) t.rate * MIN_LEAD_MS / 1000);
            Log.d(TAG, "splice queue=" + qUs + "us tail=" + tUs + "us buffered=" + t.size + " drop=" + drop);
            if (drop < 0) return false;
            t.skip((int) drop);
            t.playing = true;
            t.edge.snap(1f);
            q.detached = true;
            q.discard();
            ensureThread();
            return true;
        }
    }

    // ---- render thread ----

    private void ensureThread() {
        if (thread != null || rate == 0) return;
        thread = new Thread(this::run, "fliks-pcm-mixer");
        thread.setDaemon(true);
        thread.start();
        Log.d(TAG, "render thread started at " + rate + " Hz");
    }

    private AudioTrack newTrack(int trackRate, int session) {
        int min = AudioTrack.getMinBufferSize(trackRate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_FLOAT);
        int bytes = Math.max(min * 2, trackRate * TRACK_MS / 1000 * 8);
        AudioTrack t = new AudioTrack.Builder()
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                .setAudioFormat(new AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                        .setSampleRate(trackRate).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
                .setBufferSizeInBytes(bytes)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setSessionId(session)
                .build();
        t.play();
        return t;
    }

    private void run() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO);
        long quietSince = System.nanoTime();
        int cycles = 0;
        while (true) {
            int buildRate = 0, session;
            synchronized (lock) {
                if (rate == 0) {
                    thread = null;
                    return;
                }
                if (track == null || rebuild) buildRate = rate;
                session = sessionId;
            }
            AudioTrack fresh = null;
            if (buildRate != 0) {
                try {
                    fresh = newTrack(buildRate, session);
                } catch (RuntimeException e) {
                    Log.w(TAG, "cannot open the output at " + buildRate + " Hz", e);
                    synchronized (lock) {
                        openFailed = true;
                        thread = null;
                    }
                    return;
                }
            }
            AudioTrack old = null, t;
            int frames;
            synchronized (lock) {
                if (fresh != null) {
                    if (rate != buildRate) {
                        old = fresh;
                        fresh = null;
                    } else {
                        old = track;
                        track = fresh;
                        written = 0;
                        rawHead = 0;
                        headFrames = 0;
                        headNanos = System.nanoTime();
                        live = true;
                        rebuild = false;
                        for (Slot s : slots) if (s.stream != null) s.stream.history.clear();
                        Log.d(TAG, "output open at " + rate + " Hz");
                    }
                }
                t = track;
                frames = rate * CYCLE_MS / 1000;
                if (t != null) {
                    if (mix.length < frames * 2) mix = new float[frames * 2];
                    boolean consuming = mixCycle(frames);
                    long now = System.nanoTime();
                    if (consuming) quietSince = now;
                    else if ((now - quietSince) / 1_000_000L > IDLE_EXIT_MS && headNow() >= realUntil) {
                        old = t;
                        track = null;
                        live = false;
                        thread = null;
                        t = null;
                        Log.d(TAG, "idle: output closed");
                    }
                }
            }
            if (old != null) old.release();
            if (t == null) {
                if (fresh == null && track == null && thread == null) return;
                continue;
            }
            int r = t.write(mix, 0, frames * 2, AudioTrack.WRITE_BLOCKING);
            synchronized (lock) {
                if (r < 0) rebuild = true;
                else stamp(t, ++cycles % STAMP_EVERY == 0);
            }
        }
    }

    /** Sums one cycle of every stream into `mix`; true when a stream is playing. */
    private boolean mixCycle(int frames) {
        java.util.Arrays.fill(mix, 0, frames * 2, 0f);
        boolean consuming = false;
        for (Slot slot : slots) {
            Stream s = slot.stream;
            if (s != null && !s.released) consuming |= mixStream(s, slot.gain, frames);
        }
        for (Iterator<Stream> it = dying.iterator(); it.hasNext(); ) {
            Stream s = it.next();
            mixStream(s, slots[s.role.ordinal()].gain, frames);
            if (s.size == 0 || s.edge.current() == 0f) it.remove();
        }
        for (int i = 0; i < frames * 2; i++) mix[i] = Math.max(-1f, Math.min(1f, mix[i]));
        written += frames;
        return consuming;
    }

    private boolean mixStream(Stream s, float roleGain, int frames) {
        if (s.detached) s.discard();
        boolean want = s.playing && !s.detached;
        int ramp = rate * RAMP_MS / 1000;
        s.edge.setTarget(want ? 1f : 0f, ramp);
        if (want || (s.edge.current() > 0f && s.size > 0 && !s.detached)) {
            float target = roleGain * s.volume;
            if (!s.gainInit) {
                s.smooth.snap(target);
                s.gainInit = true;
            } else s.smooth.setTarget(target, ramp);
            int n = s.pull(s.scratch(frames), frames);
            if (n > 0) realUntil = written + frames;
            s.edge.applyInPlace(s.scratch, n);
            s.smooth.mixInto(s.scratch, n, mix);
        }
        s.history.push(written + frames, s.consumed);
        return want;
    }

    private void stamp(AudioTrack t, boolean precise) {
        long now = System.nanoTime();
        long raw = t.getPlaybackHeadPosition() & 0xFFFFFFFFL;
        if (raw < (rawHead & 0xFFFFFFFFL)) rawHead += 1L << 32;
        rawHead = (rawHead & ~0xFFFFFFFFL) | raw;
        headFrames = rawHead;
        headNanos = now;
        if (precise && t.getTimestamp(stamp)) {
            headFrames = stamp.framePosition;
            headNanos = stamp.nanoTime;
        }
    }

    /** The output frame being played now: the play head, carried forward to this instant. */
    private long headNow() {
        if (!live) return written;
        return Math.min(written, MixerMath.extrapolate(headFrames, System.nanoTime() - headNanos, rate));
    }

    /** A new stream may pick the mixing rate only while no other stream holds audio. */
    private void adoptRate(Stream s) {
        boolean others = false;
        for (Slot slot : slots) {
            Stream o = slot.stream;
            if (o != null && o != s && !o.released && o.produced > 0) others = true;
        }
        if (this.rate == 0 || (!others && this.rate != s.inRate)) {
            this.rate = s.inRate;
            rebuild = true;
        }
        s.rate = this.rate;
    }

    // ---- streams ----

    private final class Stream {
        final Role role;
        final Slot slot;
        final int inRate, channels;
        final CopyOnWriteArrayList<AudioOutput.Listener> listeners = new CopyOnWriteArrayList<>();
        final MixerMath.SmoothGain smooth = new MixerMath.SmoothGain(), edge = new MixerMath.SmoothGain();
        final MixerMath.Resampler resampler = new MixerMath.Resampler();
        final MixerMath.MediaClock clock = new MixerMath.MediaClock();
        final MixerMath.ConsumptionHistory history = new MixerMath.ConsumptionHistory(HISTORY);
        float[] ring = new float[0];
        float[] in = new float[0], out = new float[0], scratch = new float[0];
        int head, size, rate;
        long consumed, produced, writtenIn, lastPts = C.TIME_UNSET, anchorOffset = Long.MIN_VALUE;
        boolean playing, detached, released, gainInit, partial;
        float volume = 1f;

        Stream(Role role, Slot slot, int inRate, int channels) {
            this.role = role;
            this.slot = slot;
            this.inRate = inRate;
            this.channels = channels;
        }

        int capacity() {
            return ring.length / 2;
        }

        float[] scratch(int frames) {
            if (scratch.length < frames * 2) scratch = new float[frames * 2];
            return scratch;
        }

        /** Moves up to `frames` frames from the ring into `dst`. */
        int pull(float[] dst, int frames) {
            int n = Math.min(frames, size);
            int cap = capacity();
            for (int i = 0; i < n; i++) {
                int at = (head + i) % cap;
                dst[2 * i] = ring[2 * at];
                dst[2 * i + 1] = ring[2 * at + 1];
            }
            skip(n);
            return n;
        }

        void skip(int frames) {
            int n = Math.min(frames, size);
            if (n == 0) return;
            head = (head + n) % capacity();
            size -= n;
            consumed += n;
        }

        void discard() {
            skip(size);
        }

        void reset() {
            head = size = 0;
            consumed = produced = writtenIn = 0;
            lastPts = C.TIME_UNSET;
            anchorOffset = Long.MIN_VALUE;
            partial = false;
            clock.reset();
            history.clear();
            gainInit = false;
            edge.snap(0f);
        }

        boolean write(ByteBuffer buffer, long ptsUs) throws AudioOutput.WriteException {
            synchronized (lock) {
                if (openFailed) {
                    openFailed = false;
                    throw new AudioOutput.WriteException(AudioTrack.ERROR, true);
                }
                if (released || detached) {
                    buffer.position(buffer.limit());
                    return true;
                }
                int inFrames = buffer.remaining() / (2 * channels);
                if (inFrames == 0) {
                    buffer.position(buffer.limit());
                    return true;
                }
                if (produced == 0 && rate == 0) adoptRate(this);
                if (ring.length == 0) ring = new float[2 * Math.max(1, rate * RING_MS / 1000)];
                int free = capacity() - size;
                int maxIn = rate == inRate ? free : (int) ((long) free * inRate / rate) - 2;
                int n = Math.min(inFrames, maxIn);
                if (n <= 0) return false;
                long offset = slot.offsetUs;
                boolean valid = ptsUs != C.TIME_UNSET && ptsUs != C.TIME_END_OF_SOURCE;
                if (!partial && valid && (ptsUs != lastPts || offset != anchorOffset)) {
                    clock.anchor(produced, ptsUs - offset);
                    lastPts = ptsUs;
                    anchorOffset = offset;
                }
                if (in.length < n * 2) in = new float[n * 2];
                MixerMath.toStereo(buffer, channels, n, in);
                int outCap = MixerMath.Resampler.maxOutput(n, inRate, rate);
                if (out.length < outCap * 2) out = new float[outCap * 2];
                int m = resampler.process(in, n, inRate, rate, out);
                int cap = capacity();
                for (int i = 0; i < m; i++) {
                    int at = (head + size + i) % cap;
                    ring[2 * at] = out[2 * i];
                    ring[2 * at + 1] = out[2 * i + 1];
                }
                size += m;
                produced += m;
                writtenIn += n;
                partial = buffer.hasRemaining();
                if (playing) ensureThread();
                return !partial;
            }
        }

        long positionUs() {
            synchronized (lock) {
                if (rate == 0) return 0;
                long played = history.consumedAt(headNow());
                // A drained resampled stream has played every input frame, whatever the rounding.
                if (size == 0 && played >= produced) return writtenIn * 1_000_000L / inRate;
                return played * 1_000_000L / rate;
            }
        }
    }

    private void retire(Stream s) {
        s.released = true;
        s.playing = false;
        if (s.slot.stream == s) s.slot.stream = null;
        if (!s.detached && s.size > 0 && s.edge.current() > 0f) dying.add(s);
    }

    // ---- ExoPlayer side ----

    private final class Provider implements AudioOutputProvider {
        private final Role role;

        Provider(Role role) {
            this.role = role;
        }

        private boolean supported(androidx.media3.common.Format f) {
            return MimeTypes.AUDIO_RAW.equals(f.sampleMimeType) && f.pcmEncoding == C.ENCODING_PCM_16BIT
                    && f.channelCount >= 1 && f.sampleRate > 0;
        }

        @Override
        public FormatSupport getFormatSupport(FormatConfig config) {
            return new FormatSupport.Builder()
                    .setFormatSupportLevel(supported(config.format) ? FORMAT_SUPPORTED_DIRECTLY : FORMAT_UNSUPPORTED).build();
        }

        @Override
        public OutputConfig getOutputConfig(FormatConfig config) throws ConfigurationException {
            if (!supported(config.format)) throw new ConfigurationException("Unsupported format: " + config.format);
            int mask = config.format.channelCount == 1 ? AudioFormat.CHANNEL_OUT_MONO
                    : config.format.channelCount == 2 ? AudioFormat.CHANNEL_OUT_STEREO
                    : Util.getAudioTrackChannelConfig(config.format.channelCount);
            return new OutputConfig.Builder()
                    .setEncoding(C.ENCODING_PCM_16BIT)
                    .setSampleRate(config.format.sampleRate)
                    .setChannelMask(mask)
                    .setBufferSize(config.format.sampleRate * RING_MS / 1000 * 2 * config.format.channelCount)
                    .setAudioAttributes(config.audioAttributes)
                    .setAudioSessionId(config.audioSessionId)
                    .setUsePlaybackParameters(false)
                    .build();
        }

        @Override
        public AudioOutput getAudioOutput(OutputConfig config) {
            Slot slot = slots[role.ordinal()];
            Stream s = new Stream(role, slot, config.sampleRate, Integer.bitCount(config.channelMask));
            synchronized (lock) {
                if (slot.stream != null) retire(slot.stream);
                slot.stream = s;
                if (sessionId == C.AUDIO_SESSION_ID_UNSET) {
                    sessionId = ((AudioManager) context.getSystemService(Context.AUDIO_SERVICE)).generateAudioSessionId();
                }
            }
            Log.d(TAG, "open " + role + " " + config.sampleRate + " Hz x" + s.channels);
            return new Output(s);
        }

        @Override public void addListener(Listener listener) {}
        @Override public void removeListener(Listener listener) {}
        @Override public void release() {}
    }

    private final class Output implements AudioOutput {
        private final Stream s;

        Output(Stream s) {
            this.s = s;
        }

        @Override
        public void play() {
            synchronized (lock) {
                s.playing = true;
                Log.d(TAG, "play " + s.role + ": buffered=" + s.size);
                if (!s.released) ensureThread();
            }
        }

        @Override
        public void pause() {
            synchronized (lock) {
                s.playing = false;
                Log.d(TAG, "pause " + s.role + ": buffered=" + s.size);
            }
        }

        @Override
        public boolean write(ByteBuffer buffer, int encodedAccessUnitCount, long presentationTimeUs) throws WriteException {
            return s.write(buffer, presentationTimeUs);
        }

        @Override public void flush() { synchronized (lock) { s.reset(); } }

        @Override
        public void stop() {
            synchronized (lock) {
                Log.d(TAG, "end of stream " + s.role + ": produced=" + s.produced + " consumed=" + s.consumed + " buffered=" + s.size);
            }
        }

        @Override
        public void release() {
            synchronized (lock) {
                Log.d(TAG, "close " + s.role + ": produced=" + s.produced + " consumed=" + s.consumed + " buffered=" + s.size);
                retire(s);
            }
            for (Listener l : s.listeners) l.onReleased();
        }

        @Override public void setVolume(float volume) { synchronized (lock) { s.volume = volume; } }
        @Override public boolean isOffloadedPlayback() { return false; }
        @Override public int getAudioSessionId() { synchronized (lock) { return sessionId; } }
        @Override public int getSampleRate() { return s.inRate; }
        @Override public long getBufferSizeInFrames() { return (long) s.inRate * RING_MS / 1000; }
        @Override public long getPositionUs() { return s.positionUs(); }
        @Override public PlaybackParameters getPlaybackParameters() { return PlaybackParameters.DEFAULT; }
        @Override public boolean isStalled() { return false; }
        @Override public void addListener(Listener listener) { s.listeners.add(listener); }
        @Override public void removeListener(Listener listener) { s.listeners.remove(listener); }
        @Override public void setPlaybackParameters(PlaybackParameters params) {}
        @Override public void setOffloadDelayPadding(int delayInFrames, int paddingInFrames) {}
        @Override public void setOffloadEndOfStream() {}
        @Override public void attachAuxEffect(int effectId) {}
        @Override public void setAuxEffectSendLevel(float level) {}
        @Override public void setPreferredDevice(@Nullable android.media.AudioDeviceInfo device) {}
    }
}
