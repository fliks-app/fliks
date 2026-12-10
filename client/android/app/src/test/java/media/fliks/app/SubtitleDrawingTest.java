package media.fliks.app;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class SubtitleDrawingTest {
    @Test
    public void drawingCommandsAreRecognised() {
        assertTrue(SubtitleOverlay.isDrawing("m 0 0 l 525 0 525 110 0 110"));
        assertTrue(SubtitleOverlay.isDrawing("m 95 302 l 108 292 254 292 b 268 302 268 318 254 325"));
        assertTrue(SubtitleOverlay.isDrawing(" m 0 0 l 205.5 0 205.5 -1 0 1 "));
    }

    @Test
    public void dialogueIsKept() {
        assertFalse(SubtitleOverlay.isDrawing(null));
        assertFalse(SubtitleOverlay.isDrawing(""));
        assertFalse(SubtitleOverlay.isDrawing("m"));
        assertFalse(SubtitleOverlay.isDrawing("m 0 0 is not a path"));
        assertFalse(SubtitleOverlay.isDrawing("Level 2"));
        assertFalse(SubtitleOverlay.isDrawing("1 500"));
    }

    @Test
    public void onlyDarkColoursFallBackToTheViewerColour() {
        assertTrue(SubtitleOverlay.isDark(0xFF000000));
        assertTrue(SubtitleOverlay.isDark(0xFF292929));
        assertFalse(SubtitleOverlay.isDark(0xFFFFFFFF));
        assertFalse(SubtitleOverlay.isDark(0xFFFCFCB4));
        assertFalse(SubtitleOverlay.isDark(0xFFC40838));
    }
}
