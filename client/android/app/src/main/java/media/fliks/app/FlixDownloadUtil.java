package media.fliks.app;

import android.content.Context;
import android.net.Uri;
import android.util.Log;

import androidx.annotation.OptIn;
import com.getcapacitor.JSObject;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.database.StandaloneDatabaseProvider;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.DataSpec;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.datasource.HttpDataSource;
import androidx.media3.datasource.ResolvingDataSource;
import androidx.media3.datasource.cache.CacheDataSource;
import androidx.media3.datasource.cache.NoOpCacheEvictor;
import androidx.media3.datasource.cache.SimpleCache;
import androidx.media3.database.DatabaseProvider;
import androidx.media3.exoplayer.offline.DefaultDownloadIndex;
import androidx.media3.exoplayer.offline.Download;
import androidx.media3.exoplayer.offline.DownloadManager;
import androidx.media3.exoplayer.scheduler.Requirements;
import androidx.media3.exoplayer.offline.DownloadRequest;
import androidx.media3.exoplayer.offline.DownloadService;

import java.io.File;
import java.io.IOException;
import java.util.List;
import java.util.concurrent.Executors;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Singleton utilities for ExoPlayer offline downloads.
 * Provides the shared {@link SimpleCache}, {@link DownloadManager}, and
 * {@link CacheDataSource.Factory} used across the app.
 */
@OptIn(markerClass = UnstableApi.class)
public class FlixDownloadUtil {
    private static final String TAG = "FlixDownloadUtil";
    static final String DOWNLOAD_CHANNEL_ID = "fliks_downloads";
    static final int FOREGROUND_NOTIFICATION_ID = 888888;

    /** Worker pool size. Sized to the largest cap the settings screen offers so
     *  raising the cap isn't bottlenecked by a pool fixed at construction;
     *  {@link DownloadManager#setMaxParallelDownloads} is what actually gates
     *  concurrency, and it can be changed on a live manager. */
    private static final int MAX_SUPPORTED_PARALLEL = 5;
    /** Concurrent transfers, in force until the WebView pushes the user's
     *  setting. Held statically so it survives the manager being built later. */
    private static int maxParallelDownloads = 3;

    /** Tries the manager makes on any IOException (a 429 at capacity, a 503 relocation), 1 to 5 s apart. */
    private static final int CAPACITY_RETRIES = 12;
    /** Queued again by the listener after the Retry-After once the manager gave up on a 503, as on desktop (10 s apart). */
    private static final int RELOCATION_REQUEUES = 60;
    /** Restarts from zero on `download_restart`, as on web and desktop. */
    private static final int MAX_RESTARTS = 5;
    private static final String RETRY_PREFS = "fliks_download_retries";
    /** Ids being removed to restart: their removal is not the user's. */
    private static final java.util.Set<String> restarting = java.util.concurrent.ConcurrentHashMap.newKeySet();
    /** Delayed relocation requeues by id, main thread only. */
    private static final java.util.Map<String, Runnable> pendingRequeues = new java.util.HashMap<>();
    private static final android.os.Handler mainHandler = new android.os.Handler(android.os.Looper.getMainLooper());
    private static boolean wifiOnly = false;

    private static SimpleCache cache;
    private static DatabaseProvider databaseProvider;
    private static DefaultDownloadIndex downloadIndex;
    private static DownloadManager downloadManager;

    /** Cap concurrent transfers. Applies to a manager that already exists, and
     *  is remembered for one built later. */
    public static synchronized void setMaxParallelDownloads(int value) {
        maxParallelDownloads = Math.max(1, Math.min(MAX_SUPPORTED_PARALLEL, value));
        if (downloadManager != null) {
            downloadManager.setMaxParallelDownloads(maxParallelDownloads);
        }
    }

    /** Wi-Fi only: hold transfers until an unmetered network is up. Remembered for a manager built later. */
    public static synchronized void setWifiOnly(boolean value) {
        wifiOnly = value;
        if (downloadManager != null) {
            downloadManager.setRequirements(networkRequirements());
        }
    }

    /** True when Wi-Fi only is on and the unmetered-network requirement is what holds transfers back. */
    static synchronized boolean isWaitingWifi(int notMetRequirements) {
        return wifiOnly && (notMetRequirements & Requirements.NETWORK_UNMETERED) != 0;
    }

