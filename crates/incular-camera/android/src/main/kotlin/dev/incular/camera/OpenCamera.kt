package dev.incular.camera

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.Rect
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureFailure
import android.hardware.camera2.CaptureRequest
import android.hardware.display.DisplayManager
import android.media.ImageReader
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Range
import android.util.Size
import android.view.Display
import android.view.Surface
import java.util.ArrayDeque

/**
 * One camera that the app has open, on the main thread. Android takes it away while the app is not on
 * screen, or for a more important app, so this opens it again when it may.
 */
internal class OpenCamera(
    context: Context,
    private val camera: Long,
    private val id: String,
    private val traits: CameraCharacteristics,
    private val pictures: Surface,
    private val pictureSize: Size,
    frameRate: Int,
) : CameraDevice.StateCallback(), Application.ActivityLifecycleCallbacks, DisplayManager.DisplayListener {
    private val application = context.applicationContext as Application
    private val manager = application.getSystemService(CameraManager::class.java)
    private val displays = application.getSystemService(DisplayManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private var photos = photoReader(Cameras.photoSize(traits, pictureSize))
    private val frameRate = bestFrameRate(frameRate)

    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    private var isOpening = false
    private var isStopped = false

    /** Whether the app has heard that the camera works. From then on, losing it is only a pause. */
    private var hasOpened = false

    /** The app may use a camera while the user sees one of these. */
    private val visible = HashSet<Activity>()
    private var isTorchOn = false
    private var zoom = 1f
    private val awaitedPhotos = ArrayDeque<Long>()

    private val availability = object : CameraManager.AvailabilityCallback() {
        override fun onCameraAvailable(cameraId: String) {
            if (cameraId == id && hasOpened) open()
        }

        // The user went on in this one of two apps that share the screen. Nothing else tells.
        override fun onCameraAccessPrioritiesChanged() {
            if (hasOpened) open()
        }
    }

    init {
        // One that has started but is not drawn yet will still tell that it resumed.
        if (context is Activity && context.window?.peekDecorView()?.isShown == true) visible.add(context)
    }

    private fun photoReader(size: Size): ImageReader {
        val photos = ImageReader.newInstance(size.width, size.height, ImageFormat.JPEG, 2)
        photos.setOnImageAvailableListener({ reader ->
            val jpeg = reader.acquireNextImage()?.use { image ->
                val bytes = image.planes[0].buffer
                ByteArray(bytes.remaining()).also(bytes::get)
            }
            awaitedPhotos.poll()?.let { Cameras.nativePhoto(it, jpeg) }
        }, main)
        return photos
    }

    fun start() {
        application.registerActivityLifecycleCallbacks(this)
        displays.registerDisplayListener(this, main)
        manager.registerAvailabilityCallback(availability, main)
        reportRotation()
        open()
    }

    fun stop() {
        isStopped = true
        application.unregisterActivityLifecycleCallbacks(this)
        displays.unregisterDisplayListener(this)
        manager.unregisterAvailabilityCallback(availability)
        closeDevice()
        photos.close()
        pictures.release()
    }

    private fun fail(reason: Int, message: String) {
        if (!isStopped) {
            stop()
            Cameras.forget(camera)
            Cameras.nativeFailed(camera, reason, message)
        }
    }

    // Rust asked for the permission before.
    @SuppressLint("MissingPermission")
    private fun open() {
        if (isStopped || isOpening || device != null || visible.isEmpty()) return
        try {
            isOpening = true
            manager.openCamera(id, this, main)
        } catch (error: CameraAccessException) {
            isOpening = false
            lost(reasonOf(error), error.message ?: "")
        } catch (error: SecurityException) {
            isOpening = false
            fail(Cameras.REFUSED, error.message ?: "")
        } catch (error: IllegalArgumentException) {
            isOpening = false
            fail(Cameras.UNAVAILABLE, error.message ?: "")
        }
    }

    private fun reasonOf(error: CameraAccessException) = when (error.reason) {
        CameraAccessException.CAMERA_IN_USE, CameraAccessException.MAX_CAMERAS_IN_USE -> Cameras.BUSY
        CameraAccessException.CAMERA_DISABLED -> refusal()
        else -> Cameras.UNAVAILABLE
    }

    /** Android also refuses an app that the user left a while ago, who can change nothing about it. */
    private fun refusal() =
        if (application.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            Cameras.UNAVAILABLE
        } else {
            Cameras.REFUSED
        }

    /** Waits for the camera to come back, if the app has had it before and it is still plugged in. */
    private fun lost(reason: Int, message: String) {
        closeDevice()
        val isThere = try {
            id in manager.cameraIdList
        } catch (_: CameraAccessException) {
            false
        }
        if (!hasOpened || !isThere) fail(reason, message)
    }

    private fun closeDevice() {
        session = null
        device?.close()
        device = null
        while (true) Cameras.nativePhoto(awaitedPhotos.poll() ?: break, null)
    }

    override fun onOpened(opened: CameraDevice) {
        isOpening = false
        if (isStopped || visible.isEmpty()) {
            opened.close()
            return
        }
        device = opened
        configure(opened)
    }

    private fun configure(opened: CameraDevice) {
        try {
            // Its successor needs Android 9.
            @Suppress("DEPRECATION")
            opened.createCaptureSession(listOf(pictures, photos.surface), object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(configured: CameraCaptureSession) {
                    if (device !== opened) return
                    session = configured
                    film()
                    if (!hasOpened) {
                        hasOpened = true
                        Cameras.nativeOpened(camera)
                    }
                }

                override fun onConfigureFailed(configured: CameraCaptureSession) {
                    if (device !== opened) return
                    // Not every phone makes large pictures and its largest photos at the same time.
                    val smaller = Cameras.photoSize(traits, pictureSize, Cameras.area(pictureSize))
                    if (smaller.width >= photos.width) {
                        fail(Cameras.UNAVAILABLE, "the camera refused the sizes")
                        return
                    }
                    photos.close()
                    photos = photoReader(smaller)
                    configure(opened)
                }
            }, main)
        } catch (error: CameraAccessException) {
            lost(reasonOf(error), error.message ?: "")
        } catch (error: IllegalStateException) {
            lost(Cameras.UNAVAILABLE, error.message ?: "")
        }
    }

    override fun onDisconnected(disconnected: CameraDevice) {
        isOpening = false
        disconnected.close()
        if (device == null || device === disconnected) lost(Cameras.BUSY, "another app took the camera")
    }

    override fun onError(failed: CameraDevice, code: Int) {
        isOpening = false
        failed.close()
        val reason = when (code) {
            ERROR_CAMERA_IN_USE, ERROR_MAX_CAMERAS_IN_USE -> Cameras.BUSY
            ERROR_CAMERA_DISABLED -> refusal()
            else -> Cameras.UNAVAILABLE
        }
        lost(reason, "camera error $code")
    }

    /** Runs [work] with the session, which Android may have closed a moment ago. */
    private fun withSession(work: (CameraDevice, CameraCaptureSession) -> Unit): Boolean {
        try {
            work(device ?: return false, session ?: return false)
            return true
        } catch (_: CameraAccessException) {
            return false
        } catch (_: IllegalStateException) {
            return false
        }
    }

    private fun film() {
        withSession { device, session ->
            val request = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
            request.addTarget(pictures)
            setUp(request)
            session.setRepeatingRequest(request.build(), null, main)
        }
    }

    private fun setUp(request: CaptureRequest.Builder) {
        val focuses = traits[CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES] ?: IntArray(0)
        if (CameraMetadata.CONTROL_AF_MODE_CONTINUOUS_PICTURE in focuses) {
            request[CaptureRequest.CONTROL_AF_MODE] = CameraMetadata.CONTROL_AF_MODE_CONTINUOUS_PICTURE
        }
        frameRate?.let { request[CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE] = it }
        if (isTorchOn) request[CaptureRequest.FLASH_MODE] = CameraMetadata.FLASH_MODE_TORCH
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            traits[CameraCharacteristics.CONTROL_ZOOM_RATIO_RANGE] != null
        ) {
            request[CaptureRequest.CONTROL_ZOOM_RATIO] = zoom
        } else if (zoom > 1f) {
            traits[CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE]?.let { full ->
                val x = (full.width() / zoom / 2).toInt()
                val y = (full.height() / zoom / 2).toInt()
                val middle = Rect(-x, -y, x, y)
                middle.offset(full.width() / 2, full.height() / 2)
                request[CaptureRequest.SCALER_CROP_REGION] = middle
            }
        }
    }

    /** The range that reaches [wanted] and may go lowest, which helps in the dark. */
    private fun bestFrameRate(wanted: Int): Range<Int>? {
        val ranges = traits[CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES] ?: return null
        val upper = ranges.map { it.upper }.minByOrNull { kotlin.math.abs(it - wanted) } ?: return null
        return ranges.filter { it.upper == upper }.minByOrNull { it.lower }
    }

    fun setTorch(on: Boolean) {
        isTorchOn = on
        film()
    }

    fun setZoom(factor: Float) {
        zoom = factor
        film()
    }

    fun takePhoto(photo: Long) {
        val isAsked = withSession { device, session ->
            val request = device.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE)
            request.addTarget(photos.surface)
            setUp(request)
            request[CaptureRequest.JPEG_ORIENTATION] = rotation()
            session.capture(request.build(), object : CameraCaptureSession.CaptureCallback() {
                override fun onCaptureFailed(
                    session: CameraCaptureSession,
                    request: CaptureRequest,
                    failure: CaptureFailure,
                ) {
                    // An image without its data may still come, or be lost as below.
                    if (!failure.wasImageCaptured()) lose()
                }

                override fun onCaptureBufferLost(
                    session: CameraCaptureSession,
                    request: CaptureRequest,
                    target: Surface,
                    frameNumber: Long,
                ) = lose()

                private fun lose() {
                    if (awaitedPhotos.remove(photo)) Cameras.nativePhoto(photo, null)
                }
            }, main)
            awaitedPhotos.add(photo)
        }
        if (!isAsked) Cameras.nativePhoto(photo, null)
    }

    /** How far the sensor's pictures have to be turned clockwise for how the app stands on the screen. */
    private fun rotation(): Int {
        val sensor = traits[CameraCharacteristics.SENSOR_ORIENTATION] ?: 0
        val screen = when (displays.getDisplay(Display.DEFAULT_DISPLAY)?.rotation) {
            Surface.ROTATION_90 -> 90
            Surface.ROTATION_180 -> 180
            Surface.ROTATION_270 -> 270
            else -> 0
        }
        return when (traits[CameraCharacteristics.LENS_FACING]) {
            CameraMetadata.LENS_FACING_FRONT -> (sensor + screen) % 360
            CameraMetadata.LENS_FACING_BACK -> (sensor - screen + 360) % 360
            // A webcam stands on its own.
            else -> sensor
        }
    }

    private fun reportRotation() = Cameras.nativeTurned(camera, rotation())

    override fun onDisplayChanged(displayId: Int) {
        if (displayId == Display.DEFAULT_DISPLAY) reportRotation()
    }

    override fun onDisplayAdded(displayId: Int) = Unit

    override fun onDisplayRemoved(displayId: Int) = Unit

    override fun onActivityStarted(activity: Activity) {
        visible.add(activity)
        open()
    }

    // Before Android 10, of two apps that share the screen only the one in use may have the camera.
    override fun onActivityResumed(activity: Activity) = onActivityStarted(activity)

    // The app's next activity starts before the last one stops.
    override fun onActivityStopped(activity: Activity) {
        visible.remove(activity)
        // Its successor starts right after it.
        if (visible.isEmpty() && !activity.isChangingConfigurations) closeDevice()
    }

    override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit

    override fun onActivityDestroyed(activity: Activity) = Unit
}
