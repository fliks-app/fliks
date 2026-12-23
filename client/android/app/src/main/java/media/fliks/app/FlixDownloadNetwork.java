package media.fliks.app;

import android.content.Context;
import android.content.SharedPreferences;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import androidx.annotation.OptIn;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.offline.Download;
import androidx.media3.exoplayer.offline.DownloadCursor;
import androidx.media3.exoplayer.offline.DownloadIndex;
import androidx.media3.exoplayer.offline.DownloadManager;
import androidx.media3.exoplayer.offline.DownloadService;

import java.io.IOException;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** What the queue waits for: a network, and Wi-Fi when asked, held by stop reason. Not Media3's requirement,
 *  which wants a network Android validated against the internet: a server at home needs none. */
@OptIn(markerClass = UnstableApi.class)
final class FlixDownloadNetwork {
    /** Stop reasons; 1 is the user's pause. */
    static final int PAUSED = 1;
    static final int HELD_FOR_WIFI = 2;
    static final int HELD_FOR_NETWORK = 3;
    private static final String PREFS = "fliks_download_network";
    private static final String WIFI_ONLY = "wifiOnly";
    private static final String ALLOWED = "mobileData";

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

    /** The stop reason a download the user did not pause runs under. */
    static int stopReason(Context ctx, String id) {
        ConnectivityManager connectivity = ctx.getSystemService(ConnectivityManager.class);
        if (connectivity == null) return Download.STOP_REASON_NONE;
        NetworkCapabilities network = connectivity.getNetworkCapabilities(connectivity.getActiveNetwork());
        // A sign-in page answers for the server: nothing is fetched until it is passed.
        boolean usable = network != null && !network.hasCapability(NetworkCapabilities.NET_CAPABILITY_CAPTIVE_PORTAL);
        return holdReason(usable, connectivity.isActiveNetworkMetered(), wifiOnly(ctx) && !allowed(ctx).contains(id));
    }

    static int holdReason(boolean usable, boolean metered, boolean needsWifi) {
        if (!usable) return HELD_FOR_NETWORK;
        return needsWifi && metered ? HELD_FOR_WIFI : Download.STOP_REASON_NONE;
    }

    /** What a stop reason says the download waits for, or null. */
    static String waitingFor(int stopReason) {
        if (stopReason == HELD_FOR_NETWORK) return "waiting_network";
        return stopReason == HELD_FOR_WIFI ? "waiting_wifi" : null;
    }

    /** Called before anything resumes the manager, so nothing left from the last run starts where it may not. */
    static void watch(Context ctx, DownloadManager manager, DownloadIndex index) {
        try (DownloadCursor cursor = index.getDownloads(
            Download.STATE_QUEUED, Download.STATE_DOWNLOADING, Download.STATE_RESTARTING, Download.STATE_STOPPED
        )) {
            while (cursor.moveToNext()) {
                hold(ctx, manager, cursor.getDownload(), false);
                hold(ctx, manager, cursor.getDownload(), true);
            }
        } catch (IOException e) {
            Log.w("FlixDownloadNetwork", "download list unreadable: " + e.getMessage());
        }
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
        new Handler(Looper.getMainLooper()).post(() -> apply(app));
    }

    /** Main thread only, as the manager is. */
    private static void apply(Context ctx) {
        DownloadManager manager = FlixDownloadUtil.getDownloadManager(ctx);
        List<Download> downloads = manager.getCurrentDownloads();
        // Holds go last to first: a transfer that stops frees its slot for any queued one still free to run.
        for (int i = downloads.size() - 1; i >= 0; i--) hold(ctx, manager, downloads.get(i), false);
        boolean released = false;
        for (Download download : downloads) released |= hold(ctx, manager, download, true);
        if (!released) return;
        try {
            DownloadService.start(ctx, FlixDownloadService.class);
        } catch (IllegalStateException ignored) {
            // In the background: the manager runs on without its notification.
        }
    }

    /** Sets the stop reason the network asks for, when it is a release or a hold as `releases` says. */
    private static boolean hold(Context ctx, DownloadManager manager, Download download, boolean releases) {
        if (download.stopReason == PAUSED) return false;
        int reason = stopReason(ctx, download.request.id);
        if (reason == download.stopReason || releases != (reason == Download.STOP_REASON_NONE)) return false;
        manager.setStopReason(download.request.id, reason);
        return true;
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