    static String stateName(Download download, int notMetRequirements) {
        switch (download.state) {
            case Download.STATE_COMPLETED: return "completed";
            case Download.STATE_FAILED: return "failed";
            case Download.STATE_DOWNLOADING: return "downloading";
            case Download.STATE_STOPPED: return "paused";
            case Download.STATE_REMOVING: return "removing";
            case Download.STATE_QUEUED: return isWaitingWifi(notMetRequirements) ? "waiting_wifi" : "queued";
            default: return "queued";
        }
    }

    private static Requirements networkRequirements() {
        return new Requirements(wifiOnly ? Requirements.NETWORK_UNMETERED : Requirements.NETWORK);
    }

    /** One SQLite helper for the whole app. The cache, the manager and the
     *  index all sit on the same database file; handing each its own helper is
     *  how you end up with locking surprises. */
    public static synchronized DatabaseProvider getDatabaseProvider(Context ctx) {
        if (databaseProvider == null) {
            databaseProvider = new StandaloneDatabaseProvider(ctx.getApplicationContext());
        }
        return databaseProvider;
    }

    /** The persistent download table. Readable straight away, unlike the
     *  DownloadManager, which loads it asynchronously after construction. */
    /**
     * Worker pool for the DownloadManager.
     *
     * A plain fixed pool never reclaims its core threads, so one burst at the
     * highest cap leaves that many parked for the life of the process. Letting
     * them time out keeps the ceiling — an unbounded cached pool would trade a
     * known cost for an open-ended one — while giving the threads back once the
     * downloads are done.
     */
    private static ThreadPoolExecutor buildDownloadExecutor() {
        ThreadPoolExecutor executor =
            (ThreadPoolExecutor) Executors.newFixedThreadPool(MAX_SUPPORTED_PARALLEL);
        // Must precede allowCoreThreadTimeOut: newFixedThreadPool leaves the
        // keep-alive at zero, and enabling the timeout on zero throws.
        executor.setKeepAliveTime(60, TimeUnit.SECONDS);
        executor.allowCoreThreadTimeOut(true);
        return executor;
    }

    public static synchronized DefaultDownloadIndex getDownloadIndex(Context ctx) {
        if (downloadIndex == null) {
            downloadIndex = new DefaultDownloadIndex(getDatabaseProvider(ctx));
        }
        return downloadIndex;
    }

    public static synchronized SimpleCache getCache(Context ctx) {
        if (cache == null) {
            File cacheDir = new File(ctx.getFilesDir(), "fliks-offline");
            cache = new SimpleCache(
                cacheDir,
                new NoOpCacheEvictor(),
                getDatabaseProvider(ctx)
            );
        }
        return cache;
    }

    public static synchronized DownloadManager getDownloadManager(Context ctx) {
        if (downloadManager == null) {
            FlixDownloadNotifications.ensureChannel(ctx);
            downloadManager = new DownloadManager(
                ctx,
                getDatabaseProvider(ctx),
                getCache(ctx),
                buildHttpDataSourceFactory(ctx),
                buildDownloadExecutor()
            );
            downloadManager.setMaxParallelDownloads(maxParallelDownloads);
            downloadManager.setRequirements(networkRequirements());
            downloadManager.setMinRetryCount(CAPACITY_RETRIES);
            // Emit progress/completion events to WebView — registered once on
            // the singleton so events flow regardless of service lifecycle.
            Context appContext = ctx.getApplicationContext();
            downloadManager.addListener(new DownloadManager.Listener() {
                @Override
                public void onDownloadChanged(DownloadManager manager, Download download, Exception finalException) {
                    if (requeueAfterRelocation(appContext, download, finalException)) return;
                    if (download.state != Download.STATE_REMOVING && download.state != Download.STATE_RESTARTING) {
                        restarting.remove(download.request.id);
                    }
                    JSObject data = new JSObject();
                    data.put("id", download.request.id);
                    data.put("progress", Math.round(download.getPercentDownloaded()));
                    String state = stateName(download, manager.getNotMetRequirements());
                    data.put("state", state);
                    if (download.state == Download.STATE_COMPLETED) {
                        clearRetries(appContext, download.request.id);
                        DownloadNotificationPlugin.emitEvent("downloadComplete", data);
                    } else if (download.state == Download.STATE_FAILED) {
                        DownloadNotificationPlugin.emitEvent("downloadFailed", data);
                    } else {
                        DownloadNotificationPlugin.emitEvent("downloadProgress", data);
                    }
                    FlixDownloadNotifications.onChanged(appContext, manager, download);
                }

                @Override
                public void onRequirementsStateChanged(DownloadManager manager, Requirements requirements, int notMetRequirements) {
                    for (Download download : manager.getCurrentDownloads()) {
                        if (download.state != Download.STATE_QUEUED) continue;
                        JSObject data = new JSObject();
                        data.put("id", download.request.id);
                        data.put("progress", Math.round(download.getPercentDownloaded()));
                        data.put("state", stateName(download, notMetRequirements));
                        DownloadNotificationPlugin.emitEvent("downloadProgress", data);
                    }
                    FlixDownloadNotifications.refreshPaused(appContext, manager);
                }

                @Override
                public void onInitialized(DownloadManager manager) {
                    FlixDownloadNotifications.refreshPaused(appContext, manager);
                }

                @Override
                public void onDownloadRemoved(DownloadManager manager, Download download) {
                    if (restarting.contains(download.request.id)) return;
                    clearRetries(appContext, download.request.id);
                    JSObject data = new JSObject();
                    data.put("id", download.request.id);
                    data.put("state", "removed");
                    data.put("progress", 0);
                    DownloadNotificationPlugin.emitEvent("downloadRemoved", data);
                    FlixDownloadNotifications.onRemoved(appContext, manager, download);
                }
            });
        }
        return downloadManager;
    }

