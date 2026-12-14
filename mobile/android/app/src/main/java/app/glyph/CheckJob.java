package app.glyph;

import android.app.job.JobParameters;
import android.app.job.JobService;
import android.util.Log;

/** Scheduled checks for follow activity and less frequent updates, releases and invites. */
public class CheckJob extends JobService {
    static {
        System.loadLibrary("glyph_android");
    }

    /** JSON array of notices; "[]" when there is nothing new. */
    static synchronized native String nativeCheck(String filesDir, String packageName, boolean activityOnly);

    @Override
    public boolean onStartJob(JobParameters params) {
        Thread t = new Thread(() -> {
            try {
                String json = nativeCheck(getFilesDir().getAbsolutePath(), getPackageName(),
                        params.getJobId() == Notifications.ACTIVITY_JOB_ID);
                Notifications.post(getApplicationContext(), json);
            } catch (Throwable e) {
                Log.w("glyph", "check job failed: " + e);
            }
            jobFinished(params, false);
        }, "glyph-check");
        t.start();
        return true;
    }

    @Override
    public boolean onStopJob(JobParameters params) {
        // Stopped early (network gone): try again later.
        return true;
    }
}
