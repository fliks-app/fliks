package media.fliks.app;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class InstallSourceTest {
    @Test
    public void storesAndManagersOwnTheirInstalls() {
        assertTrue(InstallSource.isStoreManaged("com.android.vending", null));
        assertTrue(InstallSource.isStoreManaged("com.amazon.venezia", null));
        assertTrue(InstallSource.isStoreManaged("dev.imranr.obtainium", null));
    }

    @Test
    public void anUpdateOwnerWins() {
        assertTrue(InstallSource.isStoreManaged(null, "com.example.store"));
    }

    @Test
    public void sideloadedInstallsAreNot() {
        assertFalse(InstallSource.isStoreManaged(null, null));
        assertFalse(InstallSource.isStoreManaged("com.google.android.packageinstaller", null));
        assertFalse(InstallSource.isStoreManaged("com.android.chrome", null));
    }
}
