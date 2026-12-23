package media.fliks.app;

import android.content.Context;
import android.content.SharedPreferences;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Handler;
import android.os.Looper;

import androidx.annotation.OptIn;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.offline.Download;
import androidx.media3.exoplayer.offline.DownloadManager;
import androidx.media3.exoplayer.offline.DownloadService;
import androidx.media3.exoplayer.scheduler.Requirements;

import java.util.HashSet;
import java.util.Set;

/** Wi-Fi only, and the downloads the user lets through it. Media3 has one requirement for the whole
 *  queue, so letting one use mobile data holds the others by their stop reason. */
@OptIn(markerClass = UnstableApi.class)
final class FlixDownloadNetwork {
    /** Stop reason of a download held while another one uses mobile data; 1 is the user's pause. */
    static final int HELD_FOR_WIFI = 2;
    private static final String PREFS = "fliks_download_network";
    private static final String WIFI_ONLY = "wifiOnly";
    private static final String ALLOWED = "mobileData";
    private static final Handler main = new Handler(Looper.getMainLooper());
    /** Whether the queue's requirement is open for an allowed download right now. */
    private static volatile boolean open;

    static void setWifiOnly(Context ctx, boolean value) {
        prefs(ctx).edit().putBoolean(WIFI_ONLY, value).apply();
        applyLater(ctx);
    }

    static void allowMobileData(Context ctx, String id) {
        Set<String> ids = new HashSet<>(allowed(ctx));
        ids.add(id);
        prefs(ctx).edit().putStringSet(ALLOWED, ids).apply();
        applyLater(ctx);
    }

    static void forget(Context ctx, String id) {
        Set<String> ids = new HashSet<>(allowed(ctx));
        if (!ids.remove(id)) return;
        prefs(ctx).edit().putStringSet(ALLOWED, ids).apply();
        applyLater(ctx);
    }

    static Requirements requirements(Context ctx) {
        return new Requirements(wifiOnly(ctx) ? Requirements.NETWORK_UNMETERED : Requirements.NETWORK);
    }

    /** The stop reason a download the user did not pause runs under. */
    static int stopReason(Context ctx, String id) {
        return open && !allowed(ctx).contains(id) ? HELD_FOR_WIFI : Download.STOP_REASON_NONE;
    }

    static void watch(Context ctx) {
        ConnectivityManager connectivity = ctx.getSystemService(ConnectivityManager.class);
        if (connectivity == null) return;
        connectivity.registerDefaultNetworkCallback(new ConnectivityManager.NetworkCallback() {
            @Override
            public void onCapabilitiesChanged(Network network, NetworkCapabilities capabilities) {
                applyLater(ctx);
            }

            @Override
            public void onLost(Network network) {
                applyLater(ctx);
            }
        });
    }

    static void applyLater(Context ctx) {
        Context app = ctx.getApplicationContext();
        main.post(() -> apply(app));
    }

    /** Main thread only, as the manager is. */
    private static void apply(Context ctx) {
        DownloadManager manager = FlixDownloadUtil.getDownloadManager(ctx);
        Set<String> ids = allowed(ctx);
        open = shouldOpen(ctx, manager, ids);
        if (open) {
            // Held before the requirement opens: nothing else may touch mobile data.
            for (Download download : manager.getCurrentDownloads()) {
                if (download.stopReason == Download.STOP_REASON_NONE && !ids.contains(download.request.id)) {
                    manager.setStopReason(download.request.id, HELD_FOR_WIFI);
                }
            }
            manager.setRequirements(new Requirements(Requirements.NETWORK));
            return;
        }
        manager.setRequirements(requirements(ctx));
        boolean released = false;
        for (Download download : manager.getCurrentDownloads()) {
            if (download.stopReason != HELD_FOR_WIFI) continue;
            manager.setStopReason(download.request.id, Download.STOP_REASON_NONE);
            released = true;
        }
        if (!released) return;
        try {
            DownloadService.start(ctx, FlixDownloadService.class);
        } catch (IllegalStateException ignored) {
            // In the background: the manager runs on without its notification.
        }
    }

    private static boolean shouldOpen(Context ctx, DownloadManager manager, Set<String> ids) {
        if (!wifiOnly(ctx) || ids.isEmpty() || !manager.isInitialized()) return false;
        ConnectivityManager connectivity = ctx.getSystemService(ConnectivityManager.class);
        if (connectivity == null || !connectivity.isActiveNetworkMetered()) return false;
        for (Download download : manager.getCurrentDownloads()) {
            if (download.stopReason == Download.STOP_REASON_NONE && ids.contains(download.request.id)) return true;
        }
        return false;
    }

    private static boolean wifiOnly(Context ctx) {
        return prefs(ctx).getBoolean(WIFI_ONLY, false);
    }

    private static Set<String> allowed(Context ctx) {
        return prefs(ctx).getStringSet(ALLOWED, java.util.Collections.emptySet());
    }

    private static SharedPreferences prefs(Context ctx) {
        return ctx.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }
}
