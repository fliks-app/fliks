package media.fliks.app;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.provider.BaseColumns;
import android.util.Log;

import androidx.annotation.Nullable;
import androidx.tvprovider.media.tv.BasePreviewProgram;
import androidx.tvprovider.media.tv.Channel;
import androidx.tvprovider.media.tv.ChannelLogoUtils;
import androidx.tvprovider.media.tv.PreviewProgram;
import androidx.tvprovider.media.tv.TvContractCompat;
import androidx.tvprovider.media.tv.WatchNextProgram;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;

/** The TV home-screen rows: Watch Next, and a channel each for new additions and recommendations.
 *  Rewritten from the server when the app is left, and periodically for other devices' progress. */
public class TvHome extends JobService {
    private static final String TAG = "TvHome";
    private static final String SCHEME = "media.fliks.app";
    private static final int ON_LEAVE_JOB = 7101;
    private static final int PERIODIC_JOB = 7102;
    private static final long PERIOD_MS = 30 * 60 * 1000;
    private static final int LIMIT = 20;
    private static final String PROVIDER_ID = "internal_provider_id";

    static void schedule(Context ctx) {
        if (!MainActivity.isTv(ctx)) return;
        JobScheduler jobs = ctx.getSystemService(JobScheduler.class);
        ComponentName job = new ComponentName(ctx, TvHome.class);
        // Delayed: the player's last progress write is still in flight when the app is left.
        jobs.schedule(new JobInfo.Builder(ON_LEAVE_JOB, job)
                .setMinimumLatency(3_000).setOverrideDeadline(10_000).build());
        if (jobs.getPendingJob(PERIODIC_JOB) == null) {
            jobs.schedule(new JobInfo.Builder(PERIODIC_JOB, job)
                    .setPeriodic(PERIOD_MS).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).build());
        }
    }

    /** A tapped card opens its route the way a tapped notification does. */
    static void handleIntent(Intent intent) {
        Uri uri = intent == null ? null : intent.getData();
        if (uri == null || !SCHEME.equals(uri.getScheme()) || !"open".equals(uri.getHost())) return;
        String route = uri.getQueryParameter("route");
        if (route != null) PushPlugin.opened(null, 0, route);
    }

    @Override
    public boolean onStartJob(JobParameters params) {
        new Thread(() -> {
            boolean retry = false;
            try {
                sync(getApplicationContext());
            } catch (IOException | JSONException | RuntimeException e) {
                Log.w(TAG, "home rows not updated", e);
                retry = params.getJobId() == ON_LEAVE_JOB;
            }
            jobFinished(params, retry);
        }).start();
        return true;
    }

    @Override
    public boolean onStopJob(JobParameters params) {
        return true;
    }

    private static synchronized void sync(Context ctx) throws IOException, JSONException {
        FliksApi api = FliksApi.shared(ctx);
        ContentResolver r = ctx.getContentResolver();
        String session = api.activeKey();
        String prefix = session + "|";
        // Another account's cards go first: the fetch below may fail.
        Predicate<String> mine = id -> session != null && id.startsWith(prefix);
        write(r, TvContractCompat.WatchNextPrograms.CONTENT_URI, new LinkedHashMap<>(), mine);
        write(r, TvContractCompat.PreviewPrograms.CONTENT_URI, new LinkedHashMap<>(), mine);
        if (session == null) return;

        List<TvCard> resume = new ArrayList<>();
        JSONArray rows = api.getArray("/api/playback/continue-watching");
        for (int i = 0; i < rows.length() && resume.size() < LIMIT; i++) {
            TvCard c = TvCard.resume(rows.getJSONObject(i));
            if (c != null) resume.add(c);
        }
        List<TvCard> recent = cards(api.getArray("/api/media/recently-added?excludeWatched=true&limit=" + LIMIT), null);
        List<TvCard> recommended = cards(api.getArray("/api/playback/recommendations?limit=" + LIMIT), "media");
        if (!session.equals(api.activeKey())) return;

        Map<String, ContentValues> watchNext = new LinkedHashMap<>();
        for (TvCard c : resume) {
            String id = prefix + c.mediaId;
            watchNext.put(id, watchNext(ctx, api, c, id));
        }
        write(r, TvContractCompat.WatchNextPrograms.CONTENT_URI, watchNext, id -> false);

        Map<String, ContentValues> programs = new LinkedHashMap<>();
        // Only an app's first channel is shown without asking; the other is added from the launcher.
        addChannel(ctx, api, programs, prefix, "recent", R.string.tv_row_recent, recent);
        addChannel(ctx, api, programs, prefix, "recommended", R.string.tv_row_recommended, recommended);
        write(r, TvContractCompat.PreviewPrograms.CONTENT_URI, programs, id -> false);
    }

    private static List<TvCard> cards(JSONArray rows, @Nullable String field) throws JSONException {
        List<TvCard> cards = new ArrayList<>();
        for (int i = 0; i < rows.length(); i++) {
            JSONObject row = rows.getJSONObject(i);
            TvCard c = TvCard.media(field == null ? row : row.getJSONObject(field));
            if (c != null) cards.add(c);
        }
        return cards;
    }

    /** Deletes the own rows `keep` rejects, updates the ones in `wanted` and inserts the rest of it. */
    private static void write(ContentResolver r, Uri table, Map<String, ContentValues> wanted, Predicate<String> keep) {
        // The provider rejects a selection from apps and already scopes the query to our rows.
        try (Cursor c = r.query(table, null, null, null, null)) {
            while (c != null && c.moveToNext()) {
                Uri row = ContentUris.withAppendedId(table, c.getLong(c.getColumnIndexOrThrow(BaseColumns._ID)));
                String id = c.getString(c.getColumnIndexOrThrow(PROVIDER_ID));
                ContentValues values = id == null ? null : wanted.get(id);
                if (values == null) {
                    if (id == null || !keep.test(id)) r.delete(row, null, null);
                } else if (playedSinceRemoved(c, values)) {
                    r.delete(row, null, null);
                } else {
                    wanted.remove(id);
                    r.update(row, values, null, null);
                }
            }
        }
        for (ContentValues values : wanted.values()) r.insert(table, values);
    }

    /** A card removed from the home screen stays removed until it is played again. */
    private static boolean playedSinceRemoved(Cursor c, ContentValues values) {
        String column = TvContractCompat.WatchNextPrograms.COLUMN_LAST_ENGAGEMENT_TIME_UTC_MILLIS;
        int browsable = c.getColumnIndex("browsable");
        int engaged = c.getColumnIndex(column);
        Long now = values.getAsLong(column);
        return browsable >= 0 && engaged >= 0 && now != null && c.getInt(browsable) == 0 && now > c.getLong(engaged);
    }

    private static ContentValues watchNext(Context ctx, FliksApi api, TvCard c, String id) {
        WatchNextProgram.Builder b = new WatchNextProgram.Builder();
        fill(b, ctx, api, c, id);
        b.setPosterArtAspectRatio(TvContractCompat.PreviewPrograms.ASPECT_RATIO_16_9);
        b.setWatchNextType(c.upNext()
                ? TvContractCompat.WatchNextPrograms.WATCH_NEXT_TYPE_NEXT
                : TvContractCompat.WatchNextPrograms.WATCH_NEXT_TYPE_CONTINUE);
        b.setLastEngagementTimeUtcMillis(c.lastPlayedMs);
        if (c.durationMs > 0) {
            b.setDurationMillis((int) c.durationMs);
            b.setLastPlaybackPositionMillis((int) c.positionMs);
        }
        return b.build().toContentValues();
    }

    private static void addChannel(Context ctx, FliksApi api, Map<String, ContentValues> programs, String prefix,
                                   String key, int name, List<TvCard> cards) throws IOException {
        long channel = channel(ctx, key, ctx.getString(name));
        for (int i = 0; i < cards.size(); i++) {
            TvCard c = cards.get(i);
            String id = prefix + key + "|" + c.mediaId;
            PreviewProgram.Builder b = new PreviewProgram.Builder();
            fill(b, ctx, api, c, id);
            b.setChannelId(channel);
            b.setPosterArtAspectRatio(TvContractCompat.PreviewPrograms.ASPECT_RATIO_2_3);
            b.setWeight(cards.size() - i);
            programs.put(id, b.build().toContentValues());
        }
    }

    private static void fill(BasePreviewProgram.Builder<?> b, Context ctx, FliksApi api, TvCard c, String id) {
        b.setInternalProviderId(id);
        b.setTitle(c.title);
        b.setSearchable(true);
        b.setIntent(open(ctx, c.route));
        b.setType(c.episode >= 0 ? TvContractCompat.PreviewPrograms.TYPE_TV_EPISODE
                : c.series ? TvContractCompat.PreviewPrograms.TYPE_TV_SERIES
                : TvContractCompat.PreviewPrograms.TYPE_MOVIE);
        if (c.episode >= 0) {
            b.setSeasonNumber(c.season);
            b.setEpisodeNumber(c.episode);
            if (c.episodeTitle != null) b.setEpisodeTitle(c.episodeTitle);
        }
        if (c.description != null) b.setDescription(c.description);
        if (c.image != null) b.setPosterArtUri(Uri.parse(api.absolute(c.image)));
    }

    private static Intent open(Context ctx, String route) {
        Uri uri = new Uri.Builder().scheme(SCHEME).authority("open").appendQueryParameter("route", route).build();
        return new Intent(Intent.ACTION_VIEW, uri, ctx, MainActivity.class);
    }

    /** The id of the channel `key`, created on first use. */
    private static long channel(Context ctx, String key, String name) throws IOException {
        ContentResolver r = ctx.getContentResolver();
        Uri table = TvContractCompat.Channels.CONTENT_URI;
        ContentValues values = new Channel.Builder()
                .setType(TvContractCompat.Channels.TYPE_PREVIEW)
                .setInternalProviderId(key)
                .setDisplayName(name)
                .setSearchable(true)
                .setAppLinkIntent(open(ctx, "/"))
                .build().toContentValues();
        try (Cursor c = r.query(table, null, null, null, null)) {
            while (c != null && c.moveToNext()) {
                if (!key.equals(c.getString(c.getColumnIndexOrThrow(PROVIDER_ID)))) continue;
                long id = c.getLong(c.getColumnIndexOrThrow(BaseColumns._ID));
                r.update(ContentUris.withAppendedId(table, id), values, null, null);
                return id;
            }
        }
        Uri created = r.insert(table, values);
        if (created == null) throw new IOException("channel not created");
        long id = ContentUris.parseId(created);
        ChannelLogoUtils.storeChannelLogo(ctx, id, logo(ctx));
        if ("recent".equals(key)) TvContractCompat.requestChannelBrowsable(ctx, id);
        return id;
    }

    /** The launcher icon drawn out: an adaptive icon has no bitmap to decode. */
    private static Bitmap logo(Context ctx) {
        Drawable icon = ctx.getApplicationInfo().loadIcon(ctx.getPackageManager());
        Bitmap bitmap = Bitmap.createBitmap(160, 160, Bitmap.Config.ARGB_8888);
        icon.setBounds(0, 0, 160, 160);
        icon.draw(new Canvas(bitmap));
        return bitmap;
    }
}
