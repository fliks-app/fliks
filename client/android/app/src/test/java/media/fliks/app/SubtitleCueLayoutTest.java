package media.fliks.app;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;

import androidx.media3.common.text.Cue;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import org.junit.Test;

public class SubtitleCueLayoutTest {
    private static Cue cue(String text, float line) {
        return cue(text, line, Cue.LINE_TYPE_FRACTION);
    }

    private static Cue cue(String text, float line, int type) {
        return new Cue.Builder().setText(text).setLine(line, type)
                .setLineAnchor(Cue.ANCHOR_TYPE_END).setSize(0.3f).build();
    }

    private static List<Cue> place(Cue... cues) {
        return SubtitleCueLayout.place(Arrays.asList(cues), 0.05f, 0.1f, SubtitleCueLayout.Picture.FULL, 1f);
    }

    @Test
    public void stack_ordersByLineAndDropsRepeatedText() {
        List<Cue> s = SubtitleCueLayout.stack(Arrays.asList(
                cue("c", 0.30f), cue("a", 0.05f), cue("a", 0.05f), cue("b", 0.15f)));
        assertEquals(3, s.size());
        assertEquals("a", s.get(0).text.toString());
        assertEquals("b", s.get(1).text.toString());
        assertEquals("c", s.get(2).text.toString());
    }

    @Test
    public void stack_keepsLineTypesApart() {
        List<Cue> s = SubtitleCueLayout.stack(Arrays.asList(
                cue("n2", 2, Cue.LINE_TYPE_NUMBER), cue("f", 0.1f), cue("n0", 0, Cue.LINE_TYPE_NUMBER)));
        assertEquals("n0", s.get(0).text.toString());
        assertEquals("n2", s.get(1).text.toString());
        assertEquals("f", s.get(2).text.toString());
    }

    @Test
    public void place_loneTopCueKeepsSizeAndMovesToTopMargin() {
        Cue out = place(cue("a", 0.1f)).get(0);
        assertEquals(0.05f, out.line, 0f);
        assertEquals(Cue.ANCHOR_TYPE_START, out.lineAnchor);
        assertEquals(0.3f, out.size, 0f);
    }

    @Test
    public void place_loneBottomCueAnchorsAboveBottomMargin() {
        Cue out = place(cue("a", 0.9f)).get(0);
        assertEquals(0.9f, out.line, 1e-6f);
        assertEquals(Cue.ANCHOR_TYPE_END, out.lineAnchor);
    }

    @Test
    public void place_numberLinesClassifyBySign() {
        assertEquals(0.05f, place(cue("t", 2, Cue.LINE_TYPE_NUMBER)).get(0).line, 0f);
        assertEquals(0.9f, place(cue("b", -1, Cue.LINE_TYPE_NUMBER)).get(0).line, 1e-6f);
    }

    @Test
    public void place_leavesMidVerticalAndUnpinnedCuesUntouched() {
        Cue mid = cue("m", 0.5f);
        Cue vertical = new Cue.Builder().setText("v").setLine(0.1f, Cue.LINE_TYPE_FRACTION)
                .setVerticalType(Cue.VERTICAL_TYPE_RL).build();
        Cue unpinned = new Cue.Builder().setText("u").build();
        List<Cue> out = place(mid, vertical, unpinned);
        assertEquals(3, out.size());
        assertSame(mid, out.get(0));
        assertSame(vertical, out.get(1));
        assertSame(unpinned, out.get(2));
    }

    @Test
    public void place_dropsEmptyTextCues() {
        assertTrue(place(cue("", 0.1f)).isEmpty());
        assertEquals(1, place(cue("a", 0.1f), cue("a", 0.1f)).size());
        assertFalse(SubtitleCueLayout.isTop(cue("x", 0.5f)));
        assertTrue(SubtitleCueLayout.stack(Collections.emptyList()).isEmpty());
    }

