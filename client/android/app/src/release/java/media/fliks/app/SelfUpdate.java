package media.fliks.app;

import com.getcapacitor.Plugin;
import java.util.List;

/** Only the sideload APK carries the self-updater; store and debug builds have none. */
final class SelfUpdate {
    private SelfUpdate() {}

    static final List<Class<? extends Plugin>> PLUGINS = List.of();
}
