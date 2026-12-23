package media.fliks.app;

import android.content.Context;
import android.net.Uri;

import androidx.annotation.OptIn;
import androidx.media3.common.C;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.common.util.UriUtil;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.cache.CacheDataSource;
import androidx.media3.datasource.cache.ContentMetadata;
import androidx.media3.datasource.cache.SimpleCache;
import androidx.media3.exoplayer.hls.playlist.HlsMediaPlaylist;
import androidx.media3.exoplayer.hls.playlist.HlsMultivariantPlaylist;
import androidx.media3.exoplayer.hls.playlist.HlsPlaylist;
import androidx.media3.exoplayer.hls.playlist.HlsPlaylistParser;
import androidx.media3.exoplayer.offline.Download;
import androidx.media3.exoplayer.upstream.ParsingLoadable;

import java.io.IOException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Seconds from the start that are whole in the cache, video and every audio: the end of a partial copy. */
@OptIn(markerClass = UnstableApi.class)
final class FlixPlayableLength {
    private static final class Track {
        final HlsMediaPlaylist playlist;
        /** Segments found whole so far, and their duration: never looked at again. */
        int whole;
        long us;

        Track(HlsPlaylist playlist) {
            this.playlist = (HlsMediaPlaylist) playlist;
        }
    }

    private static final Map<String, List<Track>> byId = new HashMap<>();

    /** Null until the playlists are cached. */
    static synchronized Double seconds(Context ctx, Download download) {
        SimpleCache cache = FlixDownloadUtil.getCache(ctx);
        List<Track> tracks = byId.get(download.request.id);
        if (tracks == null) {
            try {
                tracks = read(cache, download.request.uri);
            } catch (IOException e) {
                return null;
            }
            byId.put(download.request.id, tracks);
        }
        long end = Long.MAX_VALUE;
        for (Track track : tracks) {
            List<HlsMediaPlaylist.Segment> segments = track.playlist.segments;
            while (track.whole < segments.size() && whole(cache, track.playlist.baseUri, segments.get(track.whole))) {
                track.us += segments.get(track.whole++).durationUs;
            }
            end = Math.min(end, track.us);
        }
        return tracks.isEmpty() ? null : end / 1e6;
    }

    static synchronized void forget(String id) {
        byId.remove(id);
    }

    private static List<Track> read(SimpleCache cache, Uri uri) throws IOException {
        // No upstream: a playlist that is not cached yet fails instead of being fetched.
        DataSource source = new CacheDataSource.Factory().setCache(cache).setCacheWriteDataSinkFactory(null).createDataSource();
        HlsPlaylist root = load(source, uri);
        List<Track> tracks = new ArrayList<>();
        if (!(root instanceof HlsMultivariantPlaylist)) {
            tracks.add(new Track(root));
            return tracks;
        }
        HlsMultivariantPlaylist master = (HlsMultivariantPlaylist) root;
        for (HlsMultivariantPlaylist.Variant variant : master.variants) tracks.add(new Track(load(source, variant.url)));
        for (HlsMultivariantPlaylist.Rendition audio : master.audios) {
            if (audio.url != null) tracks.add(new Track(load(source, audio.url)));
        }
        return tracks;
    }

    private static HlsPlaylist load(DataSource source, Uri uri) throws IOException {
        return ParsingLoadable.load(source, new HlsPlaylistParser(), uri, C.DATA_TYPE_MANIFEST);
    }

    private static boolean whole(SimpleCache cache, String base, HlsMediaPlaylist.Segment segment) {
        HlsMediaPlaylist.Segment init = segment.initializationSegment;
        return (init == null || cached(cache, base, init)) && cached(cache, base, segment);
    }

    private static boolean cached(SimpleCache cache, String base, HlsMediaPlaylist.SegmentBase segment) {
        String key = UriUtil.resolve(base, segment.url);
        boolean ranged = segment.byteRangeLength != C.LENGTH_UNSET;
        long length = ranged ? segment.byteRangeLength : ContentMetadata.getContentLength(cache.getContentMetadata(key));
        return length != C.LENGTH_UNSET && cache.isCached(key, ranged ? segment.byteRangeOffset : 0, length);
    }
}