    private static boolean isDownloadRestart(HttpDataSource.InvalidResponseCodeException http) {
        return http.responseCode == 409
            && new String(http.responseBody, java.nio.charset.StandardCharsets.UTF_8).contains("download_restart");
    }

    /** A 409 download_restart (the init changed, the copy mixes two encoders) or a 503 the manager gave up on: queue the request again. */
    private static boolean requeueAfterRelocation(Context ctx, Download download, Exception e) {
        if (download.state != Download.STATE_FAILED || !(e instanceof HttpDataSource.InvalidResponseCodeException)) return false;
        HttpDataSource.InvalidResponseCodeException http = (HttpDataSource.InvalidResponseCodeException) e;
        boolean restart = isDownloadRestart(http);
        if (!restart && http.responseCode != 503) return false;
        DownloadRequest request = download.request;
        android.content.SharedPreferences prefs = ctx.getSharedPreferences(RETRY_PREFS, Context.MODE_PRIVATE);
        String key = (restart ? "restart." : "requeue.") + request.id;
        // Progress since the last failure makes this a separate relocation: the budget starts over.
        long bytes = download.getBytesDownloaded();
        String bytesKey = "requeue.bytes." + request.id;
        android.content.SharedPreferences.Editor edit = prefs.edit();
        int count = prefs.getInt(key, 0);
        if (restart) {
            edit.remove(bytesKey);
        } else {
            if (bytes > prefs.getLong(bytesKey, 0)) count = 0;
            edit.putLong(bytesKey, bytes);
        }
        if (count >= (restart ? MAX_RESTARTS : RELOCATION_REQUEUES)) {
            edit.remove(key).apply();
            return false;
        }
        edit.putInt(key, count + 1).apply();
        if (restart) {
            restarting.add(request.id);
            DownloadService.sendRemoveDownload(ctx, FlixDownloadService.class, request.id, /* foreground= */ false);
            DownloadService.sendAddDownload(ctx, FlixDownloadService.class, request, /* foreground= */ false);
        } else {
            long waitMs = retryAfterMs(http.headerFields);
            Runnable requeue = () -> {
                pendingRequeues.remove(request.id);
                // Re-add under the stored stop reason so a download paused during the wait stays paused.
                try {
                    Download current = getDownloadIndex(ctx).getDownload(request.id);
                    if (current == null || current.state != Download.STATE_FAILED) return;
                    DownloadService.sendAddDownload(ctx, FlixDownloadService.class, request, current.stopReason, /* foreground= */ false);
                } catch (IOException ignored) {
                }
            };
            Runnable previous = pendingRequeues.put(request.id, requeue);
            if (previous != null) mainHandler.removeCallbacks(previous);
            mainHandler.postDelayed(requeue, waitMs);
        }
        return true;
    }

    private static void clearRetries(Context ctx, String id) {
        ctx.getSharedPreferences(RETRY_PREFS, Context.MODE_PRIVATE).edit()
            .remove("restart." + id).remove("requeue." + id).remove("requeue.bytes." + id).apply();
    }

