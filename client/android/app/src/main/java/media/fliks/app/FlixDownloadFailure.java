package media.fliks.app;

import java.nio.charset.StandardCharsets;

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
}
