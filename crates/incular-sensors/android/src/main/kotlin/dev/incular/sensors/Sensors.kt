package dev.incular.sensors

import android.app.Activity
import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import kotlin.math.atan2
import kotlin.math.hypot

/** All SensorManager registrations are made and removed on the UI thread. */
object Sensors {
    private data class Active(val manager: SensorManager, val listener: SensorEventListener)
    private val active = mutableMapOf<Long, Active>()

    private fun sensor(manager: SensorManager, kind: Int): Sensor? = when (kind) {
        0 -> manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
        1 -> manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
        2 -> manager.getDefaultSensor(Sensor.TYPE_MAGNETIC_FIELD)
        3 -> manager.getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR)
            ?: manager.getDefaultSensor(Sensor.TYPE_GEOMAGNETIC_ROTATION_VECTOR)
        4 -> manager.getDefaultSensor(Sensor.TYPE_PRESSURE)
        5 -> manager.getDefaultSensor(Sensor.TYPE_STEP_COUNTER)
        else -> null
    }

    @JvmStatic fun supported(activity: Activity, kind: Int): Boolean =
        activity.getSystemService(SensorManager::class.java)?.let { sensor(it, kind) != null } ?: false

    /** 0 started; 1 absent; 2 denied; 3 unavailable. */
    @JvmStatic fun start(activity: Activity, id: Long, kind: Int): Int {
        val manager = activity.applicationContext.getSystemService(SensorManager::class.java) ?: return 1
        val sensor = sensor(manager, kind) ?: return 1
        val matrix = if (kind == 3) FloatArray(9) else null
        val listener = object : SensorEventListener {
            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
            override fun onSensorChanged(event: SensorEvent) {
                if (active[id]?.listener !== this) return
                val v = event.values
                when (kind) {
                    0, 1, 2 -> if (v.size >= 3) nativeSample(id, v[0].toDouble(), v[1].toDouble(), v[2].toDouble())
                    3 -> {
                        if (v.size < 3 || event.accuracy == SensorManager.SENSOR_STATUS_UNRELIABLE) return
                        val r = matrix ?: return
                        try { SensorManager.getRotationMatrixFromVector(r, v) }
                        catch (_: RuntimeException) { return }
                        // Device +Y (top edge) in the Earth basis east/north/up.
                        val east = r[1].toDouble()
                        val north = r[4].toDouble()
                        if (hypot(east, north) >= 1e-6) {
                            val degrees = Math.toDegrees(atan2(east, north))
                            nativeSample(id, (degrees + 360.0) % 360.0, 0.0, 0.0)
                        }
                    }
                    4, 5 -> if (v.isNotEmpty()) nativeSample(id, v[0].toDouble(), 0.0, 0.0)
                }
            }
        }
        return try {
            val rate = if (kind >= 4) SensorManager.SENSOR_DELAY_NORMAL else SensorManager.SENSOR_DELAY_GAME
            if (!manager.registerListener(listener, sensor, rate)) 3
            else {
                active[id] = Active(manager, listener)
                0
            }
        } catch (_: SecurityException) { 2 }
          catch (_: RuntimeException) { 3 }
    }

    @JvmStatic fun stop(id: Long) {
        active.remove(id)?.let { it.manager.unregisterListener(it.listener) }
    }

    @JvmStatic external fun nativeSample(id: Long, x: Double, y: Double, z: Double)
}
