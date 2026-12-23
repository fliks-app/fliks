package media.fliks.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.os.Build;
import android.text.format.DateUtils;

import androidx.annotation.OptIn;
import androidx.core.app.NotificationCompat;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.exoplayer.offline.Download;
import androidx.media3.exoplayer.offline.DownloadManager;
import androidx.media3.exoplayer.offline.DownloadService;

import com.getcapacitor.JSObject;

import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;

/** Download notifications: ongoing summary, paused, and per-item completion or failure.
 *  All wording is translated by the WebView ({@link #setCopy}) and persisted for service restarts. */
@OptIn(markerClass = UnstableApi.class)
final class FlixDownloadNotifications {
    static final String EXTRA_OPEN_DOWNLOADS = "fliks.openDownloads";
    private static final String PREFS = "fliks_download_copy";
    private static final String[] COPY_KEYS = {
        "channelName", "channelDescription", "progress", "paused", "complete", "failed",
        "activeCount", "timeLeft", "pause", "resume", "cancel", "waitingWifi", "waitingNetwork",
    };
    private static final long WINDOW_MS = 30_000;
    private static final long MIN_SPAN_MS = 5_000;
    private static final int MAX_LINES = 5;

    private static final ArrayDeque<long[]> samples = new ArrayDeque<>();
    private static int sampleKey;

    private FlixDownloadNotifications() {}

    static void setCopy(Context ctx, JSObject copy) {
        SharedPreferences.Editor edit = prefs(ctx).edit();
        for (String key : COPY_KEYS) {
            String value = copy.getString(key);
            if (value != null) edit.putString(key, value);
        }
        edit.apply();
        ensureChannel(ctx);
    }

