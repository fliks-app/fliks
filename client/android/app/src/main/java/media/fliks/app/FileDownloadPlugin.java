package media.fliks.app;

import android.net.Uri;

import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

import java.io.File;
import java.io.IOException;

/** Downloads a URL to a file URI inside the app's storage; no permission involved. */
@CapacitorPlugin(name = "FileDownload")
public class FileDownloadPlugin extends Plugin {

    @PluginMethod()
    public void download(PluginCall call) {
        String url = call.getString("url", "");
        String path = call.getString("path", "");
        new Thread(() -> {
            try {
                File target = new File(Uri.parse(path).getPath()).getCanonicalFile();
                if (!target.getPath().startsWith(getContext().getDataDir().getCanonicalPath() + File.separator)) {
                    throw new IOException("Outside the app storage");
                }
                HttpDownload.toFile(url, target, (bytes, total) ->
                    notifyListeners("progress", new JSObject().put("url", url).put("bytes", bytes).put("total", total)));
                call.resolve();
            } catch (Exception e) {
                call.reject("Could not download the file: " + e.getMessage(), e);
            }
        }).start();
    }
}
