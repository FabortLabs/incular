package dev.incular.location

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.location.LocationRequest
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

/**
 * The Android half of `incular-location`; its Rust half calls this on the main thread, after the
 * user allowed the location. It uses the system's own services, which need no Google Play.
 */
@Suppress("unused")
object Locations {
    /** Milliseconds between two positions. */
    private const val INTERVAL = 1000L

    /** How old, in nanoseconds, the first position may be. */
    private const val MAXIMUM_AGE = 10_000_000_000L

    private val main = Handler(Looper.getMainLooper())
    private val watches = HashMap<Long, Watch>()

    /** Unknown values are not a number. [time] is in milliseconds since 1970. */
    @JvmStatic
    private external fun nativePosition(
        id: Long,
        latitude: Double,
        longitude: Double,
        accuracy: Double,
        altitude: Double,
        altitudeAccuracy: Double,
        heading: Double,
        speed: Double,
        time: Long,
    )

    /** Starts to report positions. Returns false if the location is turned off. */
    @JvmStatic
    fun start(context: Context, id: Long, approximate: Boolean, meters: Float): Boolean {
        val manager = context.applicationContext.getSystemService(LocationManager::class.java) ?: return false
        val providers = providers(context, manager, approximate)
        if (providers.isEmpty()) return false
        val watch = Watch(id, manager)
        watches[id] = watch
        watch.start(providers, approximate, meters)
        return true
    }

    @JvmStatic
    fun stop(id: Long) {
        watches.remove(id)?.stop()
    }

    /** What is turned on and may tell the position, the most exact first. */
    private fun providers(context: Context, manager: LocationManager, approximate: Boolean): List<String> {
        fun isOn(provider: String) = provider in manager.allProviders && manager.isProviderEnabled(provider)
        // Android 12 has one that chooses between the others by itself.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && isOn(LocationManager.FUSED_PROVIDER)) {
            return listOf(LocationManager.FUSED_PROVIDER)
        }
        val mayUseSatellites = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ||
            context.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val satellites = listOf(LocationManager.GPS_PROVIDER).filter { mayUseSatellites && isOn(it) }
        val network = listOf(LocationManager.NETWORK_PROVIDER).filter(::isOn)
        return if (approximate) network.ifEmpty { satellites } else satellites + network
    }

    @SuppressLint("MissingPermission")
    private class Watch(private val id: Long, private val manager: LocationManager) : LocationListener {
        private var lastSatellite = Long.MIN_VALUE

        fun start(providers: List<String>, approximate: Boolean, meters: Float) {
            val now = SystemClock.elapsedRealtimeNanos()
            providers.mapNotNull(manager::getLastKnownLocation)
                .filter { now - it.elapsedRealtimeNanos < MAXIMUM_AGE }
                .minByOrNull { it.accuracy }
                ?.let(::onLocationChanged)
            for (provider in providers) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    val quality =
                        if (approximate) LocationRequest.QUALITY_LOW_POWER else LocationRequest.QUALITY_HIGH_ACCURACY
                    val request = LocationRequest.Builder(INTERVAL)
                        .setQuality(quality)
                        .setMinUpdateDistanceMeters(meters)
                        .build()
                    manager.requestLocationUpdates(provider, request, main::post, this)
                } else {
                    manager.requestLocationUpdates(provider, INTERVAL, meters, this, Looper.getMainLooper())
                }
            }
        }

        fun stop() = manager.removeUpdates(this)

        override fun onLocationChanged(location: Location) {
            // While satellites tell the position, the network's would only make it jump.
            if (location.provider == LocationManager.GPS_PROVIDER) {
                lastSatellite = location.elapsedRealtimeNanos
            } else if (lastSatellite != Long.MIN_VALUE &&
                location.elapsedRealtimeNanos - lastSatellite < MAXIMUM_AGE
            ) {
                return
            }
            nativePosition(
                id,
                location.latitude,
                location.longitude,
                location.accuracy.toDouble(),
                if (location.hasAltitude()) location.altitude else Double.NaN,
                if (location.hasVerticalAccuracy()) location.verticalAccuracyMeters.toDouble() else Double.NaN,
                if (location.hasBearing()) location.bearing.toDouble() else Double.NaN,
                if (location.hasSpeed()) location.speed.toDouble() else Double.NaN,
                location.time,
            )
        }

        // Android 8 to 10 call these, and have no bodies of their own for them.
        @Deprecated("Android 10 stopped calling it")
        override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit

        override fun onProviderEnabled(provider: String) = Unit

        override fun onProviderDisabled(provider: String) = Unit
    }
}