    static void ensureChannel(Context ctx) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return;
        NotificationChannel channel = new NotificationChannel(
            FlixDownloadUtil.DOWNLOAD_CHANNEL_ID,
            str(ctx, "channelName", FlixDownloadUtil.DOWNLOAD_CHANNEL_ID),
            NotificationManager.IMPORTANCE_LOW
        );
        channel.setDescription(str(ctx, "channelDescription", ""));
        channel.enableLights(false);
        channel.enableVibration(false);
        NotificationManager nm = ctx.getSystemService(NotificationManager.class);
        if (nm != null) nm.createNotificationChannel(channel);
    }

    /** Summary of the queue: the ongoing notification, or the paused one when nothing is moving. */
    static Notification build(Context ctx, List<Download> downloads) {
        // Paused downloads are listed after the active ones, so a mixed queue shows every item.
        List<Download> items = new ArrayList<>();
        for (Download d : downloads) if (isActive(d)) items.add(d);
        boolean running = !items.isEmpty();
        for (Download d : downloads) if (isHeld(d)) items.add(d);
        int activeCount = items.size();
        boolean paused = activeCount == 0;
        for (Download d : downloads) if (isPaused(d)) items.add(d);

        int n = items.size();
        float sum = 0;
        float activeSum = 0;
        int key = activeCount;
        for (int i = 0; i < n; i++) {
            Download d = items.get(i);
            float pct = Math.max(0f, d.getPercentDownloaded());
            sum += pct;
            if (i < activeCount) {
                activeSum += pct;
                key = key * 31 + d.request.id.hashCode();
            }
        }
        int percent = n == 0 ? 0 : Math.round(sum / n);

        String held = paused || running ? null : FlixDownloadNetwork.waitingFor(items.get(0).stopReason);
        String text = str(ctx, paused ? "paused" : held == null ? "progress"
            : "waiting_wifi".equals(held) ? "waitingWifi" : "waitingNetwork", "");
        if (!paused && held == null) {
            long ms = remainingMs(key, activeSum, activeCount);
            if (ms > 0) {
                text += " · " + str(ctx, "timeLeft", "%s").replace("%s", DateUtils.formatElapsedTime(ms / 1000));
            }
        }
        String name = n == 1
            ? titleOf(ctx, items.get(0))
            : str(ctx, "activeCount", "%d").replace("%d", String.valueOf(n));
        // Samsung's collapsed progress layout shows only the title and the bar, so the percentage joins the title.
        String title = name + " · " + percent + "%";

        NotificationCompat.Builder b = base(ctx, FlixDownloadUtil.FOREGROUND_NOTIFICATION_ID)
            .setSmallIcon(paused ? android.R.drawable.stat_sys_download_done : android.R.drawable.stat_sys_download)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(!paused)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setProgress(100, percent, !paused && sum <= 0);
        if (n > 1) {
            NotificationCompat.InboxStyle inbox = new NotificationCompat.InboxStyle().setBigContentTitle(title).setSummaryText(text);
            for (int i = 0; i < Math.min(n, MAX_LINES); i++) {
                Download d = items.get(i);
                String line = titleOf(ctx, d) + "  " + Math.round(Math.max(0f, d.getPercentDownloaded())) + "%";
                inbox.addLine(i >= activeCount && !paused ? line + " · " + str(ctx, "paused", "") : line);
            }
            b.setStyle(inbox);
        } else if (n == 1) {
            String id = items.get(0).request.id;
            b.addAction(paused ? android.R.drawable.ic_media_play : android.R.drawable.ic_media_pause,
                str(ctx, paused ? "resume" : "pause", ""), stopReasonIntent(ctx, id, paused));
            b.addAction(android.R.drawable.ic_menu_close_clear_cancel, str(ctx, "cancel", ""), removeIntent(ctx, id));
        }
        return b.build();
    }

    /** Called on every download state change: per-item terminal notification, paused notification. */
    static void onChanged(Context ctx, DownloadManager manager, Download d) {
        NotificationManager nm = ctx.getSystemService(NotificationManager.class);
        if (nm == null) return;
        int id = itemId(d.request.id);
        boolean ok = d.state == Download.STATE_COMPLETED;
        // A cut network or a lost session is not the user's: the app starts the download again.
        String failure = d.state == Download.STATE_FAILED ? FlixDownloadUtil.failureCode(ctx, d.request.id) : null;
        if (ok || failure != null && !"network".equals(failure) && !"session_lost".equals(failure)) {
            nm.notify(id, base(ctx, id)
                .setSmallIcon(ok ? android.R.drawable.stat_sys_download_done : android.R.drawable.stat_notify_error)
                .setContentTitle(titleOf(ctx, d))
                .setContentText(str(ctx, ok ? "complete" : "failed", ""))
                .setAutoCancel(true)
                .build());
        } else {
            nm.cancel(id);
        }
        refreshPaused(ctx, manager);
    }

    static void onRemoved(Context ctx, DownloadManager manager, Download d) {
        NotificationManager nm = ctx.getSystemService(NotificationManager.class);
        if (nm != null) nm.cancel(itemId(d.request.id));
        refreshPaused(ctx, manager);
    }

    /** With nothing active, the service's notification (detached when it stops) shows the paused queue or goes away;
     *  same id, so pausing updates it in place instead of swapping notifications. */
    static void refreshPaused(Context ctx, DownloadManager manager) {
        NotificationManager nm = ctx.getSystemService(NotificationManager.class);
        if (nm == null) return;
        List<Download> downloads = manager.getCurrentDownloads();
        boolean waiting = false;
        for (Download d : downloads) {
            if (isActive(d)) return;
            waiting |= isPaused(d) || isHeld(d);
        }
        int id = FlixDownloadUtil.FOREGROUND_NOTIFICATION_ID;
        if (waiting) nm.notify(id, build(ctx, downloads));
        else nm.cancel(id);
    }

    /** {@code notificationId} gives each notification its own tap intent, so each is opened once. */
    private static NotificationCompat.Builder base(Context ctx, int notificationId) {
        Intent open = ctx.getPackageManager().getLaunchIntentForPackage(ctx.getPackageName());
        MainActivity.oneShot(open).putExtra(EXTRA_OPEN_DOWNLOADS, true);
        return new NotificationCompat.Builder(ctx, FlixDownloadUtil.DOWNLOAD_CHANNEL_ID)
            .setContentIntent(PendingIntent.getActivity(ctx, notificationId, open, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE))
            .setCategory(NotificationCompat.CATEGORY_PROGRESS);
    }

    private static PendingIntent stopReasonIntent(Context ctx, String id, boolean resume) {
        Intent intent = DownloadService.buildSetStopReasonIntent(
            ctx, FlixDownloadService.class, id,
            // Resumed as held: the network rule lets it go, so the button starts nothing where it may not.
            resume ? FlixDownloadNetwork.HELD_FOR_NETWORK : FlixDownloadNetwork.PAUSED, /* foreground= */ false);
        return PendingIntent.getService(ctx, itemId(id), intent, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static PendingIntent removeIntent(Context ctx, String id) {
        Intent intent = DownloadService.buildRemoveDownloadIntent(ctx, FlixDownloadService.class, id, /* foreground= */ false);
        return PendingIntent.getService(ctx, itemId(id) + 1, intent, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static boolean isActive(Download d) {
        return d.state == Download.STATE_DOWNLOADING || d.state == Download.STATE_QUEUED
            || d.state == Download.STATE_RESTARTING;
    }

    private static boolean isPaused(Download d) {
        return d.state == Download.STATE_STOPPED && d.stopReason == FlixDownloadNetwork.PAUSED;
    }

    private static boolean isHeld(Download d) {
        return d.state == Download.STATE_STOPPED && FlixDownloadNetwork.waitingFor(d.stopReason) != null;
    }

    private static int itemId(String id) {
        return 1_000_000 + (id.hashCode() & 0xFFFFF);
    }

    private static String titleOf(Context ctx, Download d) {
        String title = d.request.data.length == 0 ? "" : new String(d.request.data, StandardCharsets.UTF_8);
        return title.isEmpty() ? str(ctx, "channelName", "") : title;
    }

    /** Time left from the progress gained over the last 30 s, summed over the queue; -1 until measurable. */
    private static synchronized long remainingMs(int key, float sum, int n) {
        long now = System.currentTimeMillis();
        if (key != sampleKey) {
            samples.clear();
            sampleKey = key;
        }
        samples.addLast(new long[] {now, Math.round(sum * 100)});
        while (samples.size() > 1 && now - samples.peekFirst()[0] > WINDOW_MS) samples.removeFirst();
        long[] first = samples.peekFirst();
        long span = now - first[0];
        float gained = (sum * 100 - first[1]) / 100f;
        if (span < MIN_SPAN_MS || gained <= 0) return -1;
        return (long) ((100f * n - sum) * span / gained);
    }

    private static SharedPreferences prefs(Context ctx) {
        return ctx.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    private static String str(Context ctx, String key, String fallback) {
        return prefs(ctx).getString(key, fallback);
    }
}
