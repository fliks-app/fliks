package media.fliks.app;

import android.util.Log;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;

import androidx.annotation.Nullable;
import androidx.annotation.OptIn;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.ForwardingPlayer;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.PlaybackParameters;
import androidx.media3.common.Player;
import androidx.media3.common.Timeline;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.DataSpec;
import androidx.media3.datasource.DefaultDataSource;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.datasource.ResolvingDataSource;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.drm.DrmSessionManagerProvider;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.exoplayer.source.MediaSource;
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy;
import androidx.media3.session.LibraryResult;
import androidx.media3.session.MediaConstants;
import androidx.media3.session.MediaLibraryService;
import androidx.media3.session.MediaSession;
import androidx.media3.session.SessionCommand;
import androidx.media3.session.SessionCommands;
import androidx.media3.session.SessionError;

import com.getcapacitor.JSArray;
import com.getcapacitor.JSObject;
import com.google.common.collect.ImmutableList;
import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;
import com.google.common.util.concurrent.SettableFuture;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.BiConsumer;

/** The native audio player (music queue, audiobook parts) with its library session for Android Auto;
 *  it outlives the WebView, and beats progress itself while no web layer observes it. */
@OptIn(markerClass = UnstableApi.class)
final class MusicHost {
    private static final String TAG = "FliksMusicHost";

    private static final long TICK_MS = 500;
    private static final long BEAT_MS = 15_000;
    private static final long ACK_RETRY_MS = 2_000;
    private static final long WATCH_MS = 5_000;
    /** A paused queue stays a remote target this long, so another device can resume it. */
    private static final long FACE_LINGER_MS = 5 * 60_000;
    /** Most ids a beat's queue carries (`heartbeat.md` rule 25). */
    private static final int WIRE_QUEUE_MAX = 500;
    private static final String PREFS = "fliks_audio";

    interface Emitter {
        void emit(String event, JSObject data);
    }

    /** What a track's playback-info call returned. */
    private static final class Resolved {
        final String path;
        final String sessionId;
        final long mediaFileId;
        final double duration;
        /** The server serves an HLS timeline (transcode or remux) rather than the file. */
        final boolean hls;

        Resolved(String path, String sessionId, long mediaFileId, double duration, boolean hls) {
            this.hls = hls;
            this.path = path;
            this.sessionId = sessionId;
            this.mediaFileId = mediaFileId;
            this.duration = duration;
        }
    }

    /** An audiobook's parts: what native progress beats need, as the web layer computes them. */
    static final class Book {
        final long mediaId;
        final long itemId;
        final long mediaFileId;
        final String sessionId;
        final double duration;
        final double[] offsets;

        Book(long mediaId, long itemId, long mediaFileId, String sessionId, double duration, double[] offsets) {
            this.mediaId = mediaId;
            this.itemId = itemId;
            this.mediaFileId = mediaFileId;
            this.sessionId = sessionId;
            this.duration = duration;
            this.offsets = offsets;
        }
    }

    private static MusicHost instance;

    static synchronized MusicHost get(Context context) {
        if (instance == null) instance = new MusicHost(context.getApplicationContext());
        return instance;
    }

    /** True while the player holds a queue: the service stays up for it. */
    static boolean loaded() {
        return instance != null && instance.exo.getMediaItemCount() > 0;
    }

    private final Context context;
    private final SharedPreferences prefs;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService io = Executors.newCachedThreadPool();
    private final PcmMixer mixer;
    private final FliksApi api;
    private final MusicCatalog catalog;
    private final ExoPlayer exo;
    /** Paused at the end of a routed track: the party, not the queue, picks what plays next. */
    private boolean heldAtEnd;
    private final RoutedPlayer player;
    private final Map<Long, Resolved> resolved = new ConcurrentHashMap<>();
    private final Map<String, List<MediaItem>> searches = new ConcurrentHashMap<>();

    @Nullable private Emitter emitter;
    @Nullable private MediaLibraryService.MediaLibrarySession session;
    private volatile boolean observed;
    /** The activity is resumed: only then is the web layer sure to run its timers. */
    private volatile boolean webForeground;
    private final NativeFace face;
    private long playedAt;
    /** The last remote command applied, which the next beat acknowledges, whichever layer is live then. */
    private final CommandAck ack = new CommandAck();
    /** Server and user the queue started under; a different signed-in session never reaches it. */
    @Nullable private volatile String sessionKey;
    @Nullable private volatile Book book;
    private boolean jsEditing;
    private boolean externalQueue;
    /** Whether `exo`'s order is shuffled: the web layer's flag for the order it pushed, or a remote shuffle. */
    private boolean shuffled;
    /** Item ids in the order before shuffling, which turning shuffle off restores; read only while `shuffled`. */
    private List<Long> original = new ArrayList<>();
    /** The session and queue the last native beat carried: the queue goes out again only when either changes. */
    @Nullable private volatile String queueSent;
    private int lastIndex = -1;
    @Nullable private Long previousItem;
    /** The session of the track left at the last transition, ended at the next one. */
    /** The track just left, until the next transition: the tail player still plays it, under its session. */
    @Nullable private volatile Resolved leaving;
    @Nullable private volatile Long leavingItem;
    /** The track whose failed load was retried once; cleared when playback resumes. */
    private int recoveredAt = -1;
    private long lastBeat;
    private String mode;
    private int preamp;
    private double duck = 1;
    /** A karaoke stage is open over the web layer's session: no crossfade, and never saved. */
    private boolean stage;
    private final StemCompanions stems;
    private final Crossfade crossfade;

