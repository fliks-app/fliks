package media.fliks.app;

import android.os.Build;
import android.view.Choreographer;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.WebView;
import android.window.SplashScreenView;

import androidx.core.splashscreen.SplashScreen;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

/**
 * Keeps the launch screen over the web app until its first page has painted, then fades it: on Android 12+ the
 * system's own splash view (drawn as the maker draws it), before that a copy of the launch window.
 */
@CapacitorPlugin(name = "LaunchScreen")
public class LaunchScreenPlugin extends Plugin {
    private static final long FADE_NS = 200_000_000L;
    private static final long MAX_STEP_NS = 16_666_667L;

    private View cover;
    private volatile boolean lifted;

    @Override
    public void load() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // The page loads and renders under the system splash, which leaves once hide() is called.
            SplashScreen.installSplashScreen(getActivity()).setKeepOnScreenCondition(() -> !lifted);
            getActivity().getSplashScreen().setOnExitAnimationListener(this::fadeOnceDrawn);
        } else {
            cover = new View(getActivity());
            cover.setBackgroundResource(R.drawable.splash_themed);
            ((ViewGroup) getActivity().getWindow().getDecorView()).addView(cover,
                new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        }
    }

    @PluginMethod()
    public void hide(PluginCall call) {
        getActivity().runOnUiThread(() -> {
            lifted = true;
            if (cover != null) fadeOnceDrawn(cover);
            cover = null;
            call.resolve();
        });
    }

    /** Fades once the WebView has drawn the page as it stands, never over a blank frame. */
    private void fadeOnceDrawn(View view) {
        getBridge().getWebView().postVisualStateCallback(0, new WebView.VisualStateCallback() {
            @Override
            public void onComplete(long requestId) {
                fade(view);
            }
        });
    }

    /** Steps per drawn frame, each at most one 60 Hz frame long: a stall while the page loads pauses the fade instead of skipping it. */
    private void fade(View view) {
        Choreographer.getInstance().postFrameCallback(new Choreographer.FrameCallback() {
            private long last;
            private float done;

            @Override
            public void doFrame(long now) {
                if (last != 0) done += Math.min(now - last, MAX_STEP_NS) / (float) FADE_NS;
                last = now;
                if (done < 1f) {
                    view.setAlpha(1f - done);
                    Choreographer.getInstance().postFrameCallback(this);
                } else {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && view instanceof SplashScreenView) {
                        ((SplashScreenView) view).remove();
                    } else if (view.getParent() != null) {
                        ((ViewGroup) view.getParent()).removeView(view);
                    }
                    // Removing the splash view restores the bars it captured, before edge-to-edge.
                    ((MainActivity) getActivity()).reapplyEdgeToEdge();
                }
            }
        });
    }
}
