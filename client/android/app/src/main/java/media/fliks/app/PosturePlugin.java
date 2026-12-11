package media.fliks.app;

import android.graphics.Rect;
import android.view.ViewTreeObserver;
import android.webkit.WebView;

import androidx.annotation.Nullable;
import androidx.core.content.ContextCompat;
import androidx.core.util.Consumer;
import androidx.window.java.layout.WindowInfoTrackerCallbackAdapter;
import androidx.window.layout.DisplayFeature;
import androidx.window.layout.FoldingFeature;
import androidx.window.layout.WindowInfoTracker;
import androidx.window.layout.WindowLayoutInfo;

import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

/**
 * Tabletop posture of a foldable: a half-opened horizontal fold across the window. The WebView has no
 * Device Posture or Viewport Segments API, so the hinge band is sent in CSS px from the WebView's top.
 */
@CapacitorPlugin(name = "Posture")
public class PosturePlugin extends Plugin {
    private WindowInfoTrackerCallbackAdapter tracker;
    private final Consumer<WindowLayoutInfo> onLayout = this::onLayout;
    @Nullable private FoldingFeature fold;
    // Edge-to-edge moves the WebView after the fold is reported, with no new layout info.
    private final ViewTreeObserver.OnGlobalLayoutListener onWebViewLayout = () -> {
        if (fold != null) publish();
    };
    // Read by get() on the plugin thread.
    private volatile JSObject state = flat();

    @Override
    public void load() {
        tracker = new WindowInfoTrackerCallbackAdapter(WindowInfoTracker.getOrCreate(getActivity()));
        getBridge().getWebView().getViewTreeObserver().addOnGlobalLayoutListener(onWebViewLayout);
    }

    @Override
    protected void handleOnStart() {
        tracker.addWindowLayoutInfoListener(getActivity(), ContextCompat.getMainExecutor(getContext()), onLayout);
    }

    @Override
    protected void handleOnStop() {
        tracker.removeWindowLayoutInfoListener(onLayout);
    }

    @Override
    protected void handleOnDestroy() {
        getBridge().getWebView().getViewTreeObserver().removeOnGlobalLayoutListener(onWebViewLayout);
    }

    @PluginMethod()
    public void get(PluginCall call) {
        call.resolve(state);
    }

    private void onLayout(WindowLayoutInfo info) {
        fold = null;
        for (DisplayFeature feature : info.getDisplayFeatures()) {
            if (!(feature instanceof FoldingFeature)) continue;
            FoldingFeature f = (FoldingFeature) feature;
            if (FoldingFeature.State.HALF_OPENED.equals(f.getState())
                    && FoldingFeature.Orientation.HORIZONTAL.equals(f.getOrientation())) fold = f;
        }
        publish();
    }

    private void publish() {
        JSObject next = flat();
        if (fold != null) {
            WebView webView = getBridge().getWebView();
            int[] origin = new int[2];
            webView.getLocationInWindow(origin);
            float density = getContext().getResources().getDisplayMetrics().density;
            Rect bounds = fold.getBounds();
            next.put("tabletop", true);
            next.put("hingeTop", (bounds.top - origin[1]) / density);
            next.put("hingeBottom", (bounds.bottom - origin[1]) / density);
        }
        if (next.toString().equals(state.toString())) return;
        state = next;
        notifyListeners("change", state);
    }

    private static JSObject flat() {
        JSObject s = new JSObject();
        s.put("tabletop", false);
        return s;
    }
}
