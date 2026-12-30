package dev.incular.screencapture

import android.content.Intent
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.DisplayMetrics
import android.view.Display
import android.view.Surface

/** A capture that draws to a surface of the Rust half, on the main thread. */
internal class RunningCapture(private val service: CaptureService, val capture: Long) :
    MediaProjection.Callback(), DisplayManager.DisplayListener {
    private val main = Handler(Looper.getMainLooper())
    private val displays = service.getSystemService(DisplayManager::class.java)
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var surface: Surface? = null
    private var width = 0
    private var height = 0

    fun start(result: Int, data: Intent) {
        val projection = checkNotNull(ScreenCaptures.projections(service).getMediaProjection(result, data)) {
            "Android gave no media projection"
        }
        this.projection = projection
        // Before the display: Android 14 insists on it.
        projection.registerCallback(this, main)
        val screen = screen()
        width = screen.widthPixels
        height = screen.heightPixels
        val surface = checkNotNull(ScreenCaptures.nativeSurface(capture, width, height)) {
            "there is no surface of $width by $height"
        }
        this.surface = surface
        display = checkNotNull(projection.createVirtualDisplay(
            "incular-screen-capture",
            width,
            height,
            screen.densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            surface,
            null,
            main,
        )) { "Android made no virtual display" }
        // Later versions tell the size of what they capture, which may be one app.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            displays.registerDisplayListener(this, main)
        }
    }

    fun stop() {
        displays.unregisterDisplayListener(this)
        display?.release()
        display = null
        projection?.let {
            it.unregisterCallback(this)
            it.stop()
        }
        projection = null
        surface?.release()
        surface = null
        service.end()
    }

    /** The size of the device's screen, the way it is turned now. */
    private fun screen(): DisplayMetrics {
        val metrics = DisplayMetrics()
        // Its successor needs a window.
        @Suppress("DEPRECATION")
        displays.getDisplay(Display.DEFAULT_DISPLAY).getRealMetrics(metrics)
        return metrics
    }

    private fun resize(newWidth: Int, newHeight: Int) {
        val display = display ?: return
        if (newWidth <= 0 || newHeight <= 0 || (newWidth == width && newHeight == height)) return
        // Without a new one, the old surface goes on, with bars at its sides.
        val replaced = ScreenCaptures.nativeSurface(capture, newWidth, newHeight) ?: return
        width = newWidth
        height = newHeight
        // Nothing is drawn in between, so no picture has the wrong size.
        display.surface = null
        display.resize(newWidth, newHeight, screen().densityDpi)
        display.surface = replaced
        surface?.release()
        surface = replaced
    }

    override fun onStop() = ScreenCaptures.stopped()

    override fun onCapturedContentResize(width: Int, height: Int) = resize(width, height)

    override fun onDisplayChanged(id: Int) {
        if (id == Display.DEFAULT_DISPLAY) {
            val screen = screen()
            resize(screen.widthPixels, screen.heightPixels)
        }
    }

    override fun onDisplayAdded(id: Int) = Unit

    override fun onDisplayRemoved(id: Int) = Unit
}
