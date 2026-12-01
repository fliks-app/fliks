package media.fliks.app;

import com.getcapacitor.Plugin;
import java.util.List;

/** The sideload APK, attached to the GitHub release, updates itself from it. */
final class SelfUpdate {
    private SelfUpdate() {}

    static final List<Class<? extends Plugin>> PLUGINS = List.of(AppUpdaterPlugin.class);
}