    private static final SubtitleCueLayout.Picture LETTERBOX = SubtitleCueLayout.Picture.of(0f, 0.2f, 1f, 0.6f);
    private static final SubtitleCueLayout.Picture PILLARBOX = SubtitleCueLayout.Picture.of(0.25f, 0f, 0.5f, 1f);

    private static List<Cue> placeIn(SubtitleCueLayout.Picture pic, float fontScale, Cue... cues) {
        return SubtitleCueLayout.place(Arrays.asList(cues), 0.05f, 0.1f, pic, fontScale);
    }

    private static Cue sized(String text, float size, int sizeType) {
        return new Cue.Builder().setText(text).setTextSize(size, sizeType).build();
    }

    @Test
    public void place_scalesEmbeddedSizeByPictureHeightAndFontScale() {
        Cue out = placeIn(LETTERBOX, 1.5f, sized("a", 0.1f, Cue.TEXT_SIZE_TYPE_FRACTIONAL)).get(0);
        assertEquals(0.1f * 0.6f * 1.5f, out.textSize, 1e-6f);
        assertEquals(Cue.TEXT_SIZE_TYPE_FRACTIONAL, out.textSizeType);
    }

    @Test
    public void place_leavesAbsoluteAndUnsetSizesAlone() {
        assertEquals(20f, placeIn(LETTERBOX, 2f, sized("a", 20f, Cue.TEXT_SIZE_TYPE_ABSOLUTE)).get(0).textSize, 0f);
        assertEquals(Cue.DIMEN_UNSET, placeIn(LETTERBOX, 2f, new Cue.Builder().setText("a").build()).get(0).textSize, 0f);
    }

    @Test
    public void place_dropsDrawingCues() {
        assertTrue(place(new Cue.Builder().setText("m 0 0 l 525 0 525 110 0 110").build()).isEmpty());
        assertEquals(1, place(new Cue.Builder().setText("Level 2").build()).size());
    }

    @Test
    public void place_mapsPositionedCueIntoLetterbox() {
        Cue c = new Cue.Builder().setText("n").setLine(0.5f, Cue.LINE_TYPE_FRACTION)
                .setPosition(0.4f).setSize(0.5f).build();
        Cue out = placeIn(LETTERBOX, 1f, c).get(0);
        assertEquals(0.2f + 0.5f * 0.6f, out.line, 1e-6f);
        assertEquals(0.4f, out.position, 1e-6f);
        assertEquals(0.5f, out.size, 1e-6f);
    }

    @Test
    public void place_mapsPositionAndSizeIntoPillarbox() {
        Cue c = new Cue.Builder().setText("n").setLine(0.5f, Cue.LINE_TYPE_FRACTION)
                .setPosition(0.2f).setSize(0.4f).build();
        Cue out = placeIn(PILLARBOX, 1f, c).get(0);
        assertEquals(0.25f + 0.2f * 0.5f, out.position, 1e-6f);
        assertEquals(0.4f * 0.5f, out.size, 1e-6f);
        assertEquals(0.5f, out.line, 1e-6f);
    }

    @Test
    public void place_loneTopNoteStaysInsidePicture() {
        Cue out = placeIn(LETTERBOX, 1f, new Cue.Builder().setText("n")
                .setLine(0.02f, Cue.LINE_TYPE_FRACTION).setPosition(0.03f).setSize(0.3f).build()).get(0);
        assertEquals(0.2f + 0.05f * 0.6f, out.line, 1e-6f);
        assertEquals(0.03f, out.position, 1e-6f);
        assertEquals(0.3f, out.size, 1e-6f);
    }

    @Test
    public void picture_clampsAndFallsBackToFull() {
        assertSame(SubtitleCueLayout.Picture.FULL, SubtitleCueLayout.Picture.of(0f, 0f, 0f, 1f));
        SubtitleCueLayout.Picture p = SubtitleCueLayout.Picture.of(-0.5f, 0.9f, 1.4f, 0.5f);
        assertEquals(0f, p.x, 0f);
        assertEquals(1f, p.w, 0f);
        assertEquals(0.5f, p.y, 1e-6f);
    }
}
