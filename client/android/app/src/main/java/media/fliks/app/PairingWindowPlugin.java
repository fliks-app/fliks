package media.fliks.app;

import android.annotation.SuppressLint;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothManager;

import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

/** Android opens the pairing window over the app only in the minute after a classic discovery; else it is a notification. */
@CapacitorPlugin(name = "PairingWindow")
public class PairingWindowPlugin extends Plugin {

    @SuppressLint("MissingPermission") // Asked by the scan that comes before.
    @PluginMethod()
    public void allow(PluginCall call) {
        BluetoothAdapter adapter = getContext().getSystemService(BluetoothManager.class).getAdapter();
        if (adapter != null && adapter.startDiscovery()) adapter.cancelDiscovery();
        call.resolve();
    }
}
