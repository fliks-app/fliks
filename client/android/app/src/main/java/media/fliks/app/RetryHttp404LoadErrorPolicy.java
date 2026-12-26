package media.fliks.app;

import androidx.annotation.OptIn;
import androidx.media3.common.C;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.datasource.HttpDataSource;
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy;
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy;

/** Media3 treats 403/404/410/416/500/503 as final, but a live transcode 404s until the segment
 *  is written, so those are retried with backoff. */
@OptIn(markerClass = UnstableApi.class)
public class RetryHttp404LoadErrorPolicy extends DefaultLoadErrorHandlingPolicy {

    private final java.util.Set<String> sidecarPaths;

    /** `sidecarPaths`: paths of the sideloaded subtitle files, static, so a failed load is final. */
    public RetryHttp404LoadErrorPolicy(java.util.Set<String> sidecarPaths) {
        // Lift the retry count from the default 3 — the policy below
        // only matters if Media3 is willing to call us back this many
        // times. 8 with exponential backoff gives roughly 15 s of
        // tolerance before propagating the error.
        super(/* minimumLoadableRetryCount= */ 8);
        this.sidecarPaths = sidecarPaths;
    }

    @Override
    public long getRetryDelayMsFor(LoadErrorHandlingPolicy.LoadErrorInfo info) {
        // A retrying sidecar holds the merged period's load position: the video stops loading behind it.
        if (sidecarPaths.contains(info.loadEventInfo.dataSpec.uri.getPath())) return C.TIME_UNSET;
        if (info.exception instanceof HttpDataSource.InvalidResponseCodeException) {
            int code =
                ((HttpDataSource.InvalidResponseCodeException) info.exception).responseCode;
            if (limitRefusalCode(((HttpDataSource.InvalidResponseCodeException) info.exception).responseBody) != null) {
                return C.TIME_UNSET;
            }
            if (code == 403
                || code == 404
                || code == 410
                || code == 416
                || code == 500
                || code == 503) {
                // Exponential backoff: 1s, 2s, 4s, 8s, …, capped at the
                // policy's blacklist window so we don't keep retrying
                // a permanently-dead URL forever.
                long delay = 1000L * (1L << Math.min(info.errorCount - 1, 4));
                return Math.min(delay, DEFAULT_TRACK_EXCLUSION_MS);
            }
        }
        return super.getRetryDelayMsFor(info);
    }

    /** The account-limit code a 403 body carries, else null: such a refusal is final and retrying cannot lift it. */
    @androidx.annotation.Nullable
    static String limitRefusalCode(byte[] body) {
        try {
            String code = new org.json.JSONObject(new String(body, java.nio.charset.StandardCharsets.UTF_8)).optString("code");
            return "above_caps".equals(code) || "transcode_at_capacity".equals(code) ? code : null;
        } catch (Exception e) {
            return null;
        }
    }
}
