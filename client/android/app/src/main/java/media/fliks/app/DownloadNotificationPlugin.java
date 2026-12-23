package media.fliks.app;

import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import androidx.annotation.Nullable;
import androidx.annotation.OptIn;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.offline.Download;
import androidx.media3.exoplayer.offline.DownloadService;
import androidx.media3.exoplayer.offline.DownloadCursor;
import androidx.media3.exoplayer.offline.DownloadManager;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;

import com.getcapacitor.JSArray;
import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

/**
 * Capacitor plugin bridging ExoPlayer's DownloadManager ↔ WebView.
 * All download logic is handled by Media3 — this plugin just provides
 * the JS interface and emits progress events.
 */
@CapacitorPlugin(name = "DownloadNotification")
@OptIn(markerClass = UnstableApi.class)
public class DownloadNotificationPlugin extends Plugin {

    private static final String TAG = "DownloadNotification";
    private static DownloadNotificationPlugin instance;
    /** A notification tap that arrived before the WebView listened. */
    private static boolean pendingOpenDownloads;

    @Override
    public void load() {
        instance = this;
        // Initialize DownloadManager early so its event listener is registered
        // before any download starts (listener lives in FlixDownloadUtil).
        FlixDownloadUtil.getDownloadManager(getContext());
        // Media3 builds the manager paused and only the service resumes it, so unfinished downloads wait for a command otherwise.
        try {
            DownloadService.start(getContext(), FlixDownloadService.class);
        } catch (IllegalStateException e) {
            Log.w("DownloadNotification", "service start refused: " + e.getMessage());
        }
    }

    @Override
    protected void handleOnDestroy() {
        if (instance == this) instance = null;
    }

    /** Emit event to WebView JS (called from FlixDownloadUtil listener) */
    public static void emitEvent(String eventName, JSObject data) {
        if (instance != null) {
            instance.notifyListeners(eventName, data);
        }
    }

    /** A notification tap asked for the downloads page; held until the WebView asks when it isn't up yet. */
    public static void openDownloads() {
        if (instance != null && instance.hasListeners("openDownloads")) {
            instance.notifyListeners("openDownloads", new JSObject());
        } else {
            pendingOpenDownloads = true;
        }
    }

    /** Whether a notification tap is waiting; reading it clears it. */
    @PluginMethod()
    public void consumeOpenDownloads(PluginCall call) {
        JSObject result = new JSObject();
        result.put("pending", pendingOpenDownloads);
        pendingOpenDownloads = false;
        call.resolve(result);
    }

    /** Free and total bytes on the volume holding the downloads. */
    @PluginMethod()
    public void getFreeSpace(PluginCall call) {
        long[] space = FlixDownloadUtil.getSpace(getContext());
        JSObject result = new JSObject();
        result.put("freeBytes", space[0]);
        result.put("totalBytes", space[1]);
        call.resolve(result);
    }

    /** Start an HLS download via ExoPlayer DownloadManager. */
    @PluginMethod()
    public void startDownload(PluginCall call) {
        String id = call.getString("id", "");
        String hlsUrl = call.getString("hlsUrl", "");

        if (id.isEmpty() || hlsUrl.isEmpty()) {
            call.reject("id and hlsUrl are required");
            return;
        }

        FlixDownloadUtil.startDownload(getContext(), id, hlsUrl, call.getString("notifTitle", ""));
        call.resolve();
    }

    /** Translated notification wording and channel name, persisted for service restarts. */
    @PluginMethod()
    public void setNotificationCopy(PluginCall call) {
        FlixDownloadNotifications.setCopy(getContext(), call.getData());
        call.resolve();
    }

    /** Remove a download in any state, failed included: its index entry and cached segments go. Waits for removal. */
    @PluginMethod()
    public void removeDownload(PluginCall call) {
        String id = call.getString("id", "");
        try {
            // Nothing in the index (already removed): no removal event will come.
            if (FlixDownloadUtil.getDownloadIndex(getContext()).getDownload(id) == null) {
                call.resolve();
                return;
            }
        } catch (java.io.IOException e) {
            Log.w(TAG, "download index read failed: " + e.getMessage());
        }
        DownloadManager dm = FlixDownloadUtil.getDownloadManager(getContext());
        AtomicBoolean done = new AtomicBoolean(false);
        DownloadManager.Listener listener = new DownloadManager.Listener() {
            @Override
            public void onDownloadRemoved(DownloadManager manager, Download download) {
                if (download.request.id.equals(id) && done.compareAndSet(false, true)) {
                    dm.removeListener(this);
                    call.resolve();
                }
            }
        };
        dm.addListener(listener);
        FlixDownloadUtil.removeDownload(getContext(), id);
        // Timeout fallback — resolve after 3s if event never fires
        new Handler(Looper.getMainLooper()).postDelayed(() -> {
            if (done.compareAndSet(false, true)) {
                dm.removeListener(listener);
                call.resolve();
            }
        }, 3000);
    }