    private MusicHost(Context context) {
        this.context = context;
        prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        mode = prefs.getString("replayGain", "track");
        preamp = prefs.getInt("preamp", 0);
        api = FliksApi.shared(context);
        catalog = new MusicCatalog(context, api);
        DataSource.Factory http = new DefaultHttpDataSource.Factory()
                .setDefaultRequestProperties(Collections.singletonMap("X-Fliks-Client", FliksApi.CLIENT))
                .setAllowCrossProtocolRedirects(true);
        DataSource.Factory source = new ResolvingDataSource.Factory(new DefaultDataSource.Factory(context, http), this::resolve);
        DefaultMediaSourceFactory base = new DefaultMediaSourceFactory(context).setDataSourceFactory(source);
        TrackSourceFactory tracks = new TrackSourceFactory(base);
        mixer = new PcmMixer(context);
        exo = new ExoPlayer.Builder(context, renderers(PcmMixer.Role.QUEUE))
                .setMediaSourceFactory(tracks)
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
                .setSeekBackIncrementMs(15_000)
                .setSeekForwardIncrementMs(30_000)
                .setHandleAudioBecomingNoisy(true)
                .setWakeMode(C.WAKE_MODE_NETWORK)
                .setLooper(Looper.getMainLooper())
                .build();
        player = new RoutedPlayer(exo);
        face = new NativeFace(context, api, io, main, this::onRemote);
        exo.addListener(new Listener());
        stems = new StemCompanions(context, source, exo, this::applyGain, () -> emit("stems", new JSObject().put("state", "failed")));
        crossfade = new Crossfade(context, exo, renderers(PcmMixer.Role.TAIL), tracks, this::crossfadeAllowed, this::applyGain, player::invalidate, mixer::splice);
        crossfade.setSeconds(prefs.getInt("crossfade", 0));
    }

    private DefaultRenderersFactory renderers(PcmMixer.Role role) {
        return new DefaultRenderersFactory(context) {
            @Override
            protected AudioSink buildAudioSink(Context c, boolean enableFloat, boolean enableParams) {
                return mixer.sink(c, enableFloat, role);
            }
        };
    }

    /** Repeat one, audiobook parts, a speed change, stems, a karaoke stage and a party driving the audio hard-cut. */
    private boolean crossfadeAllowed() {
        return exo.getRepeatMode() != Player.REPEAT_MODE_ONE && !player.routed && !stems.active() && !stage
                && exo.getPlaybackParameters().speed == 1f
                && itemOf(exo.getCurrentMediaItem()) != null;
    }

    // ---- web layer ----

    void setEmitter(@Nullable Emitter emitter) {
        this.emitter = emitter;
    }

    void setObserved(boolean observed) {
        this.observed = observed;
        if (!observed) {
            player.routed = false;
            stage = false;
        }
    }

    void setWebForeground(boolean foreground) {
        webForeground = foreground;
        if (foreground) main.post(watch);
    }

    /** The web layer beats and takes remote commands itself. */
    private boolean webLive() {
        return observed && webForeground;
    }

    /** The web layer listens for refresh requests: native asks it first and rotates itself if it stays silent. */
    void setWebLoaded(boolean loaded) {
        api.setWebOwnsRefresh(loaded, loaded ? () -> main.post(() -> emit("refresh", new JSObject())) : null);
    }

    void setDeviceProfile(String profile) {
        prefs.edit().putString("deviceProfile", profile).apply();
    }

    /** `stage` suspends the saved crossfade while a karaoke stage is open; it is never saved. */
    void setGain(String mode, int preamp, double duck, int crossfadeSeconds, boolean stage) {
        this.mode = mode;
        this.preamp = preamp;
        this.duck = duck;
        this.stage = stage;
        prefs.edit().putString("replayGain", mode).putInt("preamp", preamp).putInt("crossfade", crossfadeSeconds).apply();
        crossfade.setSeconds(crossfadeSeconds);
        main.post(player::invalidate);
        applyGain();
    }

    /** Rule 30 of the karaoke spec: stems mixed by two players slaved to `exo`. */
    void setStems(String key, String instrumentalUrl, String vocalsUrl) {
        stems.load(key, instrumentalUrl, vocalsUrl);
        main.post(player::invalidate);
    }

    void setStemMix(float mainLevel, float instrumental, float vocals) {
        stems.setMix(new StemCompanions.Mix(mainLevel, instrumental, vocals));
    }

    void clearStems() {
        stems.clear();
        main.post(player::invalidate);
    }

    void setRouted(boolean routed) {
        player.routed = routed;
        main.post(player::invalidate);
        main.post(() -> exo.setPauseAtEndOfMediaItems(routed));
    }

    String absolute(String path) {
        return api.absolute(path);
    }

    ExoPlayer exo() {
        return exo;
    }

    void edit(Runnable r) {
        jsEditing = true;
        try {
            r.run();
        } finally {
            jsEditing = false;
        }
    }

    /** `order` is the play-order index of each entry of the web layer's original order. */
    void setQueue(List<MediaItem> items, int index, long startMs, boolean autoplay, boolean shuffle, @Nullable int[] order) {
        original = idsIn(items, order);
        lastIndex = -1;
        book = null;
        shuffled = shuffle;
        sessionKey = api.activeKey();
        edit(() -> exo.setMediaItems(items, index, startMs));
        exo.prepare();
        exo.setPlayWhenReady(autoplay);
        PlaybackService.start(context);
        main.removeCallbacks(watch);
        main.post(watch);
    }

    /** Replaces the order around the current entry, which the web layer keeps at `index`. */
    void updateQueue(List<MediaItem> items, int index, boolean shuffle, @Nullable int[] order) {
        int cur = exo.getCurrentMediaItemIndex();
        if (cur < 0 || cur >= exo.getMediaItemCount() || index >= items.size()
                || !exo.getCurrentMediaItem().mediaId.equals(items.get(index).mediaId)) {
            setQueue(items, index, C.TIME_UNSET, exo.getPlayWhenReady(), shuffle, order);
            return;
        }
        original = idsIn(items, order);
        shuffled = shuffle;
        edit(() -> {
            exo.removeMediaItems(cur + 1, exo.getMediaItemCount());
            exo.addMediaItems(items.subList(index + 1, items.size()));
            exo.removeMediaItems(0, cur);
            exo.addMediaItems(0, items.subList(0, index));
        });
        // The current entry may have moved: a stale index would hide the next transition.
        lastIndex = exo.getCurrentMediaItemIndex();
        applyGain();
    }

    void setRepeat(String mode) {
        exo.setRepeatMode("one".equals(mode) ? Player.REPEAT_MODE_ONE
                : "all".equals(mode) ? Player.REPEAT_MODE_ALL : Player.REPEAT_MODE_OFF);
    }

