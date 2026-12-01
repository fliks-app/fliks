package media.fliks.app;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/** Plain HTTP download to a file. */
final class HttpDownload {
    private HttpDownload() {}

    interface Progress {
        /** `total` is -1 when the server sends no length. */
        void on(long bytes, long total);
    }

    /** Streams `url` to `target`; a download that fails after writing starts deletes the partial file. */
    static void toFile(String url, File target, Progress progress) throws IOException {
        if (!url.startsWith("http://") && !url.startsWith("https://")) throw new IOException("Not an http(s) URL");
        File dir = target.getParentFile();
        if (dir != null && !dir.isDirectory() && !dir.mkdirs() && !dir.isDirectory()) throw new IOException("Could not create " + dir);
        HttpURLConnection conn = (HttpURLConnection) new URL(url).openConnection();
        boolean wrote = false;
        boolean done = false;
        try {
            conn.setConnectTimeout(15_000);
            conn.setReadTimeout(30_000);
            int status = conn.getResponseCode();
            if (status / 100 != 2) throw new IOException("HTTP " + status);
            long total = conn.getContentLengthLong();
            long bytes = 0;
            int pct = -1;
            try (InputStream in = conn.getInputStream(); OutputStream out = new FileOutputStream(target)) {
                wrote = true;
                byte[] buf = new byte[64 * 1024];
                for (int n; (n = in.read(buf)) > 0; ) {
                    out.write(buf, 0, n);
                    bytes += n;
                    int now = total > 0 ? (int) (100 * bytes / total) : -1;
                    if (progress != null && now != pct) {
                        pct = now;
                        progress.on(bytes, total);
                    }
                }
            }
            if (total > 0 && bytes != total) throw new IOException("Truncated download");
            done = true;
        } finally {
            if (wrote && !done) target.delete();
            conn.disconnect();
        }
    }
}
