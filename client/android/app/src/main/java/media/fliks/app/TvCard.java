package media.fliks.app;

import androidx.annotation.Nullable;

import org.json.JSONObject;

/** One TV home-screen card, read from a server row. */
final class TvCard {
    int mediaId;
    boolean series;
    String title;
    /** The page the card opens, as an app route. */
    String route;
    @Nullable String image;
    @Nullable String description;

    /** A media row (`recently-added`, or a recommendation's `media`); null for what a TV cannot play. */
    @Nullable
    static TvCard media(JSONObject row) {
        int mediaId = row.optInt("id");
        String type = string(row, "type");
        String title = string(row, "title");
        boolean series = "series".equals(type);
        if (mediaId == 0 || title == null || !(series || "movie".equals(type))) return null;
        if (!row.optBoolean("available", true)) return null;
        TvCard c = new TvCard();
        c.mediaId = mediaId;
        c.series = series;
        c.title = title;
        c.route = (series ? "/series/" : "/movies/") + mediaId;
        c.image = first(row, "posterUrl", "fanartUrl");
        c.description = string(row, "overview");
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
