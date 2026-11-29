package media.fliks.app;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class CrossfadeTest {
    @Test
    public void clampsToHalfTheTrackAndTheMaximum() {
        assertEquals(5, Crossfade.clampSeconds(5, 200_000));
        assertEquals(12, Crossfade.clampSeconds(30, 600_000));
        assertEquals(3, Crossfade.clampSeconds(5, 7_000));
        assertEquals(0, Crossfade.clampSeconds(5, 1_500));
        assertEquals(0, Crossfade.clampSeconds(5, -1));
        assertEquals(0, Crossfade.clampSeconds(0, 200_000));
    }

    @Test
    public void progressRunsFromStartToEndOfTrack() {
        assertEquals(0f, Crossfade.progress(5_000, 5_000), 1e-6);
        assertEquals(0.5f, Crossfade.progress(2_500, 5_000), 1e-6);
        assertEquals(1f, Crossfade.progress(0, 5_000), 1e-6);
        assertEquals(1f, Crossfade.progress(-40, 5_000), 1e-6);
        assertEquals(1f, Crossfade.progress(10, 0), 1e-6);
    }

    @Test
    public void curvesKeepConstantPower() {
        assertEquals(1f, Crossfade.outLevel(0f), 1e-6);
        assertEquals(0f, Crossfade.inLevel(0f), 1e-6);
        assertEquals(0f, Crossfade.outLevel(1f), 1e-6);
        assertEquals(1f, Crossfade.inLevel(1f), 1e-6);
        for (float p = 0; p <= 1; p += 0.1f) {
            float o = Crossfade.outLevel(p), i = Crossfade.inLevel(p);
            assertEquals(1f, o * o + i * i, 1e-5);
        }
    }
}
