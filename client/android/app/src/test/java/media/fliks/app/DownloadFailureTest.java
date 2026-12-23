package media.fliks.app;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;

import org.junit.Test;

public class DownloadFailureTest {
    private static String of(int status, String body) {
        return FlixDownloadFailure.ofStatus(status, body.getBytes(StandardCharsets.UTF_8));
    }

    @Test
    public void aFullOrRestartingServerIsAWait() {
        for (int status : new int[] {429, 502, 503, 504}) assertEquals("network", of(status, ""));
        assertEquals("refused", of(403, ""));
        assertEquals("file_gone", of(410, ""));
        assertEquals("session_lost", of(410, "{\"code\":\"session_expired\"}"));
        assertEquals("quota", of(409, "{\"code\":\"download_quota_reached\"}"));
        assertEquals("unknown", of(500, ""));
    }
}
