package media.fliks.app;

import java.nio.ByteBuffer;

/** The pure parts of {@link PcmMixer}: format conversion, resampling, gain smoothing, frame accounting and splice alignment. */
final class MixerMath {
    private static final float CENTER = 0.7071f, SURROUND_SCALE = 0.6f;

    private MixerMath() {}

    /** Reads `frames` interleaved 16-bit PCM frames from `src` into stereo floats, any channel count. */
    static void toStereo(ByteBuffer src, int channels, int frames, float[] dst) {
        int bytes = 2;
        int at = src.position();
        float[] x = new float[channels];
        for (int f = 0; f < frames; f++) {
            for (int c = 0; c < channels; c++) {
                int i = at + (f * channels + c) * bytes;
                x[c] = src.getShort(i) / 32768f;
            }
            float l, r;
            if (channels == 1) {
                l = r = x[0];
            } else if (channels == 2) {
                l = x[0];
                r = x[1];
            } else if (channels == 4) {
                l = (x[0] + CENTER * x[2]) * SURROUND_SCALE;
                r = (x[1] + CENTER * x[3]) * SURROUND_SCALE;
            } else if (channels >= 6) {
                l = x[0] + CENTER * x[2] + CENTER * x[4];
                r = x[1] + CENTER * x[2] + CENTER * x[5];
                if (channels >= 8) {
                    l += CENTER * x[6];
                    r += CENTER * x[7];
                }
                l *= SURROUND_SCALE;
                r *= SURROUND_SCALE;
            } else {
                l = x[0];
                r = x[1];
            }
            dst[2 * f] = l;
            dst[2 * f + 1] = r;
        }
        src.position(at + frames * channels * bytes);
    }

    /** Streaming linear-interpolation resampler of stereo float frames. */
    static final class Resampler {
        private double phase;
        private float prevL, prevR;

        /** Resamples `inFrames` from `in` at `inRate` into `out` at `outRate`; returns the frames written. */
        int process(float[] in, int inFrames, int inRate, int outRate, float[] out) {
            if (inRate == outRate) {
                System.arraycopy(in, 0, out, 0, inFrames * 2);
                return inFrames;
            }
            double step = (double) inRate / outRate;
            int n = 0;
            double p = phase;
            while (p < inFrames - 1) {
                int i = (int) Math.floor(p);
                float t = (float) (p - i);
                float l0 = i < 0 ? prevL : in[2 * i], r0 = i < 0 ? prevR : in[2 * i + 1];
                out[2 * n] = l0 + (in[2 * (i + 1)] - l0) * t;
                out[2 * n + 1] = r0 + (in[2 * (i + 1) + 1] - r0) * t;
                n++;
                p += step;
            }
            phase = p - inFrames;
            prevL = in[2 * (inFrames - 1)];
            prevR = in[2 * (inFrames - 1) + 1];
            return n;
        }

        static int maxOutput(int inFrames, int inRate, int outRate) {
            return (int) ((long) inFrames * outRate / inRate) + 2;
        }
    }

    /** A gain that moves to its target in a linear ramp, one step per frame, so a change never clicks. */
    static final class SmoothGain {
        private float current, target, delta;
        private int remaining;

        void snap(float value) {
            current = target = value;
            remaining = 0;
        }

        void setTarget(float value, int rampFrames) {
            if (value == target) return;
            target = value;
            remaining = Math.max(1, rampFrames);
            delta = (value - current) / remaining;
        }

        float current() {
            return current;
        }

        /** Scales `frames` stereo frames of `buf` in place by the gain. */
        void applyInPlace(float[] buf, int frames) {
            for (int f = 0; f < frames; f++) {
                if (remaining > 0) {
                    current += delta;
                    if (--remaining == 0) current = target;
                }
                buf[2 * f] *= current;
                buf[2 * f + 1] *= current;
            }
        }

        /** Adds `frames` stereo frames of `src` times the gain to `mix`. */
        void mixInto(float[] src, int frames, float[] mix) {
            for (int f = 0; f < frames; f++) {
                if (remaining > 0) {
                    current += delta;
                    if (--remaining == 0) current = target;
                }
                mix[2 * f] += src[2 * f] * current;
                mix[2 * f + 1] += src[2 * f + 1] * current;
            }
        }
    }

    /** How many frames of a stream the output had consumed when its play head was at a given frame. */
    static final class ConsumptionHistory {
        private final long[] written, consumed;
        private int count, next;

        ConsumptionHistory(int capacity) {
            written = new long[capacity];
            consumed = new long[capacity];
        }

        void push(long writtenFrames, long consumedFrames) {
            written[next] = writtenFrames;
            consumed[next] = consumedFrames;
            next = (next + 1) % written.length;
            count = Math.min(count + 1, written.length);
        }

        void clear() {
            count = 0;
            next = 0;
        }

        /** Consumed frames at output frame `head`: interpolated between checkpoints, clamped to the recorded range. */
        long consumedAt(long head) {
            if (count == 0) return 0;
            int oldest = (next - count + written.length) % written.length;
            if (head <= written[oldest]) return consumed[oldest];
            long prevW = written[oldest], prevC = consumed[oldest];
            for (int k = 1; k < count; k++) {
                int i = (oldest + k) % written.length;
                if (head <= written[i]) {
                    long span = written[i] - prevW;
                    return span <= 0 ? consumed[i] : prevC + (consumed[i] - prevC) * (head - prevW) / span;
                }
                prevW = written[i];
                prevC = consumed[i];
            }
            return prevC;
        }
    }

    /** Maps a stream's frame index to media time, from the last presentation timestamp the sink gave. */
    static final class MediaClock {
        private long frame, timeUs;
        private boolean anchored;

        void anchor(long atFrame, long atTimeUs) {
            frame = atFrame;
            timeUs = atTimeUs;
            anchored = true;
        }

        boolean anchored() {
            return anchored;
        }

        void reset() {
            anchored = false;
        }

        long timeUsAt(long atFrame, int rate) {
            return timeUs + (atFrame - frame) * 1_000_000L / rate;
        }
    }

    /**
     * Frames to skip at the front of the tail stream so it continues the queue stream's track exactly
     * where the queue stream stops, or -1 when it cannot: the tail is ahead, or does not hold enough
     * frames past that point.
     */
    static long spliceDrop(long queueTimeUs, long tailTimeUs, int rate, long tailBuffered, long minLead) {
        long drop = (queueTimeUs - tailTimeUs) * rate / 1_000_000L;
        if (drop < 0) return drop > -rate / 1000 ? 0 : -1;
        return tailBuffered - drop >= minLead ? drop : -1;
    }

    /** Frames the play head has reached `elapsedNanos` after it was at `frames`. */
    static long extrapolate(long frames, long elapsedNanos, int rate) {
        return frames + Math.max(0, elapsedNanos) * rate / 1_000_000_000L;
    }
}