    /** Shuffling keeps the current track first; turning it off restores the original order around it. */
    private void setShuffle(boolean on) {
        if (on == shuffled) return;
        List<Integer> order;
        if (on) {
            original = itemIds();
            int cur = exo.getCurrentMediaItemIndex();
            order = new ArrayList<>();
            for (int i = 0; i < original.size(); i++) if (i != cur) order.add(i);
            Collections.shuffle(order);
            order.add(0, cur);
        } else {
            order = originalOrder(original, itemIds());
        }
        shuffled = on;
        // Moved, not re-added: exo's copy of a played entry holds a stream URL whose session may have ended.
        edit(() -> reorder(order, exo::moveMediaItem));
        lastIndex = exo.getCurrentMediaItemIndex();
    }

    private List<Long> itemIds() {
        List<Long> ids = new ArrayList<>();
        for (int i = 0; i < exo.getMediaItemCount(); i++) ids.add(itemOf(exo.getMediaItemAt(i)));
        return ids;
    }

    private static List<Long> idsIn(List<MediaItem> items, @Nullable int[] order) {
        List<Long> ids = new ArrayList<>();
        if (order != null) for (int i : order) ids.add(itemOf(items.get(i)));
        return ids;
    }

    /** Where each entry of `original` sits in `now`; the entries it lacks (added since) follow in play order. */
    static List<Integer> originalOrder(List<Long> original, List<Long> now) {
        boolean[] taken = new boolean[now.size()];
        List<Integer> order = new ArrayList<>();
        for (Long id : original) {
            for (int i = 0; i < now.size(); i++) {
                if (taken[i] || !Objects.equals(id, now.get(i))) continue;
                taken[i] = true;
                order.add(i);
                break;
            }
        }
        for (int i = 0; i < now.size(); i++) if (!taken[i]) order.add(i);
        return order;
    }

    /** Puts at each slot `k` the entry now at `order[k]`, one `move(from, to)` at a time. */
    static void reorder(List<Integer> order, BiConsumer<Integer, Integer> move) {
        List<Integer> at = new ArrayList<>();
        for (int i = 0; i < order.size(); i++) at.add(i);
        for (int k = 0; k < order.size(); k++) {
            int from = at.indexOf(order.get(k));
            if (from == k) continue;
            move.accept(from, k);
            at.add(k, at.remove(from));
        }
    }

    void setBook(@Nullable Book book) {
        this.book = book;
    }

    void stop() {
        beat(false);
        face.leave(sessionKey);
        stems.clear();
        crossfade.cancel();
        edit(() -> {
            exo.stop();
            exo.clearMediaItems();
        });
        stopSessions();
        endLeaving();
        previousItem = null;
        sessionKey = null;
        book = null;
        lastIndex = -1;
        PlaybackService.musicStopped(context);
    }

    // ---- library session ----

    MediaLibraryService.MediaLibrarySession createSession(MediaLibraryService service) {
        Intent open = new Intent(service, MainActivity.class).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
        session = new MediaLibraryService.MediaLibrarySession.Builder(service, player, new LibraryCallback())
                .setId(PlaybackService.MUSIC_SESSION_ID)
                .setSessionActivity(PendingIntent.getActivity(service, 0, open, PendingIntent.FLAG_IMMUTABLE))
                .build();
        return session;
    }

    void releaseSession() {
        if (session != null) session.release();
        session = null;
    }

    // ---- streams ----

    /** A music track opens as the file or as the item's HLS stream, whichever the server decides. */
    private final class TrackSourceFactory implements MediaSource.Factory {
        private final MediaSource.Factory base;

        TrackSourceFactory(MediaSource.Factory base) {
            this.base = base;
        }

        @Override
        public MediaSource.Factory setDrmSessionManagerProvider(DrmSessionManagerProvider provider) {
            base.setDrmSessionManagerProvider(provider);
            return this;
        }

        @Override
        public MediaSource.Factory setLoadErrorHandlingPolicy(LoadErrorHandlingPolicy policy) {
            base.setLoadErrorHandlingPolicy(policy);
            return this;
        }

        @Override
        public int[] getSupportedTypes() {
            return base.getSupportedTypes();
        }

        @Override
        public MediaSource createMediaSource(MediaItem item) {
            if (item.localConfiguration == null || !MusicCatalog.SCHEME.equals(item.localConfiguration.uri.getScheme())) {
                return base.createMediaSource(item);
            }
            return new DeferredMediaSource(item, base, this::open, io);
        }

        private MediaItem open(MediaItem item) throws IOException {
            String key = boundKey();
            Resolved r = resolveTrack(Long.parseLong(item.localConfiguration.uri.getHost()), key);
            if (!r.hls) return item;
            return item.buildUpon().setUri(api.streamUrl(r.path, r.sessionId, r.mediaFileId, key))
                    .setMimeType(MimeTypes.APPLICATION_M3U8).build();
        }
    }

    private DataSpec resolve(DataSpec spec) throws IOException {
        if (!MusicCatalog.SCHEME.equals(spec.uri.getScheme())) return spec;
        String key = boundKey();
        Resolved r = resolveTrack(Long.parseLong(spec.uri.getHost()), key);
        return spec.withUri(Uri.parse(api.streamUrl(r.path, r.sessionId, r.mediaFileId, key)));
    }

    /** The session the queue started under, once it is still the signed-in one; otherwise the queue ends. */
    private String boundKey() throws IOException {
        String key = sessionKey;
        if (key == null || !key.equals(api.activeKey())) {
            main.post(this::stop);
            throw new FliksApi.SessionChanged();
        }
        return key;
    }

