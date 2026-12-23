package media.fliks.app;

import androidx.annotation.Nullable;

import org.json.JSONObject;

import java.time.Instant;
import java.time.format.DateTimeParseException;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** One TV home-screen card, read from a server row. */
final class TvCard {
    private static final Pattern EPISODE = Pattern.compile("S(\\d+)E(\\d+)(?: - (.*))?");

    int mediaId;
    boolean series;
    String title;
    /** The page or playback the card opens, as an app route. */
    String route;
    @Nullable String image;
    @Nullable String description;
    int season = -1;
    int episode = -1;
    @Nullable String episodeTitle;
    long positionMs;
    long durationMs;
    long lastPlayedMs;

    /** A `/api/playback/continue-watching` row; null for what a TV cannot play. */
    @Nullable
    static TvCard resume(JSONObject row) {
        TvCard c = video(row.optInt("mediaId"), string(row, "mediaType"), string(row, "mediaTitle"));
        int fileId = row.optInt("mediaFileId");
        if (c == null || fileId == 0) return null;
        c.route = "/watch/" + fileId + "?mediaId=" + c.mediaId
                + (row.isNull("episodeId") ? "" : "&episodeId=" + row.optInt("episodeId"));
        c.image = first(row, "stillUrl", "fanartUrl", "posterUrl");
        String label = string(row, "episodeLabel");
        Matcher m = label == null ? null : EPISODE.matcher(label);
        if (m != null && m.matches()) {
            c.season = Integer.parseInt(m.group(1));
            c.episode = Integer.parseInt(m.group(2));
            c.episodeTitle = m.group(3);
        }
        c.positionMs = (long) (row.optDouble("positionSeconds", 0) * 1000);
        c.durationMs = (long) (row.optDouble("durationSeconds", 0) * 1000);
        try {
            c.lastPlayedMs = Instant.parse(row.optString("lastPlayedAt")).toEpochMilli();
        } catch (DateTimeParseException e) {
            c.lastPlayedMs = 0;
        }
        return c;
    }

    /** A media row (`recently-added`, or a recommendation's `media`); null for what a TV cannot play. */
    @Nullable
    static TvCard media(JSONObject row) {
        TvCard c = video(row.optInt("id"), string(row, "type"), string(row, "title"));
        if (c == null || !row.optBoolean("available", true)) return null;
        c.route = (c.series ? "/series/" : "/movies/") + c.mediaId;
        c.image = first(row, "posterUrl", "fanartUrl");
        c.description = string(row, "overview");
        return c;
    }

    /** The series has a next episode that has not been started. */
    boolean upNext() {
        return episode >= 0 && positionMs == 0;
    }

    @Nullable
    private static TvCard video(int mediaId, @Nullable String type, @Nullable String title) {
        boolean series = "series".equals(type);
        if (mediaId == 0 || title == null || !(series || "movie".equals(type))) return null;
        TvCard c = new TvCard();
        c.mediaId = mediaId;
        c.series = series;
        c.title = title;
        return c;
    }

    /** Android's org.json reads a JSON null as the string "null". */
    @Nullable
    private static String string(JSONObject o, String name) {
        return o.isNull(name) ? null : o.optString(name);
    }

    @Nullable
    private static String first(JSONObject o, String... names) {
        for (String name : names) {
            String v = string(o, name);
            if (v != null && !v.isEmpty()) return v;
        }
        return null;
    }
}
