package media.fliks.app;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

public class TvCardTest {
    private static TvCard card(String json) throws JSONException {
        return TvCard.media(new JSONObject(json));
    }

    @Test
    public void opensTheDetailPage() throws JSONException {
        assertEquals("/movies/1", card("{\"id\":1,\"type\":\"movie\",\"title\":\"M\"}").route);
        TvCard show = card("{\"id\":2,\"type\":\"series\",\"title\":\"S\",\"posterUrl\":null,\"fanartUrl\":\"/f.jpg\"}");
        assertEquals("/series/2", show.route);
        assertEquals("/f.jpg", show.image);
    }

    @Test
    public void skipsWhatATvCannotPlay() throws JSONException {
        assertNull(card("{\"id\":1,\"type\":\"book\",\"title\":\"B\"}"));
        assertNull(card("{\"id\":1,\"type\":\"movie\",\"title\":\"M\",\"available\":false}"));
    }
}
