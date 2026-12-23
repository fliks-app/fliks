package media.fliks.app;

import androidx.media3.exoplayer.offline.Downloader;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.function.Predicate;

/** What an HTTP answer says about a download, as the client's failure codes. */
final class FlixDownloadFailure {
    /** `network` is a wait: the server is full, relocating or restarting. */
    static String ofStatus(int status, byte[] body) {
        if (status == 429 || status == 502 || status == 503 || status == 504) return "network";
        if (status == 401 || status == 403) return "refused";
        // A restarted server dropped the session the URL names: the client starts over on a new one.
        if (status == 410 && contains(body, "session_expired")) return "session_lost";
        if (status == 404 || status == 410) return "file_gone";
        return status == 409 && contains(body, "download_quota_reached") ? "quota" : "unknown";
    }

    static boolean contains(byte[] body, String code) {
        return new String(body, StandardCharsets.UTF_8).contains(code);
    }

    /** A downloader whose `terminal` errors leave as a non-IOException, which the manager does not retry. */
    static Downloader endingOn(Downloader downloader, Predicate<IOException> terminal) {
        return new Downloader() {
            @Override
            public void download(ProgressListener progress) throws IOException, InterruptedException {
                try {
                    downloader.download(progress);
                } catch (IOException e) {
                    if (!terminal.test(e)) throw e;
                    throw new IllegalStateException(e);
                }
            }

            @Override
            public void cancel() {
                downloader.cancel();
            }

            @Override
            public void remove() {
                downloader.remove();
            }
        };
    }
}

