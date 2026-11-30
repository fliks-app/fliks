package media.fliks.app;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

import org.junit.Test;

public class MixerMathTest {
    private static ByteBuffer shorts(short... v) {
        ByteBuffer b = ByteBuffer.allocate(v.length * 2).order(ByteOrder.LITTLE_ENDIAN);
        for (short s : v) b.putShort(s);
        b.flip();
        return b;
    }

    @Test
    public void monoIsDuplicatedAndStereoKept() {
        float[] out = new float[4];
        ByteBuffer mono = shorts((short) 16384, (short) -16384);
        MixerMath.toStereo(mono, 1, 2, out);
        assertArrayEquals(new float[] {0.5f, 0.5f, -0.5f, -0.5f}, out, 1e-6f);
        assertEquals(4, mono.position());

        ByteBuffer stereo = shorts((short) 16384, (short) -16384);
        MixerMath.toStereo(stereo, 2, 1, out);
        assertEquals(0.5f, out[0], 1e-6f);
        assertEquals(-0.5f, out[1], 1e-6f);
    }

    @Test
    public void surroundIsDownmixedWithoutClipping() {
        ByteBuffer b = shorts((short) 32767, (short) 0, (short) 0, (short) 0, (short) 0, (short) 0);
        float[] out = new float[2];
        MixerMath.toStereo(b, 6, 1, out);
        assertEquals(0.6f, out[0], 1e-3f);
        assertEquals(0f, out[1], 1e-6f);
    }

    @Test
    public void sameRateIsAPassThrough() {
        float[] in = {0.1f, 0.2f, 0.3f, 0.4f};
        float[] out = new float[4];
        assertEquals(2, new MixerMath.Resampler().process(in, 2, 44100, 44100, out));
        assertArrayEquals(in, out, 0f);
    }

    @Test
    public void resamplingIsTheSameInChunksAsInOnePiece() {
        int n = 400;
        float[] in = new float[n * 2];
        for (int i = 0; i < n; i++) in[2 * i] = in[2 * i + 1] = (float) Math.sin(i * 0.05);
        float[] whole = new float[MixerMath.Resampler.maxOutput(n, 44100, 48000) * 2];
        int wholeN = new MixerMath.Resampler().process(in, n, 44100, 48000, whole);

        MixerMath.Resampler r = new MixerMath.Resampler();
        float[] chunked = new float[whole.length];
        int got = 0;
        for (int c = 0; c < n; c += 100) {
            float[] part = java.util.Arrays.copyOfRange(in, c * 2, (c + 100) * 2);
            float[] o = new float[MixerMath.Resampler.maxOutput(100, 44100, 48000) * 2];
            int m = r.process(part, 100, 44100, 48000, o);
            System.arraycopy(o, 0, chunked, got * 2, m * 2);
            got += m;
        }
        assertTrue(Math.abs(wholeN - got) <= 1);
        for (int i = 0; i < Math.min(wholeN, got) * 2; i++) assertEquals(whole[i], chunked[i], 1e-4f);
        assertEquals(n * 48000 / 44100, got, 2);
    }

    @Test
    public void gainRampsLinearlyAndNeverJumps() {
        MixerMath.SmoothGain g = new MixerMath.SmoothGain();
        g.snap(1f);
        g.setTarget(0f, 100);
        float[] src = new float[200];
        java.util.Arrays.fill(src, 1f);
        float[] mix = new float[200];
        g.mixInto(src, 100, mix);
        assertEquals(0.99f, mix[0], 1e-5f);
        assertEquals(0f, mix[2 * 99], 1e-5f);
        for (int i = 1; i < 100; i++) assertTrue(mix[2 * i - 2] - mix[2 * i] <= 0.0101f);
        float[] more = new float[2];
        g.mixInto(src, 1, more);
        assertEquals(0f, more[0], 0f);
    }

    @Test
    public void positionComesFromWhatTheOutputHasPlayed() {
        MixerMath.ConsumptionHistory h = new MixerMath.ConsumptionHistory(8);
        assertEquals(0, h.consumedAt(100));
        h.push(480, 480);
        h.push(960, 960);
        h.push(1440, 960);
        h.push(1920, 1440);
        assertEquals(720, h.consumedAt(720));
        assertEquals(960, h.consumedAt(1200));
        assertEquals(1200, h.consumedAt(1680));
        assertEquals(1440, h.consumedAt(9999));
        assertEquals(480, h.consumedAt(0));
    }

    @Test
    public void historyKeepsOnlyTheLatestCheckpoints() {
        MixerMath.ConsumptionHistory h = new MixerMath.ConsumptionHistory(2);
        h.push(100, 10);
        h.push(200, 20);
        h.push(300, 30);
        assertEquals(20, h.consumedAt(50));
        assertEquals(25, h.consumedAt(250));
    }

    @Test
    public void spliceContinuesTheOldTrackWhereTheQueueStreamStops() {
        MixerMath.MediaClock queue = new MixerMath.MediaClock(), tail = new MixerMath.MediaClock();
        queue.anchor(0, 0);
        tail.anchor(0, 200_000_000L);
        long q = queue.timeUsAt(48000L * 201, 48000);
        long t = tail.timeUsAt(48000L, 48000);
        assertEquals(201_000_000L, q);
        assertEquals(201_000_000L, t);
        assertEquals(0, MixerMath.spliceDrop(q, t, 48000, 96000, 4800));

        long behind = tail.timeUsAt(0, 48000);
        assertEquals(48000, MixerMath.spliceDrop(q, behind, 48000, 96000, 4800));
        assertEquals(-1, MixerMath.spliceDrop(q, behind, 48000, 50000, 4800));
        assertEquals(-1, MixerMath.spliceDrop(q, q + 500_000, 48000, 96000, 4800));
        assertEquals(0, MixerMath.spliceDrop(q, q + 500, 48000, 96000, 4800));
    }

    @Test
    public void aFadingGainScalesInPlace() {
        MixerMath.SmoothGain g = new MixerMath.SmoothGain();
        g.setTarget(1f, 4);
        float[] buf = {1f, 1f, 1f, 1f, 1f, 1f, 1f, 1f, 1f, 1f};
        g.applyInPlace(buf, 5);
        assertEquals(0.25f, buf[0], 1e-6f);
        assertEquals(1f, buf[6], 1e-6f);
        assertEquals(1f, buf[8], 1e-6f);
        assertEquals(1f, g.current(), 0f);
    }

    @Test
    public void playHeadCarriesForwardFromItsLastReading() {
        assertEquals(48000 + 4800, MixerMath.extrapolate(48000, 100_000_000L, 48000));
        assertEquals(48000, MixerMath.extrapolate(48000, -5, 48000));
    }
}
