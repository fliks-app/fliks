package media.fliks.app;

import android.text.Layout;
import android.text.Spannable;
import android.text.SpannableStringBuilder;
import android.text.style.AlignmentSpan;
import android.text.style.RelativeSizeSpan;

import androidx.annotation.OptIn;
import androidx.media3.common.text.Cue;
import androidx.media3.common.util.UnstableApi;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Places text cues against the player's top and bottom margins. */
@OptIn(markerClass = UnstableApi.class)
final class SubtitleCueLayout {
    /** Share of the picture width a stacked block may use. */
    private static final float BLOCK_WIDTH = 0.9f;

    private SubtitleCueLayout() {}

    /** Cues pinned to a line (SSA, tx3g) bypass the padding, so each band is re-anchored against
     *  its margin; several cues of one band become a single block so they can't overlap.
     *  {@code pictureWidth} is the picture's share of the view width, in (0, 1]. */
    static List<Cue> place(List<Cue> cues, float topMargin, float bottomMargin, float pictureWidth) {
        List<Cue> out = new ArrayList<>(cues.size());
        List<Cue> top = new ArrayList<>();
        List<Cue> bottom = new ArrayList<>();
        for (Cue c : cues) {
            if (c.bitmap == null && isEmpty(c)) continue;
            if (isTop(c)) top.add(c);
            else if (isPinnedBottom(c)) bottom.add(c);
            else out.add(c);
        }
        band(out, stack(top), topMargin, Cue.ANCHOR_TYPE_START, pictureWidth);
        band(out, stack(bottom), 1f - bottomMargin, Cue.ANCHOR_TYPE_END, pictureWidth);
        return out;
    }

    private static void band(List<Cue> out, List<Cue> stacked, float line, int anchor, float width) {
        if (stacked.isEmpty()) return;
        if (stacked.size() == 1) {
            out.add(stacked.get(0).buildUpon().setLine(line, Cue.LINE_TYPE_FRACTION)
                    .setLineAnchor(anchor).build());
        } else {
            out.add(block(stacked, line, anchor, width));
        }
    }

    /** Visible order of one band: by line within each line type, repeated texts (layered
     *  border/glow/fill signs) shown once. */
    static List<Cue> stack(List<Cue> band) {
        Map<Integer, List<Cue>> byType = new LinkedHashMap<>();
        for (Cue c : band) byType.computeIfAbsent(c.lineType, k -> new ArrayList<>()).add(c);
        Map<String, Cue> unique = new LinkedHashMap<>();
        for (List<Cue> group : byType.values()) {
            group.sort(Comparator.comparingDouble(c -> c.line));
            for (Cue c : group) unique.putIfAbsent(c.text.toString(), c);
        }
        return new ArrayList<>(unique.values());
    }

    private static Cue block(List<Cue> cues, float line, int anchor, float pictureWidth) {
        Cue first = cues.get(0);
        SpannableStringBuilder text = new SpannableStringBuilder();
        for (Cue c : cues) {
            if (text.length() > 0) text.append('\n');
            int start = text.length();
            text.append(c.text);
            int end = text.length();
            Layout.Alignment align = c.textAlignment != null
                    ? c.textAlignment : Layout.Alignment.ALIGN_CENTER;
            text.setSpan(new AlignmentSpan.Standard(align), start, end,
                    Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            if (c.textSize != first.textSize && c.textSize != Cue.DIMEN_UNSET
                    && first.textSize > 0 && c.textSizeType == first.textSizeType) {
                text.setSpan(new RelativeSizeSpan(c.textSize / first.textSize), start, end,
                        Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
        }
        return new Cue.Builder().setText(text)
                .setTextSize(first.textSize, first.textSizeType)
                .setTextAlignment(Layout.Alignment.ALIGN_CENTER)
                .setPosition(0.5f).setPositionAnchor(Cue.ANCHOR_TYPE_MIDDLE)
                .setSize(BLOCK_WIDTH * pictureWidth)
                .setLine(line, Cue.LINE_TYPE_FRACTION).setLineAnchor(anchor).build();
    }

    private static boolean isEmpty(Cue c) {
        return c.text == null || c.text.length() == 0;
    }

    private static boolean isPinned(Cue c) {
        return c.line != Cue.DIMEN_UNSET && c.verticalType == Cue.TYPE_UNSET && c.bitmap == null;
    }

    static boolean isTop(Cue c) {
        return isPinned(c) && (c.lineType == Cue.LINE_TYPE_FRACTION ? c.line < 0.4f : c.line >= 0);
    }

    static boolean isPinnedBottom(Cue c) {
        return isPinned(c) && (c.lineType == Cue.LINE_TYPE_FRACTION ? c.line > 0.6f : c.line < 0);
    }
}
