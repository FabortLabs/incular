package dev.incular

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log

/**
 * Keeps the process going for what `incular_platform::background::finish` does, and shows its
 * progress. Each piece of work has a notification, and the first one is the service's.
 */
internal class BackgroundWorkService : Service() {
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        service = this
        if (checkSelfPermission(Manifest.permission.WAKE_LOCK) == PackageManager.PERMISSION_GRANTED) {
            // The service alone does not keep the processor awake with the screen off.
            wakeLock = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "incular:finish")
                .apply { acquire(LONGEST) }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            // Unknown when the process has started anew since the notification.
            intent.data?.schemeSpecificPart?.toLongOrNull()?.takeIf { it in works }?.let(IncularNative::nativeStopWork)
        }
        show()
        return START_NOT_STICKY
    }

    /** Android 15 gives the app 6 hours a day, and ends it if the service does not stop now. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        works.keys.toList().forEach(IncularNative::nativeStopWork)
        works.clear()
        show()
    }

    override fun onDestroy() {
        if (service === this) service = null
        wakeLock?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    /** Shows [works], or ends the service when there are none. */
    private fun show() {
        val first = works.values.firstOrNull()
        if (first == null) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return
        }
        try {
            // One with another number takes the earlier one away.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(first.number, build(first), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
            } else {
                startForeground(first.number, build(first))
            }
        } catch (error: RuntimeException) {
            // The user has left meanwhile, or the time for today is used up. The work goes on for
            // as long as Android lets the process live.
            Log.w("Incular", "cannot keep the app going for \"${first.title}\"", error)
            stopSelf()
            return
        }
        works.values.drop(1).forEach(::post)
    }

    private fun post(work: Work) {
        getSystemService(NotificationManager::class.java).notify(work.number, build(work))
    }

    private fun build(work: Work): Notification {
        val label = applicationInfo.loadLabel(packageManager)
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel(CHANNEL, label, NotificationManager.IMPORTANCE_LOW))
        val stop = PendingIntent.getService(
            this,
            0,
            Intent(STOP, Uri.fromParts("dev.incular.work", work.id.toString(), null))
                .setClass(this, BackgroundWorkService::class.java),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val open = packageManager.getLaunchIntentForPackage(packageName)
            ?.let { PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE) }
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(Notifications.smallIcon(this, null))
            .setContentTitle(work.title)
            .setContentText(work.line)
            .setProgress(100, work.percent.coerceAtLeast(0), work.percent < 0)
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_PROGRESS)
            .addAction(Notification.Action.Builder(null, getText(android.R.string.cancel), stop).build())
            .build()
    }

    private class Work(val id: Long, val title: String) {
        /** -1 for unknown. */
        var percent = -1
        var line = ""
        val number get() = FIRST_NOTIFICATION + (id and 0xFFFF).toInt()
    }

    companion object {
        private const val STOP = "dev.incular.STOP_WORK"
        private const val CHANNEL = "dev.incular.work"
        private const val FIRST_NOTIFICATION = 0x496E0000
        private const val LONGEST = 6L * 60 * 60 * 1000

        // On the main thread, like the service.
        private val works = LinkedHashMap<Long, Work>()
        private var service: BackgroundWorkService? = null

        private val main = Handler(Looper.getMainLooper())

        @JvmStatic
        fun isDeclared(context: Context): Boolean =
            BackgroundTasks.hasService(context, BackgroundWorkService::class.java)

        /** Starts the service for a piece of work. On any thread, before [update]. */
        @JvmStatic
        fun begin(context: Context, id: Long, title: String) {
            main.post {
                works[id] = Work(id, title)
                try {
                    // Not `startForegroundService`, which only helps an app that is not in front,
                    // and ends the app if the work is over before the service has started.
                    context.startService(Intent(context, BackgroundWorkService::class.java))
                } catch (error: RuntimeException) {
                    // The user has left the app already.
                    Log.w("Incular", "cannot keep the app going for \"$title\"", error)
                    works.remove(id)
                }
            }
        }

        /** The work [id] is at [percent], or -1 if it has not said, or it has [ended]. On any thread. */
        @JvmStatic
        fun update(id: Long, percent: Int, line: String, ended: Boolean) {
            main.post {
                val work = works[id] ?: return@post
                if (!ended) {
                    work.percent = percent
                    work.line = line
                    service?.post(work)
                    return@post
                }
                val wasFirst = works.values.first() === work
                works.remove(id)
                val service = service ?: return@post
                if (!wasFirst) service.getSystemService(NotificationManager::class.java).cancel(work.number)
                service.show()
            }
        }
    }
}
