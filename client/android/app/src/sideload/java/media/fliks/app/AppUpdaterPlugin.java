package media.fliks.app;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.os.Build;

import androidx.core.content.ContextCompat;
import androidx.core.content.IntentCompat;

import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/** Downloads a release APK and installs it through a PackageInstaller session; the JS side finds the release. */
@CapacitorPlugin(name = "AppUpdater")
public class AppUpdaterPlugin extends Plugin {

    /** Set once the platform has refused a silent session, so the next install asks for the confirmation. */
    private static volatile boolean silentRefused;

    private File apk() {
        return new File(getContext().getCacheDir(), "fliks-update.apk");
    }

    @PluginMethod()
    public void getCapability(PluginCall call) {
        call.resolve(new JSObject().put("selfUpdate", !InstallSource.isStoreManaged(getContext())));
    }

    @PluginMethod()
    public void download(PluginCall call) {
        String url = call.getString("url", "");
        new Thread(() -> {
            try {
                if (!url.startsWith("https://")) throw new IOException("Not an https URL");
                HttpDownload.toFile(url, apk(), (bytes, total) ->
                    notifyListeners("progress", new JSObject().put("bytes", bytes).put("total", total)));
                call.resolve();
            } catch (Exception e) {
                call.reject("Could not download the update: " + e.getMessage(), e);
            }
        }).start();
    }

    @PluginMethod()
    public void fetchText(PluginCall call) {
        String url = call.getString("url", "");
        new Thread(() -> {
            File file = new File(getContext().getCacheDir(), "fliks-update-notes.md");
            try {
                if (!url.startsWith("https://")) throw new IOException("Not an https URL");
                HttpDownload.toFile(url, file, null);
                try (InputStream in = new FileInputStream(file)) {
                    ByteArrayOutputStream out = new ByteArrayOutputStream();
                    byte[] buf = new byte[16 * 1024];
                    for (int n; (n = in.read(buf)) > 0; ) out.write(buf, 0, n);
                    call.resolve(new JSObject().put("text", out.toString("UTF-8")));
                }
            } catch (Exception e) {
                call.reject("Could not read " + url + ": " + e.getMessage(), e);
            } finally {
                file.delete();
            }
        }).start();
    }

    /** Resolves once the installer is done: `cancelled` when the user dismissed it, rejects on a failed install. */
    @PluginMethod()
    public void install(PluginCall call) {
        commit(call, Build.VERSION.SDK_INT >= 31 && !silentRefused);
    }

    /** `silent` asks Android to skip the confirmation, which it grants only to the installer of record of the app. */
    private void commit(PluginCall call, boolean silent) {
        Context ctx = getContext();
        new Thread(() -> {
            PackageInstaller installer = ctx.getPackageManager().getPackageInstaller();
            int id = -1;
            BroadcastReceiver receiver = null;
            try {
                PackageInfo info = ctx.getPackageManager().getPackageArchiveInfo(apk().getPath(), 0);
                if (info == null || !ctx.getPackageName().equals(info.packageName)) {
                    call.reject("The downloaded file is not a Fliks update");
                    return;
                }
                PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
                if (Build.VERSION.SDK_INT >= 31) {
                    params.setRequireUserAction(silent
                        ? PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED
                        : PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
                }
                id = installer.createSession(params);
                String action = ctx.getPackageName() + ".INSTALL_STATUS";
                receiver = statusReceiver(ctx, id, call, silent);
                ContextCompat.registerReceiver(ctx, receiver, new IntentFilter(action), ContextCompat.RECEIVER_NOT_EXPORTED);
                try (PackageInstaller.Session session = installer.openSession(id)) {
                    copyInto(session);
                    // The installer fills in the status extras, so the intent must be mutable.
                    int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
                    session.commit(PendingIntent.getBroadcast(ctx, id, new Intent(action).setPackage(ctx.getPackageName()), flags).getIntentSender());
                }
            } catch (Exception e) {
                if (receiver != null) ctx.unregisterReceiver(receiver);
                if (id != -1) installer.abandonSession(id);
                call.reject("Could not start the installer: " + e.getMessage(), e);
            }
        }).start();
    }

    private void copyInto(PackageInstaller.Session session) throws IOException {
        try (InputStream in = new FileInputStream(apk()); OutputStream out = session.openWrite("base.apk", 0, apk().length())) {
            byte[] buf = new byte[64 * 1024];
            for (int n; (n = in.read(buf)) > 0; ) out.write(buf, 0, n);
            session.fsync(out);
        }
    }

    private BroadcastReceiver statusReceiver(Context ctx, int sessionId, PluginCall call, boolean silent) {
        return new BroadcastReceiver() {
            private boolean confirmationShown;

            @Override
            public void onReceive(Context c, Intent intent) {
                if (intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != sessionId) return;
                int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
                if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                    confirmationShown = true;
                    Intent confirm = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent.class);
                    if (confirm != null) ctx.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                    return;
                }
                ctx.unregisterReceiver(this);
                if (status == PackageInstaller.STATUS_SUCCESS) {
                    call.resolve();
                } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED && silent && !confirmationShown) {
                    // Some builds end a silent session instead of asking: ask them for the confirmation.
                    silentRefused = true;
                    commit(call, false);
                } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED) {
                    call.resolve(new JSObject().put("cancelled", true));
                } else {
                    call.reject(intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
                }
            }
        };
    }
}
