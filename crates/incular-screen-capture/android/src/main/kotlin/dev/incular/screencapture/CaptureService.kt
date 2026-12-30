package dev.incular.screencapture

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

/**
 * Runs while the screen is captured, because Android wants that, and shows the notification that says
 * so. An app can put its own words there as the string resource `incular_screen_capture`.
 */
class CaptureService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
            } else {
                startForeground(ID, notification())
            }
        } catch (error: RuntimeException) {
            ScreenCaptures.fail(error)
            stopSelf()
            return START_NOT_STICKY
        }
        ScreenCaptures.begin(this)
        return START_NOT_STICKY
    }

    /** The user removed the app from the list of recent ones, and does not expect it to go on. */
    override fun onTaskRemoved(intent: Intent?) = ScreenCaptures.stopped()

    fun end() {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun notification(): Notification {
        val text = text()
        // Low: it makes no sound.
        val channel = NotificationChannel(CHANNEL, text, NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val open = packageManager.getLaunchIntentForPackage(packageName)?.let {
            PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
        }
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.presence_video_online)
            .setContentTitle(applicationInfo.loadLabel(packageManager))
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .build()
    }

    // The app may have it or not.
    @SuppressLint("DiscouragedApi")
    private fun text(): String {
        val own = resources.getIdentifier("incular_screen_capture", "string", packageName)
        return if (own != 0) getString(own) else "Capturing the screen"
    }

    private companion object {
        const val CHANNEL = "dev.incular.screencapture"

        /** Any number that the app's own notifications are unlikely to have. */
        const val ID = 0x1AC0CA
    }
}