    /** The `Retry-After` seconds of a response, 10 s when absent or not a number. */
    private static long retryAfterMs(java.util.Map<String, List<String>> headers) {
        for (java.util.Map.Entry<String, List<String>> h : headers.entrySet()) {
            if (h.getKey() == null || !"retry-after".equalsIgnoreCase(h.getKey()) || h.getValue().isEmpty()) continue;
            try {
                long s = Long.parseLong(h.getValue().get(0).trim());
                if (s > 0) return s * 1000;
            } catch (NumberFormatException ignored) {
            }
        }
        return 10_000;
    }

    /** HTTP source whose `token` query param is swapped for a live file-bound stream token on every request. */
    public static DataSource.Factory buildHttpDataSourceFactory(Context ctx) {
        DefaultHttpDataSource.Factory factory = new DefaultHttpDataSource.Factory()
            .setDefaultRequestProperties(java.util.Collections.singletonMap("X-Fliks-Client", FliksApi.CLIENT))
            .setConnectTimeoutMs(15_000)
            .setReadTimeoutMs(120_000)  // long timeout for server-side waitForFile
            .setAllowCrossProtocolRedirects(true);
        Context appContext = ctx.getApplicationContext();
        return new ResolvingDataSource.Factory(factory, spec -> withFreshToken(appContext, spec));
    }

    private static final Pattern STREAM_FILE = Pattern.compile("/api/stream/(\\d+)/");

    /** The stream token baked into the URL at queue time outlives its TTL on a paused or queued download. */
    private static DataSpec withFreshToken(Context ctx, DataSpec spec) throws IOException {
        Uri uri = spec.uri;
        if (uri.getQueryParameter("token") == null) return spec;
        FliksApi api = FliksApi.shared(ctx);
        String base = api.serverUrl();
        String key = api.activeKey();
        String path = uri.getPath();
        Matcher file = STREAM_FILE.matcher(path == null ? "" : path);
        if (base == null || key == null || !uri.toString().startsWith(base) || !file.find()) return spec;
        String token = api.streamToken(Long.parseLong(file.group(1)), key);
        Uri.Builder rebuilt = uri.buildUpon().clearQuery();
        for (String name : uri.getQueryParameterNames()) {
            for (String value : uri.getQueryParameters(name)) {
                rebuilt.appendQueryParameter(name, "token".equals(name) ? token : value);
            }
        }
        return spec.withUri(rebuilt.build());
    }

    /** DataSource.Factory for offline playback — reads from cache, falls back to HTTP. */
    public static CacheDataSource.Factory getCacheDataSourceFactory(Context ctx) {
        return new CacheDataSource.Factory()
            .setCache(getCache(ctx))
            .setUpstreamDataSourceFactory(buildHttpDataSourceFactory(ctx))
            .setCacheWriteDataSinkFactory(null);  // read-only from cache
    }

    /** Start downloading an HLS stream. */
    public static void startDownload(Context ctx, String id, String hlsUrl, String title) {
        DownloadRequest request = new DownloadRequest.Builder(id, Uri.parse(hlsUrl))
            .setMimeType(MimeTypes.APPLICATION_M3U8)
            .setData(title.getBytes(java.nio.charset.StandardCharsets.UTF_8))
            .build();
        DownloadService.sendAddDownload(
            ctx, FlixDownloadService.class, request, /* foreground= */ true
        );
        Log.d(TAG, "Download started: id=" + id + " url=" + Uri.parse(hlsUrl).buildUpon().clearQuery().build());
    }

    /** Remove a download (cancel + delete cached data). */
    public static void removeDownload(Context ctx, String id) {
        restarting.remove(id);
        mainHandler.post(() -> {
            Runnable pending = pendingRequeues.remove(id);
            if (pending != null) mainHandler.removeCallbacks(pending);
        });
        DownloadService.sendRemoveDownload(ctx, FlixDownloadService.class, id, /* foreground= */ true);
    }

    /** Hold one download; a non-zero stop reason parks it in STATE_STOPPED until cleared. */
    public static void pauseDownload(Context ctx, String id) {
        DownloadService.sendSetStopReason(ctx, FlixDownloadService.class, id, 1, /* foreground= */ false);
    }

    public static void resumeDownload(Context ctx, String id) {
        DownloadService.sendSetStopReason(ctx, FlixDownloadService.class, id, Download.STOP_REASON_NONE, /* foreground= */ false);
    }

    /** Free and total bytes of the volume holding the offline cache. */
    public static long[] getSpace(Context ctx) {
        android.os.StatFs fs = new android.os.StatFs(ctx.getFilesDir().getPath());
        return new long[] {fs.getAvailableBytes(), fs.getTotalBytes()};
    }
}
