package dev.incular.camera

import android.content.Context
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.os.Build
import android.util.Size
import android.view.Surface
import kotlin.math.abs
import kotlin.math.max

/** The Android half of `incular-camera`; its Rust half calls this on the main thread. */
@Suppress("unused")
object Cameras {
    // What [describe] answers, in this order, as in `android.rs`.
    private const val FACING = 0
    private const val TORCH = 1
    private const val LEAST_ZOOM = 2
    private const val MOST_ZOOM = 3
    private const val WIDTH = 4
    private const val HEIGHT = 5

    // What [nativeFailed] tells, as in `android.rs`.
    internal const val UNAVAILABLE = 0
    internal const val BUSY = 1
    internal const val REFUSED = 2

    private val open = HashMap<Long, OpenCamera>()

    /** The first picture is on its way. */
    @JvmStatic
    external fun nativeOpened(camera: Long)

    /** The camera did not open, or has stopped for good. */
    @JvmStatic
    external fun nativeFailed(camera: Long, reason: Int, message: String)

    /** The pictures have to be turned clockwise by this to be upright. */
    @JvmStatic
    external fun nativeTurned(camera: Long, degrees: Int)

    /** A photo, or null if there is none. */
    @JvmStatic
    external fun nativePhoto(photo: Long, jpeg: ByteArray?)

    private fun manager(context: Context) = context.getSystemService(CameraManager::class.java)

    @JvmStatic
    fun list(context: Context): Array<String> = manager(context).cameraIdList

    /** The size of the pictures that comes closest to [width] by [height], and what the camera can do. */
    @JvmStatic
    fun describe(context: Context, id: String, width: Int, height: Int): FloatArray {
        val traits = manager(context).getCameraCharacteristics(id)
        val size = pictureSize(traits, Size(max(width, height), minOf(width, height)))
        val zoom = zoomRange(traits)
        return FloatArray(6).also {
            it[FACING] = (traits[CameraCharacteristics.LENS_FACING] ?: CameraMetadata.LENS_FACING_EXTERNAL).toFloat()
            it[TORCH] = if (traits[CameraCharacteristics.FLASH_INFO_AVAILABLE] == true) 1f else 0f
            it[LEAST_ZOOM] = zoom.first
            it[MOST_ZOOM] = zoom.second
            it[WIDTH] = size.width.toFloat()
            it[HEIGHT] = size.height.toFloat()
        }
    }

    /** Opens the camera, which draws to [pictures] until [close]. */
    @JvmStatic
    fun open(context: Context, camera: Long, id: String, pictures: Surface, width: Int, height: Int, frameRate: Int) {
        val traits = manager(context).getCameraCharacteristics(id)
        val opened = OpenCamera(context, camera, id, traits, pictures, Size(width, height), frameRate)
        open[camera] = opened
        opened.start()
    }

    @JvmStatic
    fun close(camera: Long) {
        open.remove(camera)?.stop()
    }

    /** One that stopped by itself. */
    internal fun forget(camera: Long) {
        open.remove(camera)
    }

    @JvmStatic
    fun setTorch(camera: Long, on: Boolean) {
        open[camera]?.setTorch(on)
    }

    @JvmStatic
    fun setZoom(camera: Long, factor: Float) {
        open[camera]?.setZoom(factor)
    }

    @JvmStatic
    fun takePhoto(camera: Long, photo: Long) {
        open[camera]?.takePhoto(photo) ?: nativePhoto(photo, null)
    }

    private fun sizes(traits: CameraCharacteristics, format: Int): List<Size> =
        traits[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]?.getOutputSizes(format)?.toList().orEmpty()

    internal fun area(size: Size) = size.width.toLong() * size.height

    private fun haveSameShape(one: Size, other: Size) =
        abs(one.width.toFloat() / one.height - other.width.toFloat() / other.height) < 0.02f

    private fun pictureSize(traits: CameraCharacteristics, wanted: Size): Size {
        // Beyond this only the size that was asked for: photos and other apps suffer from it.
        val possible = sizes(traits, ImageFormat.YUV_420_888).filter { area(it) <= 1920L * 1088 || it == wanted }
        val shaped = possible.filter { haveSameShape(it, wanted) }
        return shaped.ifEmpty { possible }.minByOrNull { abs(area(it) - area(wanted)) } ?: Size(640, 480)
    }

    /** The largest that shows what the preview shows, and is not larger than [most]. */
    internal fun photoSize(traits: CameraCharacteristics, pictures: Size, most: Long = Long.MAX_VALUE): Size {
        val possible = sizes(traits, ImageFormat.JPEG).filter { area(it) <= most }
        val shaped = possible.filter { haveSameShape(it, pictures) }
        return shaped.ifEmpty { possible }.maxByOrNull(::area) ?: pictures
    }

    private fun zoomRange(traits: CameraCharacteristics): Pair<Float, Float> {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            traits[CameraCharacteristics.CONTROL_ZOOM_RATIO_RANGE]?.let { return Pair(it.lower, it.upper) }
        }
        return Pair(1f, max(1f, traits[CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM] ?: 1f))
    }
}
