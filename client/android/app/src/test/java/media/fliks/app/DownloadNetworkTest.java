package media.fliks.app;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class DownloadNetworkTest {
    @Test
    public void holdsWithoutANetworkOrTheWifiAskedFor() {
        assertEquals(FlixDownloadNetwork.HELD_FOR_NETWORK, FlixDownloadNetwork.holdReason(false, false, false));
        assertEquals(FlixDownloadNetwork.HELD_FOR_WIFI, FlixDownloadNetwork.holdReason(true, true, true));
        assertEquals(0, FlixDownloadNetwork.holdReason(true, false, true));
        assertEquals(0, FlixDownloadNetwork.holdReason(true, true, false));
    }
}
