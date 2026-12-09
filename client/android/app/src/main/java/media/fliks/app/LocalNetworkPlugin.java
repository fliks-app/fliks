package media.fliks.app;

import android.Manifest;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;

import androidx.core.content.ContextCompat;

import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;
import com.getcapacitor.annotation.Permission;
import com.getcapacitor.annotation.PermissionCallback;

import java.net.Inet6Address;
import java.net.InetAddress;

/** Android 17 local network permission: the server, downloads and Cast discovery are very often on the LAN. */
@CapacitorPlugin(
    name = "LocalNetwork",
    permissions = @Permission(strings = {Manifest.permission.ACCESS_LOCAL_NETWORK}, alias = "localNetwork")
)
public class LocalNetworkPlugin extends Plugin {
    private static final int ENFORCED_FROM = 37;

    /** Before Android 17 the INTERNET permission already covers the LAN. */
    static boolean granted(Context context) {
        return Build.VERSION.SDK_INT < ENFORCED_FROM
            || ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED;
    }

    /** Android blocks by destination address: true when `host` resolves to a LAN one. */
    @PluginMethod
    public void needsPermission(PluginCall call) {
        String host = call.getString("host");
        if (Build.VERSION.SDK_INT < ENFORCED_FROM || host == null) {
            reply(call, "needed", false);
            return;
        }
        new Thread(() -> {
            boolean lan = false;
            try {
                for (InetAddress a : InetAddress.getAllByName(host)) {
                    byte[] b = a.getAddress();
                    if (a.isSiteLocalAddress() || a.isLinkLocalAddress() || (a instanceof Inet6Address && (b[0] & 0xfe) == 0xfc)) lan = true;
                }
            } catch (Exception ignored) {
            }
            reply(call, "needed", lan);
        }).start();
    }

    /** Asks whenever it is not held: the cached Capacitor state records a dismissed dialog as denied. */
    @PluginMethod
    public void requestPermission(PluginCall call) {
        if (granted(getContext())) reply(call, "granted", true);
        else requestPermissionForAlias("localNetwork", call, "permissionAnswered");
    }

    @PermissionCallback
    private void permissionAnswered(PluginCall call) {
        reply(call, "granted", granted(getContext()));
    }

    private void reply(PluginCall call, String key, boolean value) {
        JSObject r = new JSObject();
        r.put(key, value);
        call.resolve(r);
    }

    @PluginMethod
    public void openSettings(PluginCall call) {
        getActivity().startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", getContext().getPackageName(), null)));
        call.resolve();
    }
}
