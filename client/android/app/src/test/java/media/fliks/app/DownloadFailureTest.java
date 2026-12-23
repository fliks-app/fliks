package media.fliks.app;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertThrows;

import java.io.IOException;
import java.nio.charset.StandardCharsets;

import androidx.media3.exoplayer.offline.Downloader;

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

    @Test
    public void endsATransferOnATerminalErrorOnly() {
        IOException full = new IOException("full");
        Downloader failing = new Downloader() {
            @Override
            public void download(ProgressListener progress) throws IOException {
                throw full;
            }

            @Override
            public void cancel() {}

            @Override
            public void remove() {}
        };
        IllegalStateException ended = assertThrows(
            IllegalStateException.class, () -> FlixDownloadFailure.endingOn(failing, e -> true).download(null)
        );
        assertSame(full, ended.getCause());
        assertSame(full, assertThrows(IOException.class, () -> FlixDownloadFailure.endingOn(failing, e -> false).download(null)));
    }
}

