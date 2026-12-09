package media.fliks.app;

import android.Manifest;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;

import com.getcapacitor.JSObject;
import com.getcapacitor.PermissionState;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;
import com.getcapacitor.annotation.Permission;
import com.getcapacitor.annotation.PermissionCallback;

/** Android 17 local network permission: the server, downloads and Cast discovery are very often on the LAN. */
@CapacitorPlugin(
    name = "LocalNetwork",
    permissions = @Permission(strings = {Manifest.permission.ACCESS_LOCAL_NETWORK}, alias = "localNetwork")
)
public class LocalNetworkPlugin extends Plugin {
    private static final int ENFORCED_FROM = 37;

    /** Before Android 17 the INTERNET permission already covers the LAN. */
    private String permission() {
        if (Build.VERSION.SDK_INT < ENFORCED_FROM) return "granted";
        PermissionState state = getPermissionState("localNetwork");
        if (state == PermissionState.GRANTED) return "granted";
        return state == PermissionState.PROMPT || state == PermissionState.PROMPT_WITH_RATIONALE ? "prompt" : "denied";
    }

    @PluginMethod
    public void status(PluginCall call) {
        answer(call);
    }

    @PluginMethod
    public void requestPermission(PluginCall call) {
        if ("prompt".equals(permission())) requestPermissionForAlias("localNetwork", call, "permissionAnswered");
        else answer(call);
    }

    @PermissionCallback
    private void permissionAnswered(PluginCall call) {
        answer(call);
    }

    private void answer(PluginCall call) {
        JSObject r = new JSObject();
        r.put("permission", permission());
        call.resolve(r);
    }

    @PluginMethod
    public void openSettings(PluginCall call) {
        getActivity().startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", getContext().getPackageName(), null)));
        call.resolve();
    }
}
