package media.fliks.app;

import android.Manifest;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;

import androidx.core.app.ActivityCompat;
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

    /** 100.64.0.0/10 is in AOSP's IPV4_LOCAL_PREFIXES (NetworkStackConstants), so Tailscale addresses count. */
    private static boolean isCgnat(InetAddress a) {
        byte[] b = a.getAddress();
        return b.length == 4 && b[0] == 100 && (b[1] & 0xc0) == 0x40;
    }

    /** Android blocks by destination address: true when `host` resolves to a LAN one. */
    @PluginMethod
    public void needsPermission(PluginCall call) {
        String host = call.getString("host");
        if (Build.VERSION.SDK_INT < ENFORCED_FROM || host == null || granted(getContext())) {
            reply(call, "needed", false);
            return;
        }
        new Thread(() -> {
            boolean lan = false;
            try {
                for (InetAddress a : InetAddress.getAllByName(host)) {
                    byte[] b = a.getAddress();
                    if (a.isSiteLocalAddress() || a.isLinkLocalAddress() || isCgnat(a) || (a instanceof Inet6Address && (b[0] & 0xfe) == 0xfc)) lan = true;
                }
            } catch (Exception ignored) {
            }
            reply(call, "needed", lan);
        }).start();
    }

    @PluginMethod
    public void checkPermission(PluginCall call) {
        call.resolve(state());
    }

    private SharedPreferences prefs() {
        return getContext().getSharedPreferences("fliks_local_network", Context.MODE_PRIVATE);
    }

    /** `blocked` needs a recorded refusal: a dismissed first dialog also leaves no rationale to show. */
    private JSObject state() {
        boolean granted = granted(getContext());
        boolean rationale = getActivity() != null
            && ActivityCompat.shouldShowRequestPermissionRationale(getActivity(), Manifest.permission.ACCESS_LOCAL_NETWORK);
        if (granted) prefs().edit().remove("deniedOnce").apply();
        else if (rationale) prefs().edit().putBoolean("deniedOnce", true).apply();
        JSObject r = new JSObject();
        r.put("granted", granted);
        r.put("blocked", !granted && !rationale && prefs().getBoolean("deniedOnce", false));
        return r;
    }

    /** Asks whenever it is not held: the cached Capacitor state records a dismissed dialog as denied. */
    @PluginMethod
    public void requestPermission(PluginCall call) {
        if (granted(getContext())) reply(call, "granted", true);
        else requestPermissionForAlias("localNetwork", call, "permissionAnswered");
    }

    @PermissionCallback
    private void permissionAnswered(PluginCall call) {
        call.resolve(state());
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