    private Resolved resolveTrack(Long itemId, String key) throws IOException {
        Resolved known = resolved.get(itemId);
        if (known == null && itemId.equals(leavingItem)) known = leaving;
        if (known != null) return known;
        String profile = prefs.getString("deviceProfile", null);
        if (profile == null) throw new IOException("no device profile");
        try {
            JSONObject info = api.postJson("/api/items/" + itemId + "/playback-info?startAt=0", profile, key);
            boolean hls = !"DirectPlay".equals(info.optString("playMethod"));
            JSONArray parts = info.optJSONArray("parts");
            String url = !hls && parts != null && parts.length() > 0 ? parts.getJSONObject(0).getString("playUrl")
                    : info.getString("playUrl");
            int q = url.indexOf('?');
            Resolved r = new Resolved(q < 0 ? url : url.substring(0, q), info.optString("sessionId"),
                    info.optLong("mediaFileId"), info.optDouble("durationSeconds", 0), hls);
            resolved.put(itemId, r);
            main.post(this::emitTrack);
            return r;
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }

    private void endSession(String sessionId, String key) {
        if (sessionId.isEmpty()) return;
        try {
            api.send("DELETE", "/api/stream/sessions/" + Uri.encode(sessionId), null, key);
        } catch (IOException ignored) {
            // The server expires an abandoned session.
        }
    }

    private void stopSessions(@Nullable Long... keep) {
        String key = sessionKey;
        List<Long> kept = Arrays.asList(keep);
        for (Map.Entry<Long, Resolved> e : resolved.entrySet()) {
            if (kept.contains(e.getKey())) continue;
            resolved.remove(e.getKey());
            String sid = e.getValue().sessionId;
            if (key != null) io.execute(() -> endSession(sid, key));
        }
    }

    private void endLeaving() {
        Resolved r = leaving;
        leaving = null;
        leavingItem = null;
        String key = sessionKey;
        if (r != null && key != null) io.execute(() -> endSession(r.sessionId, key));
    }

    // ---- events ----

    private void emit(String event, JSObject data) {
        if (emitter != null) emitter.emit(event, data);
    }

    @Nullable
    private static Long itemOf(@Nullable MediaItem item) {
        Bundle x = item == null ? null : item.mediaMetadata.extras;
        return x != null && x.containsKey(MusicCatalog.X_ITEM) ? x.getLong(MusicCatalog.X_ITEM) : null;
    }

    private void emitTrack() {
        JSObject o = new JSObject();
        o.put("index", exo.getCurrentMediaItemIndex());
        Long item = itemOf(exo.getCurrentMediaItem());
        Resolved r = item == null ? null : resolved.get(item);
        if (item != null) o.put("itemId", item);
        if (r != null) {
            o.put("mediaFileId", r.mediaFileId);
            o.put("sessionId", r.sessionId);
        }
        emit("track", o);
    }

    private void emitState() {
        JSObject o = new JSObject();
        int s = exo.getPlaybackState();
        o.put("playing", exo.isPlaying());
        o.put("playWhenReady", exo.getPlayWhenReady());
        o.put("buffering", s == Player.STATE_BUFFERING);
        o.put("ready", s == Player.STATE_READY);
        o.put("ended", s == Player.STATE_ENDED || heldAtEnd);
        emit("state", o);
    }

    private void emitPosition() {
        JSObject o = new JSObject();
        o.put("index", exo.getCurrentMediaItemIndex());
        o.put("position", exo.getCurrentPosition() / 1000.0);
        long d = exo.getDuration();
        o.put("duration", d == C.TIME_UNSET ? 0 : d / 1000.0);
        emit("position", o);
    }

    /** Hands the web layer what is playing when it attaches after the player started. */
    void snapshot() {
        if (exo.getMediaItemCount() == 0) return;
        emitQueue();
        emitTrack();
        emitState();
    }

    private void emitQueue() {
        JSArray tracks = new JSArray();
        for (int i = 0; i < exo.getMediaItemCount(); i++) {
            MediaItem m = exo.getMediaItemAt(i);
            Bundle x = m.mediaMetadata.extras;
            if (x == null || !x.containsKey(MusicCatalog.X_ITEM)) continue;
            JSObject t = new JSObject();
            t.put("itemId", x.getLong(MusicCatalog.X_ITEM));
            t.put("mediaId", x.getLong(MusicCatalog.X_MEDIA));
            t.put("title", String.valueOf(m.mediaMetadata.title));
            t.put("artists", String.valueOf(m.mediaMetadata.artist));
            t.put("albumTitle", String.valueOf(m.mediaMetadata.albumTitle));
            t.put("coverUrl", m.mediaMetadata.artworkUri == null ? null : api.relative(m.mediaMetadata.artworkUri.toString()));
            t.put("durationSeconds", m.mediaMetadata.durationMs == null ? null : m.mediaMetadata.durationMs / 1000.0);
            for (String k : new String[]{MusicCatalog.X_GAIN, MusicCatalog.X_PEAK, MusicCatalog.X_ALBUM_GAIN, MusicCatalog.X_ALBUM_PEAK}) {
                double v = x.getDouble(k, Double.NaN);
                t.put(k.substring(6), Double.isNaN(v) ? null : v);
            }
            tracks.put(t);
        }
        JSObject o = new JSObject();
        o.put("tracks", tracks);
        o.put("index", exo.getCurrentMediaItemIndex());
        o.put("shuffle", shuffled);
        if (shuffled) o.put("order", new JSArray(originalOrder(original, itemIds())));
        o.put("repeat", repeat());
        emit("queue", o);
    }

    private String repeat() {
        int mode = exo.getRepeatMode();
        return mode == Player.REPEAT_MODE_ONE ? "one" : mode == Player.REPEAT_MODE_ALL ? "all" : "off";
    }

    /** The queue as the web layer sends it: at most 500 ids around the current track, index rebased. */
    private JSONObject wireQueue() throws JSONException {
        int n = exo.getMediaItemCount();
        int index = exo.getCurrentMediaItemIndex();
        int start = Math.max(0, Math.min(index - WIRE_QUEUE_MAX / 2, n - WIRE_QUEUE_MAX));
        JSONArray ids = new JSONArray();
        for (int i = start; i < Math.min(n, start + WIRE_QUEUE_MAX); i++) ids.put(itemOf(exo.getMediaItemAt(i)));
        return new JSONObject().put("itemIds", ids).put("index", index - start)
                .put("shuffle", shuffled).put("repeat", repeat()).put("fadeOut", player.fadeOutMs() / 1000.0);
    }

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            if (!exo.isPlaying()) return;
            emitPosition();
            long now = System.currentTimeMillis();
            if (now - lastBeat >= BEAT_MS) beat(true);
            main.postDelayed(this, TICK_MS);
        }
    };

    /** Beats and remote commands for as long as the web layer cannot: backgrounded (its renderer may be
     *  frozen) or gone. The device is then a remote target of its own (`remote.md` rule 21a). */
    private final Runnable watch = new Runnable() {
        @Override
        public void run() {
            main.removeCallbacks(this);
            if (exo.getMediaItemCount() == 0) return;
            long now = System.currentTimeMillis();
            if (exo.isPlaying()) playedAt = now;
            boolean web = webLive() && !ack.owed(now);
            if (web || now - playedAt > FACE_LINGER_MS) face.leave(sessionKey);
            else if (sessionKey != null) face.poll(sessionKey);
            main.postDelayed(this, WATCH_MS);
        }
    };

    private void onRemote(JSONObject event) {
        String type = event.optString("type");
        if ("session.superseded".equals(type)) {
            stop();
            return;
        }
        if (!"remote.command".equals(type) || event.optLong("expiresAt") < System.currentTimeMillis()) return;
        String action = event.optString("action");
        if (!handles(action, event)) return;
        ack.applied(event.optString("cmdId", null), System.currentTimeMillis());
        switch (action) {
            case "play": exo.play(); break;
            case "pause": exo.pause(); break;
            case "playpause": if (exo.isPlaying()) exo.pause(); else exo.play(); break;
            case "stop": stop(); break;
            case "seek": seekTo(event.optDouble("positionSeconds", 0)); break;
            case "next": if (itemOf(exo.getCurrentMediaItem()) == null) exo.seekForward(); else exo.seekToNextMediaItem(); break;
            case "prev": if (itemOf(exo.getCurrentMediaItem()) == null) exo.seekBack(); else exo.seekToPreviousMediaItem(); break;
            case "load":
                if (event.has("positionSeconds")) seekTo(event.optDouble("positionSeconds", 0));
                if (event.optBoolean("paused", false)) exo.pause(); else exo.play();
                break;
            case "shuffle":
                setShuffle(event.has("shuffle") ? event.optBoolean("shuffle") : !shuffled);
                emitQueue();
                break;
            case "repeat":
                setRepeat(event.optString("repeat", repeat()));
                emitQueue();
                break;
            default: break;
        }
        // After the player settled: the beat carries the state the command led to, and acknowledges it.
        if (!"stop".equals(action)) main.postDelayed(() -> beat(exo.isPlaying()), 300);
    }

    /** What the service can do alone, as declared to the server (`NativeFace.ACTIONS`). */
    private boolean handles(String action, JSONObject event) {
        switch (action) {
            case "play": case "pause": case "playpause": case "stop": case "seek": case "next": case "prev":
                return true;
            case "shuffle": case "repeat":
                return itemOf(exo.getCurrentMediaItem()) != null;
            case "load": {
                // Resuming the file it holds (the server compares files too), a book's parts included.
                long file = event.optLong("mediaFileId", -1);
                return file >= 0 && file == heldFile();
            }
            default:
                return false;
        }
    }

    /** The media file of what the player holds; -1 with nothing loaded. */
    private long heldFile() {
        Book b = book;
        if (b != null) return b.mediaFileId;
        Long item = itemOf(exo.getCurrentMediaItem());
        Resolved r = item == null ? null : resolved.get(item);
        return r == null ? -1 : r.mediaFileId;
    }

    /** `position` is in the track, or in the whole book for parts. */
    private void seekTo(double position) {
        Book b = book;
        int part = 0;
        if (b != null) {
            while (part + 1 < b.offsets.length && b.offsets[part + 1] <= position) part++;
            exo.seekTo(part, (long) ((position - b.offsets[part]) * 1000));
        } else {
            exo.seekTo(exo.getCurrentMediaItemIndex(), (long) (position * 1000));
        }
    }

    /** Progress to the server for what the web layer does not take care of. */
    private void beat(boolean playing) {
        long now = System.currentTimeMillis();
        lastBeat = now;
        MediaItem current = exo.getCurrentMediaItem();
        // An owed ack beats even when the web layer is back: the command was applied here, so only this beat knows it.
        if ((webLive() && !ack.owed(now)) || current == null) return;
        if (!webLive()) face.want();
        Book b = book;
        Long item = itemOf(current);
        Resolved r = item == null ? null : resolved.get(item);
        if (b == null && r == null) return;
        String key = sessionKey;
        if (key == null || !key.equals(api.activeKey())) {
            main.post(this::stop);
            return;
        }
        long d = exo.getDuration();
        double position = exo.getCurrentPosition() / 1000.0;
        try {
            JSONObject body = new JSONObject().put("state", playing ? "playing" : "paused");
            String target = face.targetId();
            if (target != null) body.put("targetId", target);
            long media;
            if (b != null) {
                int i = exo.getCurrentMediaItemIndex();
                media = b.mediaId;
                body.put("positionSeconds", (i < b.offsets.length ? b.offsets[i] : 0) + position)
                        .put("durationSeconds", b.duration).put("mediaFileId", b.mediaFileId)
                        .put("itemId", b.itemId).put("sessionId", b.sessionId);
            } else {
                media = current.mediaMetadata.extras.getLong(MusicCatalog.X_MEDIA);
                body.put("positionSeconds", position)
                        .put("durationSeconds", d == C.TIME_UNSET ? r.duration : d / 1000.0)
                        .put("mediaFileId", r.mediaFileId).put("itemId", item).put("sessionId", r.sessionId);
                JSONObject queue = wireQueue();
                String sent = r.sessionId + ":" + queue;
                if (!sent.equals(queueSent)) {
                    body.put("queue", queue);
                    queueSent = sent;
                }
            }
            boolean withQueue = body.has("queue");
            String cmd = ack.id();
            if (cmd != null) body.put("lastCmdId", cmd);
            String payload = body.toString();
            io.execute(() -> {
                try {
                    face.ensure(key);
                } catch (IOException ignored) {
                    // The beat does not depend on the registration: an older server refuses `actions`.
                }
                try {
                    api.send("PUT", "/api/playback/media/" + media + "/state", payload, key);
                    if (cmd != null) {
                        ack.sent(cmd);
                        main.post(watch);
                    }
                } catch (IOException ignored) {
                    if (withQueue) queueSent = null;
                    // A paused player has no tick: an owed ack retries by itself within its grace.
                    if (cmd != null && ack.owed(System.currentTimeMillis())) {
                        main.postDelayed(() -> beat(exo.isPlaying()), ACK_RETRY_MS);
                    }
                }
            });
        } catch (JSONException ignored) {
            // Built from numbers and strings.
        }
    }

    // ---- gain ----

    private void applyGain() {
        float factor = factorOf(exo.getCurrentMediaItem());
        mixer.setGain(PcmMixer.Role.QUEUE, (float) (factor * duck) * stems.mainLevel() * crossfade.inLevel());
        stems.setVolumes((float) (factor * duck));
        MediaItem old = crossfade.item();
        mixer.setGain(PcmMixer.Role.TAIL, old == null ? 0f : (float) (factorOf(old) * duck) * crossfade.outLevel());
    }

    /** ReplayGain of a track, before ducking and the fade. */
    private float factorOf(@Nullable MediaItem cur) {
        Bundle x = cur == null ? null : cur.mediaMetadata.extras;
        float factor = 1f;
        if (x != null && !"off".equals(mode)) {
            boolean album = "album".equals(mode) && singleAlbum() && !Double.isNaN(x.getDouble(MusicCatalog.X_ALBUM_GAIN, Double.NaN));
            double g = x.getDouble(album ? MusicCatalog.X_ALBUM_GAIN : MusicCatalog.X_GAIN, Double.NaN);
            double peak = x.getDouble(album ? MusicCatalog.X_ALBUM_PEAK : MusicCatalog.X_PEAK, Double.NaN);
            if (!Double.isNaN(g)) {
                double f = Math.pow(10, (g + preamp) / 20);
                factor = (float) (peak > 0 && f * peak > 1 ? 1 / peak : f);
            }
        }
        return factor;
    }

    private boolean singleAlbum() {
        long first = -1;
        for (int i = 0; i < exo.getMediaItemCount(); i++) {
            Bundle x = exo.getMediaItemAt(i).mediaMetadata.extras;
            long m = x == null ? -1 : x.getLong(MusicCatalog.X_MEDIA, -1);
            if (first < 0) first = m;
            else if (m != first) return false;
        }
        return first >= 0;
    }

    private final class Listener implements Player.Listener {
        @Override
        public void onMediaItemTransition(@Nullable MediaItem item, int reason) {
            Log.d(TAG, "transition reason=" + reason + " to " + (item == null ? null : item.mediaId));
            heldAtEnd = false;
            if (stems.active()) {
                stems.clear();
                emit("stems", new JSObject().put("state", "cleared"));
            }
            applyGain();
            int index = exo.getCurrentMediaItemIndex();
            if (index != lastIndex) {
                beat(exo.getPlayWhenReady());
                lastIndex = index;
                // The next track resolves ahead; the one left ends a track later (sooner would park the account
                // session) and leaves the cache: a session that claimed once is ignored, so a return opens a new one.
                Long next = exo.hasNextMediaItem() ? itemOf(exo.getMediaItemAt(exo.getNextMediaItemIndex())) : null;
                Long current = itemOf(item);
                Resolved left = previousItem == null || previousItem.equals(current) ? null : resolved.remove(previousItem);
                stopSessions(current, next);
                endLeaving();
                leaving = left;
                leavingItem = left == null ? null : previousItem;
                previousItem = current;
                emitTrack();
            }
        }

        @Override
        public void onRepeatModeChanged(int mode) {
            player.invalidate();
        }

        @Override
        public void onShuffleModeEnabledChanged(boolean enabled) {
            player.invalidate();
        }

        @Override
        public void onTimelineChanged(Timeline timeline, int reason) {
            if (reason == Player.TIMELINE_CHANGE_REASON_PLAYLIST_CHANGED && !jsEditing && externalQueue) {
                // A controller's queue starts afresh like the web layer's (`setQueue`), in its own order.
                externalQueue = false;
                lastIndex = -1;
                book = null;
                exo.setPlaybackSpeed(1f);
                shuffled = false;
                emitQueue();
            }
            if (timeline.isEmpty()) PlaybackService.musicStopped(context);
        }

        @Override
        public void onIsPlayingChanged(boolean playing) {
            main.removeCallbacks(tick);
            playedAt = System.currentTimeMillis();
            if (playing) {
                recoveredAt = -1;
                main.post(tick);
                main.post(watch);
                beat(true);
            } else beat(false);
            emitState();
        }

        @Override
        public void onPlaybackStateChanged(int state) {
            Log.d(TAG, "state=" + state + " item=" + exo.getCurrentMediaItemIndex() + " position=" + exo.getCurrentPosition()
                    + "/" + exo.getDuration());
            emitState();
            if (state == Player.STATE_ENDED) emitPosition();
        }

        @Override
        public void onPlayWhenReadyChanged(boolean playWhenReady, int reason) {
            heldAtEnd = !playWhenReady && reason == Player.PLAY_WHEN_READY_CHANGE_REASON_END_OF_MEDIA_ITEM;
            emitState();
        }

        @Override
        public void onPositionDiscontinuity(Player.PositionInfo oldPosition, Player.PositionInfo newPosition, int reason) {
            if (reason != Player.DISCONTINUITY_REASON_SEEK || !heldAtEnd) return;
            heldAtEnd = false;
            emitState();
        }

        @Override
        public void onPlayerError(PlaybackException error) {
            int index = exo.getCurrentMediaItemIndex();
            if (recoveredAt != index) {
                recoveredAt = index;
                exo.prepare();
                return;
            }
            JSObject o = new JSObject();
            o.put("message", String.valueOf(error.getMessage()));
            emit("error", o);
        }
    }

    /** What a controller (Auto, notification, headset) does goes to the web layer while a
     *  party drives the audio, which sends it as an intent to the server. */
    private final class RoutedPlayer extends ForwardingPlayer {
        volatile boolean routed;

        private final java.util.List<Player.Listener> listeners = new java.util.concurrent.CopyOnWriteArrayList<>();

        RoutedPlayer(Player p) {
            super(p);
        }

        /** The session shows the track ending where the crossfade hands over to the next one. */
        private long fadeOutMs() {
            int next = getNextMediaItemIndex();
            long nextMs = next == C.INDEX_UNSET ? C.TIME_UNSET : Crossfade.durationMs(this, next);
            return Crossfade.fadeOutMs(crossfadeAllowed() && !crossfade.gaveUp(), next != C.INDEX_UNSET && next != getCurrentMediaItemIndex(),
                    crossfade.seconds(), super.getDuration(), nextMs);
        }

        private long end(long full) {
            return full == C.TIME_UNSET ? full : full - fadeOutMs();
        }

        private long upTo(long position) {
            long d = getDuration();
            return d == C.TIME_UNSET ? position : Math.min(position, d);
        }

        @Override public long getDuration() { return end(super.getDuration()); }
        @Override public long getContentDuration() { return end(super.getContentDuration()); }
        @Override public long getCurrentPosition() { return upTo(super.getCurrentPosition()); }
        @Override public long getContentPosition() { return upTo(super.getContentPosition()); }
        @Override public long getBufferedPosition() { return upTo(super.getBufferedPosition()); }
        @Override public long getContentBufferedPosition() { return upTo(super.getContentBufferedPosition()); }

        @Override
        public void addListener(Player.Listener l) {
            listeners.add(l);
            super.addListener(l);
        }

        @Override
        public void removeListener(Player.Listener l) {
            listeners.remove(l);
            super.removeListener(l);
        }

        /** A setting that moves the fade-out raises no player event: tell the session to read the duration again. */
        void invalidate() {
            for (Player.Listener l : listeners) l.onTimelineChanged(getCurrentTimeline(), Player.TIMELINE_CHANGE_REASON_SOURCE_UPDATE);
        }

        boolean routing() {
            return routed && observed;
        }

        private boolean route(String command, double value) {
            if (!routing()) return false;
            JSObject o = new JSObject();
            o.put("command", command);
            o.put("value", value);
            emit("command", o);
            return true;
        }

        /** A party has one current track: a jump to another queue entry has no intent, so it is dropped. */
        private boolean routeSeek(int index, long ms) {
            if (!routing()) return false;
            if (index == getCurrentMediaItemIndex()) route("seek", ms == C.TIME_UNSET ? 0 : ms / 1000.0);
            return true;
        }

        @Override public void play() { if (!route("play", 0)) super.play(); }
        @Override public void pause() { if (!route("pause", 0)) super.pause(); }
        /** Audiobook parts have no tracks to skip: next and previous step like the skip buttons. */
        private boolean isBook() {
            return itemOf(getCurrentMediaItem()) == null;
        }

        @Override public void seekToNext() { if (isBook()) seekForward(); else if (!route("next", 0)) super.seekToNext(); }
        @Override public void seekToNextMediaItem() { if (isBook()) seekForward(); else if (!route("next", 0)) super.seekToNextMediaItem(); }
        @Override public void seekToPrevious() { if (isBook()) seekBack(); else if (!route("previous", 0)) super.seekToPrevious(); }
        @Override public void seekToPreviousMediaItem() { if (isBook()) seekBack(); else if (!route("previous", 0)) super.seekToPreviousMediaItem(); }
        @Override public void seekTo(long ms) { if (!routeSeek(getCurrentMediaItemIndex(), ms)) super.seekTo(ms); }
        @Override public void seekTo(int index, long ms) { if (!routeSeek(index, ms)) super.seekTo(index, ms); }
        @Override public void seekToDefaultPosition() { if (!routeSeek(getCurrentMediaItemIndex(), C.TIME_UNSET)) super.seekToDefaultPosition(); }
        @Override public void seekToDefaultPosition(int index) { if (!routeSeek(index, C.TIME_UNSET)) super.seekToDefaultPosition(index); }
        @Override public void seekBack() {
            if (!routeSeek(getCurrentMediaItemIndex(), Math.max(0, getCurrentPosition() - getSeekBackIncrement()))) super.seekBack();
        }
        @Override public void seekForward() {
            if (!routeSeek(getCurrentMediaItemIndex(), getCurrentPosition() + getSeekForwardIncrement())) super.seekForward();
        }
    }

    private final class LibraryCallback implements MediaLibraryService.MediaLibrarySession.Callback {
        private <T> ListenableFuture<LibraryResult<T>> async(Work<T> work) {
            SettableFuture<LibraryResult<T>> f = SettableFuture.create();
            io.execute(() -> {
                try {
                    if (!api.signedIn()) {
                        Log.w(TAG, "car browse: no signed-in session");
                        f.set(signIn());
                        return;
                    }
                    f.set(work.run());
                } catch (FliksApi.HttpError e) {
                    Log.w(TAG, "car browse failed: HTTP " + e.status, e);
                    f.set(e.status == 401 ? signIn() : LibraryResult.ofError(LibraryResult.RESULT_ERROR_UNKNOWN));
                } catch (IOException | JSONException | RuntimeException e) {
                    Log.w(TAG, "car browse failed", e);
                    f.set(LibraryResult.ofError(LibraryResult.RESULT_ERROR_IO));
                }
            });
            return f;
        }

        /** Replicated to the playback state, where Auto shows the message and a button opening the app. */
        private <T> LibraryResult<T> signIn() {
            Bundle x = new Bundle();
            x.putString(MediaConstants.EXTRAS_KEY_ERROR_RESOLUTION_ACTION_LABEL_COMPAT, context.getString(R.string.auto_open_app));
            x.putParcelable(MediaConstants.EXTRAS_KEY_ERROR_RESOLUTION_ACTION_INTENT_COMPAT, session.getSessionActivity());
            return LibraryResult.ofError(new SessionError(SessionError.ERROR_SESSION_AUTHENTICATION_EXPIRED,
                    context.getString(R.string.auto_sign_in), x));
        }

        /** Other apps connect with the default commands minus library browse, search and playback start. */
        @Override
        public MediaSession.ConnectionResult onConnect(MediaSession s, MediaSession.ControllerInfo c) {
            if (c.isTrusted() || c.getPackageName().equals(context.getPackageName())
                    || s.isMediaNotificationController(c) || s.isAutomotiveController(c) || s.isAutoCompanionController(c)) {
                return MediaLibraryService.MediaLibrarySession.Callback.super.onConnect(s, c);
            }
            SessionCommands.Builder commands = MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS.buildUpon();
            for (int code : new int[] {
                    SessionCommand.COMMAND_CODE_LIBRARY_GET_LIBRARY_ROOT, SessionCommand.COMMAND_CODE_LIBRARY_GET_ITEM,
                    SessionCommand.COMMAND_CODE_LIBRARY_GET_CHILDREN, SessionCommand.COMMAND_CODE_LIBRARY_SEARCH,
                    SessionCommand.COMMAND_CODE_LIBRARY_GET_SEARCH_RESULT, SessionCommand.COMMAND_CODE_LIBRARY_SUBSCRIBE}) {
                commands.remove(code);
            }
            Player.Commands players = MediaSession.ConnectionResult.DEFAULT_PLAYER_COMMANDS.buildUpon()
                    .removeAll(Player.COMMAND_PLAY_PAUSE, Player.COMMAND_PREPARE, Player.COMMAND_SET_MEDIA_ITEM,
                            Player.COMMAND_CHANGE_MEDIA_ITEMS)
                    .build();
            return new MediaSession.ConnectionResult.AcceptedResultBuilder(s)
                    .setAvailableSessionCommands(commands.build())
                    .setAvailablePlayerCommands(players)
                    .build();
        }

        @Override
        public ListenableFuture<LibraryResult<MediaItem>> onGetLibraryRoot(
                MediaLibraryService.MediaLibrarySession s, MediaSession.ControllerInfo c,
                @Nullable MediaLibraryService.LibraryParams params) {
            return Futures.immediateFuture(LibraryResult.ofItem(catalog.root(), params));
        }

        @Override
        public ListenableFuture<LibraryResult<MediaItem>> onGetItem(
                MediaLibraryService.MediaLibrarySession s, MediaSession.ControllerInfo c, String mediaId) {
            return async(() -> {
                MediaItem item = catalog.item(mediaId);
                return item == null ? LibraryResult.ofError(LibraryResult.RESULT_ERROR_BAD_VALUE) : LibraryResult.ofItem(item, null);
            });
        }

        @Override
        public ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> onGetChildren(
                MediaLibraryService.MediaLibrarySession s, MediaSession.ControllerInfo c, String parentId,
                int page, int pageSize, @Nullable MediaLibraryService.LibraryParams params) {
            return async(() -> LibraryResult.ofItemList(ImmutableList.copyOf(catalog.children(parentId, page, pageSize)), params));
        }

        @Override
        public ListenableFuture<LibraryResult<Void>> onSearch(
                MediaLibraryService.MediaLibrarySession s, MediaSession.ControllerInfo c, String query,
                @Nullable MediaLibraryService.LibraryParams params) {
            return async(() -> {
                List<MediaItem> found = catalog.search(query);
                searches.put(query, found);
                s.notifySearchResultChanged(c, query, found.size(), params);
                return LibraryResult.ofVoid();
            });
        }

        @Override
        public ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> onGetSearchResult(
                MediaLibraryService.MediaLibrarySession s, MediaSession.ControllerInfo c, String query,
                int page, int pageSize, @Nullable MediaLibraryService.LibraryParams params) {
            return async(() -> {
                List<MediaItem> found = searches.get(query);
                if (found == null) found = catalog.search(query);
                int from = Math.min(page * pageSize, found.size());
                return LibraryResult.ofItemList(ImmutableList.copyOf(found.subList(from, Math.min(from + pageSize, found.size()))), params);
            });
        }

        @Override
        public ListenableFuture<List<MediaItem>> onAddMediaItems(
                MediaSession s, MediaSession.ControllerInfo c, List<MediaItem> items) {
            if (player.routing() || book != null || !bindSession()) return refused();
            return Futures.transform(expandAll(items), q -> q.items, io);
        }

        @Override
        public ListenableFuture<MediaSession.MediaItemsWithStartPosition> onSetMediaItems(
                MediaSession s, MediaSession.ControllerInfo c, List<MediaItem> items, int startIndex, long startPositionMs) {
            if (player.routing()) return refused();
            sessionKey = api.activeKey();
            externalQueue = true;
            return Futures.transform(expandAll(items), q -> new MediaSession.MediaItemsWithStartPosition(
                    q.items, items.size() == 1 ? q.start : startIndex, startPositionMs), io);
        }

        private <T> ListenableFuture<T> refused() {
            return Futures.immediateFailedFuture(new UnsupportedOperationException("a party drives the audio"));
        }

        /** An empty queue takes the signed-in session; a queue of another session takes nothing. */
        private boolean bindSession() {
            String key = sessionKey;
            if (key == null) {
                sessionKey = api.activeKey();
                return sessionKey != null;
            }
            return key.equals(api.activeKey());
        }

        private ListenableFuture<MusicCatalog.Queue> expandAll(List<MediaItem> items) {
            SettableFuture<MusicCatalog.Queue> f = SettableFuture.create();
            io.execute(() -> {
                try {
                    List<MediaItem> out = new ArrayList<>();
                    int start = 0;
                    for (MediaItem item : items) {
                        if (item.localConfiguration != null) {
                            out.add(item);
                            continue;
                        }
                        MusicCatalog.Queue q = catalog.expand(item.mediaId);
                        if (items.size() == 1) start = q.start;
                        out.addAll(q.items);
                    }
                    f.set(new MusicCatalog.Queue(out, start));
                } catch (IOException | JSONException | RuntimeException e) {
                    f.setException(e);
                }
            });
            return f;
        }
    }

    private interface Work<T> {
        LibraryResult<T> run() throws IOException, JSONException;
    }
}
