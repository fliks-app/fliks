package media.fliks.app;

import android.content.Context;
import android.net.Uri;
import android.system.ErrnoException;
import android.system.OsConstants;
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
import androidx.media3.exoplayer.offline.DefaultDownloaderFactory;
import androidx.media3.exoplayer.offline.Download;
import androidx.media3.exoplayer.offline.DownloadManager;
import androidx.media3.exoplayer.offline.DownloadRequest;
import androidx.media3.exoplayer.offline.DownloadService;
import androidx.media3.exoplayer.offline.DownloaderFactory;
import androidx.media3.exoplayer.scheduler.Requirements;

import java.io.File;
import java.io.IOException;
import java.util.List;
import java.util.concurrent.Executor;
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
    /** Removals the WebView asked for: only the others are reported to it. */
    private static final java.util.Set<String> asked = java.util.concurrent.ConcurrentHashMap.newKeySet();
    /** Delayed relocation requeues by id, main thread only. */
    private static final java.util.Map<String, Runnable> pendingRequeues = new java.util.HashMap<>();
    private static final android.os.Handler mainHandler = new android.os.Handler(android.os.Looper.getMainLooper());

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

    /** What the platform holds a queued download for, or null. */
    static String waitingFor(int notMetRequirements) {
        if ((notMetRequirements & Requirements.NETWORK) != 0) return "waiting_network";
        return (notMetRequirements & Requirements.NETWORK_UNMETERED) != 0 ? "waiting_wifi" : null;
    }

    static String stateName(Download download, int notMetRequirements) {
        switch (download.state) {
            case Download.STATE_COMPLETED: return "completed";
            case Download.STATE_FAILED: return "failed";
            case Download.STATE_DOWNLOADING: return "downloading";
            case Download.STATE_STOPPED:
                return download.stopReason == FlixDownloadNetwork.HELD_FOR_WIFI ? "waiting_wifi" : "paused";
            case Download.STATE_REMOVING: return "removing";
            case Download.STATE_QUEUED:
                String waiting = waitingFor(notMetRequirements);
                return waiting != null ? waiting : "queued";
            default: return "queued";
        }
    }

    /** Describing a partial copy reads its playlists from disk: off the main thread, one at a time. */
    private static final Executor events = Executors.newSingleThreadExecutor();

    static void emit(Context ctx, String event, Download download, int notMetRequirements) {
        Context app = ctx.getApplicationContext();
        events.execute(() -> DownloadNotificationPlugin.emitEvent(event, describe(app, download, notMetRequirements)));
    }

    /** One download as the WebView reads it, in events and in the list alike. */
    static JSObject describe(Context ctx, Download download, int notMetRequirements) {
        JSObject data = new JSObject();
        data.put("id", download.request.id);
        float percent = download.getPercentDownloaded();
        data.put("progress", Math.round(Math.max(0, percent)));
        data.put("state", stateName(download, notMetRequirements));
        long done = download.getBytesDownloaded();
        data.put("bytesDone", done);
        // HLS gives no length up front: the total is what the share done so far implies.
        if (percent >= 1) data.put("bytesTotal", Math.round(done * 100d / percent));
        if (download.state != Download.STATE_COMPLETED) {
            Double playable = FlixPlayableLength.seconds(ctx, download);
            if (playable != null) data.put("playableUntilS", (double) playable);
        }
        if (download.state == Download.STATE_FAILED) {
            data.put("failure", failureCode(ctx, download.request.id));
        }
        return data;
    }

    /** Why a failed download stopped, as `failureOf` kept it. */
    static String failureCode(Context ctx, String id) {
        return retryPrefs(ctx).getString("failure." + id, "unknown");
    }

    private static final long FULL_DISK_BYTES = 16L << 20;

    /** The client's failure codes; `network` is a wait, not a failure. */
    private static String failureOf(Context ctx, Exception error) {
        boolean unanswered = false;
        for (Throwable cause = error; cause != null; cause = cause.getCause()) {
            if (cause instanceof HttpDataSource.InvalidResponseCodeException) {
                HttpDataSource.InvalidResponseCodeException http = (HttpDataSource.InvalidResponseCodeException) cause;
                return FlixDownloadFailure.ofStatus(http.responseCode, http.responseBody);
            }
            if (cause instanceof ErrnoException && ((ErrnoException) cause).errno == OsConstants.ENOSPC) return "no_space";
            unanswered |= cause instanceof HttpDataSource.HttpDataSourceException;
        }
        if (unanswered) return "network";
        // A full disk can reach here as any SQLite error from the cache index: ask the volume.
        return getSpace(ctx)[0] < FULL_DISK_BYTES ? "no_space" : "unknown";
    }

    private static android.content.SharedPreferences retryPrefs(Context ctx) {
        return ctx.getSharedPreferences(RETRY_PREFS, Context.MODE_PRIVATE);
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
            downloadManager = new DownloadManager(ctx, getDownloadIndex(ctx), downloaderFactory(ctx.getApplicationContext()));
            downloadManager.setMaxParallelDownloads(maxParallelDownloads);
            downloadManager.setRequirements(FlixDownloadNetwork.requirements(ctx));
            FlixDownloadNetwork.watch(ctx.getApplicationContext());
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
                    // Kept: a failure met with the app closed is read back from the list.
                    if (download.state == Download.STATE_FAILED) {
                        retryPrefs(appContext).edit().putString("failure." + download.request.id, failureOf(appContext, finalException)).apply();
                    }
                    String event = "downloadProgress";
                    if (download.state == Download.STATE_COMPLETED) {
                        clearRetries(appContext, download.request.id);
                        FlixDownloadNetwork.forget(appContext, download.request.id);
                        events.execute(() -> FlixPlayableLength.forget(download.request.id));
                        event = "downloadComplete";
                    } else if (download.state == Download.STATE_FAILED) {
                        event = "downloadFailed";
                    }
                    // A removing download would read as transferring; `removed` closes it.
                    if (download.state != Download.STATE_REMOVING) emit(appContext, event, download, manager.getNotMetRequirements());
                    FlixDownloadNetwork.applyLater(appContext);
                    FlixDownloadNotifications.onChanged(appContext, manager, download);
                }

                @Override
                public void onRequirementsStateChanged(DownloadManager manager, Requirements requirements, int notMetRequirements) {
                    for (Download download : manager.getCurrentDownloads()) {
                        if (download.state != Download.STATE_QUEUED) continue;
                        emit(appContext, "downloadProgress", download, notMetRequirements);
                    }
                    FlixDownloadNotifications.refreshPaused(appContext, manager);
                }

                @Override
                public void onInitialized(DownloadManager manager) {
                    FlixDownloadNetwork.applyLater(appContext);
                    FlixDownloadNotifications.refreshPaused(appContext, manager);
                }

                @Override
                public void onDownloadRemoved(DownloadManager manager, Download download) {
                    // Behind the reads in flight, which hold the lock.
                    events.execute(() -> FlixPlayableLength.forget(download.request.id));
                    if (restarting.contains(download.request.id)) return;
                    clearRetries(appContext, download.request.id);
                    FlixDownloadNetwork.forget(appContext, download.request.id);
                    if (!asked.remove(download.request.id)) {
                        JSObject data = new JSObject();
                        data.put("id", download.request.id);
                        data.put("state", "removed");
                        data.put("progress", 0);
                        events.execute(() -> DownloadNotificationPlugin.emitEvent("downloadRemoved", data));
                    }
                    FlixDownloadNotifications.onRemoved(appContext, manager, download);
                }
            });
        }
        return downloadManager;
    }

    /** The manager retries any IOException, and starts its count over when the bytes moved, as they do between two
     *  tries on a full disk. Another exception ends the task at once. */
    private static DownloaderFactory downloaderFactory(Context ctx) {
        DefaultDownloaderFactory factory = new DefaultDownloaderFactory(
            new CacheDataSource.Factory().setCache(getCache(ctx)).setUpstreamDataSourceFactory(buildHttpDataSourceFactory(ctx)),
            buildDownloadExecutor()
        );
        return request -> FlixDownloadFailure.endingOn(
            factory.createDownloader(request), error -> "no_space".equals(failureOf(ctx, error))
        );
    }

    /** A 409 download_restart (the init changed, the copy mixes two encoders) or a 503 the manager gave up on: queue the request again. */
    private static boolean requeueAfterRelocation(Context ctx, Download download, Exception e) {
        if (download.state != Download.STATE_FAILED || !(e instanceof HttpDataSource.InvalidResponseCodeException)) return false;
        HttpDataSource.InvalidResponseCodeException http = (HttpDataSource.InvalidResponseCodeException) e;
        boolean restart = http.responseCode == 409 && FlixDownloadFailure.contains(http.responseBody, "download_restart");
        if (!restart && http.responseCode != 503) return false;
        DownloadRequest request = download.request;
        android.content.SharedPreferences prefs = retryPrefs(ctx);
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
            DownloadService.sendAddDownload(
                ctx, FlixDownloadService.class, request, FlixDownloadNetwork.stopReason(ctx, request.id), /* foreground= */ false
            );
        } else {
            // A relocation is a wait: said so if the app restarts before the requeue runs.
            retryPrefs(ctx).edit().putString("failure." + request.id, "network").apply();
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
        retryPrefs(ctx).edit()
            .remove("restart." + id).remove("requeue." + id).remove("requeue.bytes." + id).remove("failure." + id).apply();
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

    /** Offline playback reads the cache alone: a missing segment fails, and the player moves to the stream. */
    public static CacheDataSource.Factory getCacheDataSourceFactory(Context ctx) {
        return new CacheDataSource.Factory()
            .setCache(getCache(ctx))
            .setUpstreamDataSourceFactory(null)
            .setCacheWriteDataSinkFactory(null);  // read-only from cache
    }

    /** Start downloading an HLS stream. */
    public static void startDownload(Context ctx, String id, String hlsUrl, String title) {
        DownloadRequest request = new DownloadRequest.Builder(id, Uri.parse(hlsUrl))
            .setMimeType(MimeTypes.APPLICATION_M3U8)
            .setData(title.getBytes(java.nio.charset.StandardCharsets.UTF_8))
            .build();
        // A removal overtaken by this add reports nothing.
        asked.remove(id);
        DownloadService.sendAddDownload(
            ctx, FlixDownloadService.class, request, FlixDownloadNetwork.stopReason(ctx, id), /* foreground= */ true
        );
        Log.d(TAG, "Download started: id=" + id + " url=" + Uri.parse(hlsUrl).buildUpon().clearQuery().build());
    }

    /** Remove a download (cancel + delete cached data). */
    public static void removeDownload(Context ctx, String id) {
        restarting.remove(id);
        asked.add(id);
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
        int reason = FlixDownloadNetwork.stopReason(ctx, id);
        try {
            // A failed download only runs again when added again; what it fetched stays.
            Download download = getDownloadIndex(ctx).getDownload(id);
            if (download != null && download.state == Download.STATE_FAILED) {
                DownloadService.sendAddDownload(ctx, FlixDownloadService.class, download.request, reason, /* foreground= */ false);
                return;
            }
        } catch (IOException ignored) {
        }
        DownloadService.sendSetStopReason(ctx, FlixDownloadService.class, id, reason, /* foreground= */ false);
    }

    /** Free and total bytes of the volume holding the offline cache. */
    public static long[] getSpace(Context ctx) {
        android.os.StatFs fs = new android.os.StatFs(ctx.getFilesDir().getPath());
        return new long[] {fs.getAvailableBytes(), fs.getTotalBytes()};
    }
}
