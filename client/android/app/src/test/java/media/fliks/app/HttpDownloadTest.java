package media.fliks.app;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;

import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;

public class HttpDownloadTest {
    private static final int SIZE = 200_000;
    private ServerSocket server;
    private File dir;

    @Before
    public void start() throws IOException {
        server = new ServerSocket(0);
        Thread t = new Thread(() -> {
            try {
                while (true) answer(server.accept());
            } catch (IOException closed) {
                // the test is over
            }
        });
        t.setDaemon(true);
        t.start();
        dir = Files.createTempDirectory("dl").toFile();
    }

    /** `/ok` serves SIZE bytes, `/short` announces SIZE and sends half, anything else is a 404. */
    private static void answer(Socket s) throws IOException {
        try (s) {
            BufferedReader in = new BufferedReader(new InputStreamReader(s.getInputStream(), StandardCharsets.US_ASCII));
            String path = in.readLine().split(" ")[1];
            while (!in.readLine().isEmpty()) { /* skip the headers */ }
            OutputStream out = s.getOutputStream();
            boolean ok = path.equals("/ok") || path.equals("/short");
            out.write(((ok ? "HTTP/1.1 200 OK" : "HTTP/1.1 404 Not Found") + "\r\nContent-Length: " + (ok ? SIZE : 0)
                + "\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
            if (ok) out.write(new byte[path.equals("/ok") ? SIZE : SIZE / 2]);
            out.flush();
        }
    }

    @After
    public void stop() throws IOException {
        server.close();
        File[] left = new File(dir, "a").listFiles();
        if (left != null) for (File f : left) f.delete();
        new File(dir, "a").delete();
        dir.delete();
    }

    private String url(String path) {
        return "http://127.0.0.1:" + server.getLocalPort() + path;
    }

    @Test
    public void writesIntoMissingFoldersAndReportsProgress() throws IOException {
        File target = new File(dir, "a/f.bin");
        List<long[]> seen = new ArrayList<>();
        HttpDownload.toFile(url("/ok"), target, (bytes, total) -> seen.add(new long[] {bytes, total}));
        assertEquals(SIZE, target.length());
        assertEquals(SIZE, seen.get(seen.size() - 1)[0]);
        assertEquals(SIZE, seen.get(seen.size() - 1)[1]);
    }

    @Test
    public void aFailedStatusLeavesNothingBehind() {
        File target = new File(dir, "a/f.bin");
        assertThrows(IOException.class, () -> HttpDownload.toFile(url("/missing"), target, null));
        assertFalse(target.exists());
    }

    @Test
    public void aCutShortBodyLeavesNothingBehind() {
        File target = new File(dir, "a/f.bin");
        assertThrows(IOException.class, () -> HttpDownload.toFile(url("/short"), target, null));
        assertFalse(target.exists());
    }

    @Test
    public void refusesANonHttpUrl() {
        assertThrows(IOException.class, () -> HttpDownload.toFile("file:///etc/passwd", new File(dir, "x"), null));
    }
}
