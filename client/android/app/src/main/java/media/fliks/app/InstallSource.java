package media.fliks.app;

import android.content.Context;
import android.content.pm.InstallSourceInfo;
import android.content.pm.PackageManager;
import android.os.Build;
import java.util.Set;

/** Whether a store or an update manager owns this install and so its updates. */
final class InstallSource {
    private InstallSource() {}

    private static final Set<String> MANAGERS = Set.of(
        "com.android.vending",
        "com.amazon.venezia",
        "com.sec.android.app.samsungapps",
        "com.huawei.appmarket",
        "dev.imranr.obtainium",
        "dev.imranr.obtainium.fdroid",
        "org.fdroid.fdroid",
        "org.fdroid.basic",
        "com.looker.droidify",
        "com.machiav3lli.fdroid"
    );

    static boolean isStoreManaged(String installer, String updateOwner) {
        return updateOwner != null || (installer != null && MANAGERS.contains(installer));
    }

    static boolean isStoreManaged(Context ctx) {
        PackageManager pm = ctx.getPackageManager();
        try {
            if (Build.VERSION.SDK_INT >= 30) {
                InstallSourceInfo info = pm.getInstallSourceInfo(ctx.getPackageName());
                String owner = Build.VERSION.SDK_INT >= 34 ? info.getUpdateOwnerPackageName() : null;
                return isStoreManaged(info.getInstallingPackageName(), owner);
            }
            return isStoreManaged(pm.getInstallerPackageName(ctx.getPackageName()), null);
        } catch (PackageManager.NameNotFoundException e) {
            return false;
        }
    }
}