    /** Cap concurrent transfers, from the device setting. */
    @PluginMethod()
    public void setMaxConcurrentDownloads(PluginCall call) {
        FlixDownloadUtil.setMaxParallelDownloads(call.getInt("max", 3));
        call.resolve();
    }

    @PluginMethod()
    public void setWifiOnly(PluginCall call) {
        FlixDownloadNetwork.setWifiOnly(getContext(), Boolean.TRUE.equals(call.getBoolean("enabled", false)));
        call.resolve();
    }

    /** Lets this download use mobile data despite Wi-Fi only. */
    @PluginMethod()
    public void allowMobileData(PluginCall call) {
        FlixDownloadNetwork.allowMobileData(getContext(), call.getString("id"));
        call.resolve();
    }

    @PluginMethod()
    public void pauseDownload(PluginCall call) {
        FlixDownloadUtil.pauseDownload(getContext(), call.getString("id"));
        call.resolve();
    }

    @PluginMethod()
    public void resumeDownload(PluginCall call) {
        FlixDownloadUtil.resumeDownload(getContext(), call.getString("id"));
        call.resolve();
    }

    /**
     * Every download the daemon knows about, in flight or finished.
     *
     * Built from the persistent index rather than {@code getCurrentDownloads()}:
     * the DownloadManager loads that table asynchronously after construction, so
     * a call landing before it finishes — which is exactly what happens on app
     * start, when the WebView reconciles — sees an empty list and reports live
     * transfers as gone. Live objects are layered on top for fresher progress.
     */
    @PluginMethod()
    public void getDownloads(PluginCall call) {
        try {
            Map<String, Download> byId = new LinkedHashMap<>();
            try (DownloadCursor cursor =
                     FlixDownloadUtil.getDownloadIndex(getContext()).getDownloads()) {
                while (cursor.moveToNext()) {
                    Download dl = cursor.getDownload();
                    byId.put(dl.request.id, dl);
                }
            }
            DownloadManager dm = FlixDownloadUtil.getDownloadManager(getContext());
            int notMet = dm.getNotMetRequirements();
            if (dm.isInitialized()) {
                for (Download dl : dm.getCurrentDownloads()) {
                    byId.put(dl.request.id, dl);
                }
            }

            JSArray arr = new JSArray();
            for (Download dl : byId.values()) {
                arr.put(FlixDownloadUtil.describe(getContext(), dl, notMet));
            }
            JSObject result = new JSObject();
            result.put("downloads", arr.toString());
            call.resolve(result);
        } catch (Exception e) {
            Log.w(TAG, "getDownloads failed: " + e.getMessage());
            JSObject result = new JSObject();
            result.put("downloads", "[]");
            call.resolve(result);
        }
    }

    /** Check if a download exists and is completed. */
    @PluginMethod()
    public void isDownloaded(PluginCall call) {
        try {
            String id = call.getString("id", "");
            // The index, not the manager: a synchronous DB read that works even
            // before the DownloadManager finishes loading.
            Download dl = FlixDownloadUtil.getDownloadIndex(getContext()).getDownload(id);
            boolean found = dl != null && dl.state == Download.STATE_COMPLETED;
            JSObject result = new JSObject();
            result.put("downloaded", found);
            call.resolve(result);
        } catch (Exception e) {
            JSObject result = new JSObject();
            result.put("downloaded", false);
            call.resolve(result);
        }
    }

    /** Bytes the download occupies in the cache. Zero when it isn't there. */
    @PluginMethod()
    public void getDownloadSize(PluginCall call) {
        JSObject result = new JSObject();
        try {
            String id = call.getString("id", "");
            Download dl = FlixDownloadUtil.getDownloadIndex(getContext()).getDownload(id);
            result.put("bytes", dl == null ? 0 : dl.getBytesDownloaded());
        } catch (Exception e) {
            result.put("bytes", 0);
        }
        call.resolve(result);
    }
}
