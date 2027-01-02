package dev.incular

import android.Manifest
import android.app.Activity
import android.app.NotificationManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import java.io.File

/**
 * Runtime permissions, by the codes of `permissions.rs`, which also says what the flags mean.
 * Rust asks for one at a time.
 */
internal object Permissions {
    private const val DECLARED = 1
    private const val GRANTED = 1 shl 1
    private const val APPROXIMATE = 1 shl 2
    private const val EXPLAIN = 1 shl 3
    private const val REFUSED = 1 shl 4
    private const val SETTINGS_ONLY = 1 shl 5

    private const val NOTIFICATIONS = 3
    private const val MOTION = 5
    /** Apart from the codes a subclass of the activity is likely to use. */
    private const val FIRST_REQUEST = 0x1C00
    private const val STORE = "dev.incular.permissions"

    /**
     * The names of each code. The first grants all of it; the manifest must have the last. Before
     * Android 13 the system does not know the one for notifications.
     */
    private val names = arrayOf(
        arrayOf(Manifest.permission.CAMERA),
        arrayOf(Manifest.permission.RECORD_AUDIO),
        arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION),
        arrayOf("android.permission.POST_NOTIFICATIONS"),
        // Before Android 12 a scan for devices counted as a way to find the user.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
        } else {
            arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)
        },
        arrayOf("android.permission.ACTIVITY_RECOGNITION"),
    )

    /** The code whose prompt is open, and the activity that opened it until Android recreates it. */
    private var open: Int? = null
    private var owner: Activity? = null
    /** Whether Android suggested an explanation when that prompt opened. */
    private var explained = false

    fun flags(context: Context, activity: Activity?, code: Int): Int {
        if (code == MOTION && Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return DECLARED or GRANTED
        val names = names[code]
        if (names.last() !in declared(context)) return 0
        if (code == NOTIFICATIONS && Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            val enabled = context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
            return DECLARED or SETTINGS_ONLY or (if (enabled) GRANTED else 0)
        }
        val granted = names.filter { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }
        if (granted.isNotEmpty()) {
            refusal(context, code).delete()
            return DECLARED or (if (names.first() in granted) GRANTED else APPROXIMATE)
        }
        // Only an activity can tell.
        val explain = activity != null && explains(activity, code)
        return DECLARED or (if (explain) EXPLAIN else 0) or (if (refusal(context, code).exists()) REFUSED else 0)
    }

    private fun explains(activity: Activity, code: Int): Boolean =
        names[code].any(activity::shouldShowRequestPermissionRationale)

    /**
     * Exists while the user's last answer was final. Backups leave it out: Android starts afresh
     * when the app is installed again.
     */
    private fun refusal(context: Context, code: Int) = File(context.noBackupFilesDir, "$STORE.$code")

    /**
     * Android stops suggesting an explanation once it no longer asks. Without a suggestion before,
     * the user only closed the first prompt, or an earlier refusal still stands.
     */
    private fun remember(activity: Activity, code: Int) {
        if (explains(activity, code)) {
            refusal(activity, code).delete()
        } else if (explained) {
            // Without it the app may ask once more, for nothing.
            runCatching { refusal(activity, code).createNewFile() }
        }
    }

    /** Opens the prompt; `nativePermissionResult` follows. */
    fun request(activity: Activity, code: Int): Boolean {
        val declared = declared(activity)
        open = code
        owner = activity
        explained = explains(activity, code)
        activity.requestPermissions(names[code].filter { it in declared }.toTypedArray(), FIRST_REQUEST + code)
        return true
    }

    /** Takes the answer to [request]; false when it is not one. */
    fun onResult(activity: Activity, requestCode: Int, results: IntArray): Boolean {
        val code = requestCode - FIRST_REQUEST
        if (code !in names.indices) return false
        // Otherwise a process that has ended asked, and nobody waits for the answer.
        if (open == code) {
            // Without results the user did not answer.
            if (results.isNotEmpty() && results.all { it == PackageManager.PERMISSION_DENIED }) remember(activity, code)
            finish(code)
        }
        return true
    }

    /** [activity] is destroyed. Android answers its successor, unless it was closed for good. */
    fun detach(activity: Activity) {
        if (owner != null && owner !== activity) return
        owner = null
        if (activity.isFinishing) open?.let(::finish)
    }

    private fun finish(code: Int) {
        open = null
        owner = null
        IncularNative.nativePermissionResult(code)
    }

    /** Shows the app's page in the system settings. */
    fun openSettings(activity: Activity): Boolean = try {
        activity.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null)),
        )
        true
    } catch (_: ActivityNotFoundException) {
        false
    }

    /** The permissions in the app's manifest, after Gradle merged in those of libraries. */
    @Suppress("DEPRECATION")
    private fun declared(context: Context): Array<String> =
        context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS)
            .requestedPermissions ?: emptyArray()
}
