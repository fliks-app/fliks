package media.fliks.app;

import android.animation.ValueAnimator;
import android.app.Activity;
import android.content.Context;
import android.graphics.Bitmap;
import android.os.Build;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ImageView;

import androidx.annotation.OptIn;
import androidx.media3.common.text.Cue;
import androidx.media3.common.text.CueGroup;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.ui.CaptionStyleCompat;
import androidx.media3.ui.SubtitleView;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Owns the two on-screen subtitle layers for the native player:
 *
 * <ul>
 *   <li>{@code subtitleView} — ExoPlayer's {@link SubtitleView} for text cues,
 *       full-screen and bottom-anchored.</li>
 *   <li>{@code imageView} — our own {@link ImageView} for bitmap cues
 *       (PGS/VOBSUB), which {@link SubtitleView} stretches and squishes. Sized
 *       per-cue and pinned to the bottom of the screen.</li>
 * </ul>
 *
 * Text cues keep their default rendering; only bitmap cues go through the
 * custom sizing path.
 */
@OptIn(markerClass = UnstableApi.class)
class SubtitleOverlay {
    private SubtitleView subtitleView;
    private ImageView imageView;
    private final SurfaceView surfaceView;
    private float bottomMargin;
    private float topMargin = 0.05f;
    private List<Cue> rawCues = Collections.emptyList();
    private ValueAnimator marginAnim;

