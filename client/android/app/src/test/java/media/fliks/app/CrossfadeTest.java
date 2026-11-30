package media.fliks.app;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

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
    public void curvesAreLinearAndSumToOne() {
        assertEquals(1f, Crossfade.outLevel(0f), 1e-6);
        assertEquals(0f, Crossfade.inLevel(0f), 1e-6);
        assertEquals(0f, Crossfade.outLevel(1f), 1e-6);
        assertEquals(1f, Crossfade.inLevel(1f), 1e-6);
        for (float p = 0; p <= 1; p += 0.1f) {
            float o = Crossfade.outLevel(p), i = Crossfade.inLevel(p);
            assertEquals(1f, o + i, 1e-5);
            assertEquals(p, i, 1e-6);
        }
    }

    @Test
    public void fadeOutIsTheClampedTailOnlyWhenANextTrackWillFade() {
        assertEquals(5_000, Crossfade.fadeOutMs(true, true, 5, 200_000, 180_000));
        assertEquals(3_000, Crossfade.fadeOutMs(true, true, 5, 200_000, 7_000));
        assertEquals(5_000, Crossfade.fadeOutMs(true, true, 5, 200_000, -1));
        assertEquals(0, Crossfade.fadeOutMs(false, true, 5, 200_000, 180_000));
        assertEquals(0, Crossfade.fadeOutMs(true, false, 5, 200_000, 180_000));
        assertEquals(0, Crossfade.fadeOutMs(true, true, 0, 200_000, 180_000));
        assertEquals(0, Crossfade.fadeOutMs(true, true, 5, -1, 180_000));
    }

    @Test
    public void aTrackEnteredPastTheFadeStartPlaysOutWhole() {
        assertFalse(Crossfade.pastGrace(5_000, 5_000));
        assertFalse(Crossfade.pastGrace(3_600, 5_000));
        assertTrue(Crossfade.pastGrace(3_400, 5_000));
        assertFalse(Crossfade.pastGrace(100, 0));
    }
}
