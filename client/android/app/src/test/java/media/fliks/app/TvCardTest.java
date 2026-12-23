package media.fliks.app;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

public class TvCardTest {
    private static JSONObject episode() throws JSONException {
        return new JSONObject("{\"mediaId\":7,\"mediaType\":\"series\",\"mediaTitle\":\"Show\",\"mediaFileId\":12,"
                + "\"episodeId\":30,\"episodeLabel\":\"S02E05 - Title\",\"positionSeconds\":0,\"durationSeconds\":0,"
                + "\"lastPlayedAt\":\"2026-01-02T03:04:05.678Z\",\"stillUrl\":null,\"fanartUrl\":\"/api/f.jpg\"}");
    }

    @Test
    public void nextEpisodeOpensItsPlayback() throws JSONException {
        TvCard c = TvCard.resume(episode());
        assertEquals("/watch/12?mediaId=7&episodeId=30", c.route);
        assertEquals(2, c.season);
        assertEquals(5, c.episode);
        assertEquals("Title", c.episodeTitle);
        assertEquals("/api/f.jpg", c.image);
        assertEquals(1767323045678L, c.lastPlayedMs);
        assertTrue(c.upNext());
    }

    @Test
    public void skipsWhatATvCannotPlay() throws JSONException {
        assertNull(TvCard.resume(episode().put("mediaType", "book")));
        assertNull(TvCard.media(new JSONObject("{\"id\":1,\"type\":\"movie\",\"title\":\"M\",\"available\":false}")));
        assertEquals("/movies/1", TvCard.media(new JSONObject("{\"id\":1,\"type\":\"movie\",\"title\":\"M\"}")).route);
    }
}