    SubtitleOverlay(Context ctx, ViewGroup webViewParent, FrameLayout wrapper, SurfaceView surfaceView) {
        this.surfaceView = surfaceView;

        // Z-order: 0=wrapper (video) → 1=subtitleView → 2=imageView → 3+=WebView
        subtitleView = new SubtitleView(ctx);
        webViewParent.addView(subtitleView, 1, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        subtitleView.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or_, ob) -> {
            applyTextSize();
        });
        // Added to `wrapper` (a FrameLayout we own) so the gravity-bearing
        // FrameLayout.LayoutParams cast stays valid regardless of the host
        // WebView parent's layout type.
        imageView = new ImageView(ctx);
        imageView.setVisibility(View.GONE);
        wrapper.addView(imageView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL));
    }

    void onCues(CueGroup cueGroup) {
        List<Cue> textCues = new ArrayList<>();
        Cue bitmapCue = null;
        for (Cue c : cueGroup.cues) {
            if (c.bitmap != null) { if (bitmapCue == null) bitmapCue = c; }
            else textCues.add(c);
        }
        rawCues = textCues;
        renderTextCues();
        renderImageCue(bitmapCue);
    }

    private void renderTextCues() {
        if (subtitleView == null) return;
        List<Cue> out = new ArrayList<>(rawCues.size());
        for (Cue c : rawCues) out.add(placed(c));
        subtitleView.setBottomPaddingFraction(bottomMargin);
        subtitleView.setCues(out);
    }

    /** Drop any on-screen cue (e.g. before a seek or fresh load). */
    void clear() {
        rawCues = Collections.emptyList();
        if (subtitleView != null) subtitleView.setCues(rawCues);
        renderImageCue(null);
    }

    /** Text height as a fraction of the surface's short side, which is invariant
     *  across rotation and fill mode — unlike the letterboxed picture. */
    private static final float TEXT_SIZE_FRACTION = 0.035f;

    /** Floor under the fraction, for a surface too short to reach a readable
     *  size from it alone. */
    private static final float MIN_TEXT_SIZE_SP = 18f;

    /** Larger share for the small PiP window, which gets no floor (it would dwarf the picture). */
    private static final float PIP_TEXT_SIZE_FRACTION = 0.09f;

    private float fontScale = 1f;

    /** Bottom padding only moves cues without a `line:`; top cues are re-anchored
     *  in placed(), so each group keeps its own margin. */
    void applyStyle(CaptionStyleCompat style, float fontScale, float bottomMarginFraction,
                    float topMarginFraction) {
        if (subtitleView == null) return;
        subtitleView.setStyle(style);
        this.fontScale = fontScale;
        applyTextSize();
        animateMargins(bottomMarginFraction, topMarginFraction);
    }

    /** Glides on-screen cues to the new margins, matching the web cue transition (200ms). */
    private void animateMargins(float bottom, float top) {
        if (marginAnim != null) marginAnim.cancel();
        float b0 = bottomMargin, t0 = topMargin;
        marginAnim = ValueAnimator.ofFloat(0f, 1f).setDuration(200);
        marginAnim.addUpdateListener(a -> {
            float f = a.getAnimatedFraction();
            bottomMargin = b0 + (bottom - b0) * f;
            topMargin = t0 + (top - t0) * f;
            renderTextCues();
        });
        marginAnim.start();
    }

    /** A decoder that pins bottom cues to a line (SSA, tx3g) bypasses the bottom
     *  padding, so those are re-anchored against the margin too. */
    private Cue placed(Cue c) {
        if (isTopCue(c)) {
            return c.buildUpon().setLine(topMargin, Cue.LINE_TYPE_FRACTION)
                    .setLineAnchor(Cue.ANCHOR_TYPE_START).build();
        }
        boolean pinnedBottom = c.line != Cue.DIMEN_UNSET
                && (c.lineType == Cue.LINE_TYPE_FRACTION ? c.line > 0.6f : c.line < 0);
        if (!pinnedBottom) return c;
        return c.buildUpon()
                .setLine(1f - bottomMargin,
                        Cue.LINE_TYPE_FRACTION)
                .setLineAnchor(Cue.ANCHOR_TYPE_END).build();
    }

    private static boolean isTopCue(Cue c) {
        if (c.line == Cue.DIMEN_UNSET) return false;
        return c.lineType == Cue.LINE_TYPE_FRACTION ? c.line < 0.4f : c.line >= 0;
    }

    private void applyTextSize() {
        if (subtitleView == null) return;
        boolean pip = isInPip();
        float minPx = pip ? 0 : TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_SP, MIN_TEXT_SIZE_SP * fontScale,
                subtitleView.getResources().getDisplayMetrics());
        int shortSide = Math.min(subtitleView.getWidth(), subtitleView.getHeight());
        subtitleView.setFixedTextSize(TypedValue.COMPLEX_UNIT_PX,
                Math.max(shortSide * (pip ? PIP_TEXT_SIZE_FRACTION : TEXT_SIZE_FRACTION) * fontScale, minPx));
    }

    private boolean isInPip() {
        Context c = subtitleView.getContext();
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && c instanceof Activity
                && ((Activity) c).isInPictureInPictureMode();
    }

    /** Dim text cues when the screen is at max brightness (HDR mode). */
    void setTextAlpha(float alpha) {
        if (subtitleView != null) subtitleView.setAlpha(alpha);
    }

    /** Text subtitles follow the video's viewport; bitmap ones already live inside the wrapper. */
    void setViewport(int[] box) {
        if (subtitleView != null) NativePlayerPlugin.place(subtitleView, box);
    }

    void detach() {
        if (marginAnim != null) marginAnim.cancel();
        if (subtitleView != null) {
            ViewGroup parent = (ViewGroup) subtitleView.getParent();
            if (parent != null) parent.removeView(subtitleView);
            subtitleView = null;
        }
        if (imageView != null) {
            ViewGroup parent = (ViewGroup) imageView.getParent();
            if (parent != null) parent.removeView(imageView);
            imageView = null;
        }
    }

    private void renderImageCue(Cue cue) {
        if (imageView == null) return;
        if (cue == null || cue.bitmap == null) {
            imageView.setImageBitmap(null);
            imageView.setVisibility(View.GONE);
            return;
        }
        Bitmap bmp = cue.bitmap;
        ViewGroup parent = (ViewGroup) imageView.getParent();
        int screenH = parent != null && parent.getHeight() > 0 ? parent.getHeight() : 0;
        int screenW = parent != null && parent.getWidth() > 0 ? parent.getWidth() : 0;
        int videoW = surfaceView != null && surfaceView.getWidth() > 0
                ? surfaceView.getWidth() : screenW;
        int videoH = surfaceView != null && surfaceView.getHeight() > 0
                ? surfaceView.getHeight() : screenH;
        int targetW, targetH;
        if (cue.size != Cue.DIMEN_UNSET && videoW > 0) {
            targetW = Math.round(cue.size * videoW);
            targetH = Math.round(targetW * (float) bmp.getHeight() / bmp.getWidth());
        } else if (cue.bitmapHeight != Cue.DIMEN_UNSET && videoH > 0) {
            targetH = Math.round(cue.bitmapHeight * videoH);
            targetW = Math.round(targetH * (float) bmp.getWidth() / bmp.getHeight());
        } else {
            targetW = bmp.getWidth();
            targetH = bmp.getHeight();
        }
        // Portrait video is ~half as wide as landscape, so the proportional
        // size reads as tiny — boost it (capped to the screen width).
        if (screenW > 0 && screenH > screenW) {
            targetW = Math.round(targetW * 1.6f);
            targetH = Math.round(targetH * 1.6f);
        }
        // A crop or fill sizes the SurfaceView past the screen, so videoW can
        // exceed screenW; clamp so a PGS cue never overflows the visible area.
        if (screenW > 0 && targetW > screenW) {
            targetH = Math.round(targetH * (float) screenW / targetW);
            targetW = screenW;
        }
        targetW = Math.max(1, targetW);
        targetH = Math.max(1, targetH);
        ViewGroup.LayoutParams raw = imageView.getLayoutParams();
        FrameLayout.LayoutParams lp = raw instanceof FrameLayout.LayoutParams
                ? (FrameLayout.LayoutParams) raw
                : new FrameLayout.LayoutParams(targetW, targetH,
                        Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL);
        lp.width = targetW;
        lp.height = targetH;
        lp.bottomMargin = screenH > 0 ? Math.round(screenH * 0.06f) : 0;
        imageView.setLayoutParams(lp);
        imageView.setScaleType(ImageView.ScaleType.FIT_XY);
        imageView.setImageBitmap(bmp);
        imageView.setVisibility(View.VISIBLE);
    }
}
