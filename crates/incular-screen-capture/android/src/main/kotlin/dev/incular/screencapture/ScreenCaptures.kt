package dev.incular.screencapture

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.view.Surface

/** The Android half of `incular-screen-capture`; its Rust half calls this on the main thread. */
@Suppress("unused")
object ScreenCaptures {
    /** What the user allowed, until the service may use it. */
    private class Consent(val capture: Long, val result: Int, val data: Intent)

    private var consent: Consent? = null
    private var running: RunningCapture? = null

    /** The surface for pictures of this size, in place of an earlier one. Null if there is none. */
    @JvmStatic
    external fun nativeSurface(capture: Long, width: Int, height: Int): Surface?

    /** The first picture is on its way. */
    @JvmStatic
    external fun nativeStarted(capture: Long)

    /** The capture did not start. */
    @JvmStatic
    external fun nativeFailed(capture: Long, message: String)

    /** The user or Android ended the capture. */
    @JvmStatic
    external fun nativeStopped(capture: Long)

    internal fun projections(context: Context) = context.getSystemService(MediaProjectionManager::class.java)

    /** Whether the manifest has what this needs. `cargo incular` puts it there. */
    @JvmStatic
    fun isDeclared(context: Context): Boolean {
        val packages = context.packageManager
        fun isGranted(permission: String) =
            packages.checkPermission(permission, context.packageName) == PackageManager.PERMISSION_GRANTED
        try {
            // Its successor needs Android 13.
            @Suppress("DEPRECATION")
            packages.getServiceInfo(ComponentName(context, CaptureService::class.java), 0)
        } catch (_: PackageManager.NameNotFoundException) {
            return false
        }
        return (Build.VERSION.SDK_INT < Build.VERSION_CODES.P ||
            isGranted("android.permission.FOREGROUND_SERVICE")) &&
            (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE ||
                isGranted("android.permission.FOREGROUND_SERVICE_MEDIA_PROJECTION"))
    }

    /** Opens the dialog in which the user chooses what to capture. */
    @JvmStatic
    fun consentIntent(context: Context): Intent = projections(context).createScreenCaptureIntent()

    /** Captures what the user allowed in the dialog, until [stop]. */
    @JvmStatic
    fun start(context: Context, capture: Long, result: Int, data: Intent) {
        // Android allows it only while such a service runs, and that takes a moment to start.
        consent = Consent(capture, result, data)
        try {
            context.startForegroundService(Intent(context, CaptureService::class.java))
        } catch (error: RuntimeException) {
            consent = null
            throw error
        }
    }

    /** The service runs. */
    internal fun begin(service: CaptureService) {
        val allowed = consent
        consent = null
        if (allowed == null) {
            // Android started it by itself.
            if (running == null) service.stopSelf()
            return
        }
        val capture = RunningCapture(service, allowed.capture)
        running = capture
        try {
            capture.start(allowed.result, allowed.data)
        } catch (error: RuntimeException) {
            fail(error)
            return
        }
        nativeStarted(allowed.capture)
    }

    /** The service cannot run, or the capture did not start. */
    internal fun fail(error: RuntimeException) {
        val capture = running?.capture ?: consent?.capture
        consent = null
        end()
        capture?.let { nativeFailed(it, error.toString()) }
    }

    @JvmStatic
    fun stop(capture: Long) {
        if (running?.capture == capture) end()
    }

    /** The user or Android ended it. */
    internal fun stopped() {
        val capture = running?.capture ?: return
        end()
        nativeStopped(capture)
    }

    private fun end() {
        val capture = running ?: return
        running = null
        capture.stop()
    }
}
