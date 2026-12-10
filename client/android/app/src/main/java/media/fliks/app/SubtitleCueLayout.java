package media.fliks.app;

import android.text.Layout;
import android.text.Spannable;
import android.text.SpannableString;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.AlignmentSpan;
import android.text.style.ForegroundColorSpan;
import android.text.style.RelativeSizeSpan;

import androidx.annotation.OptIn;
import androidx.media3.common.text.Cue;
import androidx.media3.common.util.UnstableApi;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;

/** Places text cues against the player's top and bottom margins. */
@OptIn(markerClass = UnstableApi.class)
final class SubtitleCueLayout {
    /** Share of the picture width a stacked block may use. */
    private static final float BLOCK_WIDTH = 0.9f;

    private SubtitleCueLayout() {}

    /** The video picture inside the subtitle view, as shares of the view; x and y are its top-left corner. */
    static final class Picture {
        static final Picture FULL = new Picture(0f, 0f, 1f, 1f);
        final float x, y, w, h;

        private Picture(float x, float y, float w, float h) {
            this.x = x; this.y = y; this.w = w; this.h = h;
        }

        /** Clamped to the view; the full view when either extent is unknown. */
        static Picture of(float x, float y, float w, float h) {
            if (!(w > 0f) || !(h > 0f)) return FULL;
            w = Math.min(1f, w);
            h = Math.min(1f, h);
            return new Picture(Math.max(0f, Math.min(1f - w, x)), Math.max(0f, Math.min(1f - h, y)), w, h);
        }
    }

    /** An SSA vector drawing: the parser drops its override block and leaves the path commands as text. */
    private static final Pattern DRAWING = Pattern.compile("\\s*m(\\s+(-?\\d+(\\.\\d+)?|[mnlbspc]))+\\s*");

    static boolean isDrawing(CharSequence text) {
        return text != null && DRAWING.matcher(text).matches();
    }

    /** Cues pinned to a line (SSA, tx3g) bypass the padding, so each band is re-anchored against
     *  its margin; several cues of one band become a single block so they can't overlap.
     *  Positions, sizes and top-band lines are mapped from the picture into the view.
     *  {@code fontScale} scales embedded (fractional) text sizes, which bypass the fixed size. */
    static List<Cue> place(List<Cue> cues, float topMargin, float bottomMargin, Picture pic, float fontScale) {
        List<Cue> out = new ArrayList<>(cues.size());
        List<Cue> top = new ArrayList<>();
        List<Cue> bottom = new ArrayList<>();
        for (Cue raw : cues) {
            if (raw.bitmap == null && (isEmpty(raw) || isDrawing(raw.text))) continue;
            Cue c = raw.bitmap == null ? sized(readable(raw), pic, fontScale) : raw;
            if (isTop(c)) top.add(c);
            else if (isPinnedBottom(c)) bottom.add(c);
            else out.add(c.bitmap == null ? inPicture(c, pic) : c);
        }
        band(out, stack(top), Math.max(topMargin, pic.y + topMargin * pic.h), Cue.ANCHOR_TYPE_START, pic);
        band(out, stack(bottom), 1f - bottomMargin, Cue.ANCHOR_TYPE_END, pic);
        return out;
    }

    /** An embedded size is a share of the picture's height, which SubtitleView resolves against its own. */
    private static Cue sized(Cue c, Picture pic, float fontScale) {
        if (c.textSize == Cue.DIMEN_UNSET || c.textSizeType == Cue.TEXT_SIZE_TYPE_ABSOLUTE) return c;
        return c.buildUpon().setTextSize(c.textSize * pic.h * fontScale, c.textSizeType).build();
    }

    /** A dark SSA colour is meant for a light box drawn under the text, and that box is a drawing:
     *  without it the text falls back to the viewer's colour. */
    private static Cue readable(Cue c) {
        if (!(c.text instanceof Spanned)) return c;
        Spanned text = (Spanned) c.text;
        SpannableString out = null;
        for (ForegroundColorSpan span : text.getSpans(0, text.length(), ForegroundColorSpan.class)) {
            if (!isDark(span.getForegroundColor())) continue;
            if (out == null) out = new SpannableString(text);
            out.removeSpan(span);
        }
        return out == null ? c : c.buildUpon().setText(out).build();
    }

    static boolean isDark(int argb) {
        int r = (argb >> 16) & 0xff, g = (argb >> 8) & 0xff, b = argb & 0xff;
        return 0.299f * r + 0.587f * g + 0.114f * b < 64f;
    }

    /** Position, width and fractional line of a cue, from picture space into view space. */
    private static Cue inPicture(Cue c, Picture pic) {
        if (pic == Picture.FULL || c.verticalType != Cue.TYPE_UNSET) return c;
        Cue.Builder b = c.buildUpon();
        if (c.position != Cue.DIMEN_UNSET) b.setPosition(pic.x + c.position * pic.w);
        if (c.size != Cue.DIMEN_UNSET) b.setSize(c.size * pic.w);
        if (c.line != Cue.DIMEN_UNSET && c.lineType == Cue.LINE_TYPE_FRACTION) {
            b.setLine(pic.y + c.line * pic.h, Cue.LINE_TYPE_FRACTION);
        }
        return b.build();
    }

    private static void band(List<Cue> out, List<Cue> stacked, float line, int anchor, Picture pic) {
        if (stacked.isEmpty()) return;
        if (stacked.size() == 1) {
            out.add(inPicture(stacked.get(0), pic).buildUpon().setLine(line, Cue.LINE_TYPE_FRACTION)
                    .setLineAnchor(anchor).build());
        } else {
            out.add(block(stacked, line, anchor, pic));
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

    private static Cue block(List<Cue> cues, float line, int anchor, Picture pic) {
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
                .setPosition(pic.x + 0.5f * pic.w).setPositionAnchor(Cue.ANCHOR_TYPE_MIDDLE)
                .setSize(BLOCK_WIDTH * pic.w)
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
