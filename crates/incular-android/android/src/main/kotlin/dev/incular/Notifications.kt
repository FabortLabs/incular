package dev.incular

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.AdaptiveIconDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.util.Log
import java.io.File
import java.util.UUID
import org.json.JSONObject

/**
 * Shows the notifications that Rust describes as JSON (`incular_platform::notifications`), now or
 * at a time. Needs neither an activity nor the app's native library, because [NotificationReceiver]
 * may run in a process without them. On any thread.
 */
internal object Notifications {
    private const val TAP = "dev.incular.NOTIFICATION"
    private const val RESPONSE = "dev.incular.response"
    private const val TOKEN = "dev.incular.token"
    private const val STORE = "dev.incular.notifications"
    /** In the store, before the id of a notification to show later. */
    private const val LATER = "later:"
    private const val DEFAULT_CHANNEL = "dev.incular.default"
    private const val SILENT_GROUP = "dev.incular.silent"
    private const val DEFAULT_ICON = "ic_notification"

    /** Shows or schedules it in place of any with its id. False when the manifest lacks the receiver. */
    @JvmStatic
    @Synchronized
    fun show(context: Context, json: String): Boolean {
        if (!hasReceiver(context)) return false
        val content = JSONObject(json)
        val id = content.getString("id")
        if (content.isNull("at")) {
            forget(context, id)
            post(context, content)
            return true
        }
        // Finds what is wrong with it while someone can hear of it.
        build(context, content, preview = true)
        schedule(context, id, content.getLong("at"))
        store(context).edit().putString(LATER + id, json).commit()
        return true
    }

    /** Takes [id], or all for null, away from the screen and from those to show later. */
    @JvmStatic
    @Synchronized
    fun cancel(context: Context, id: String?) {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (id == null) {
            later(context).forEach { forget(context, it) }
            manager.cancelAll()
        } else {
            forget(context, id)
            manager.cancel(id, 0)
        }
    }

    /** What the user did with a notification to send [intent], as JSON, or null if it is not from one. */
    @JvmStatic
    fun response(context: Context, intent: Intent): String? {
        if (intent.action != TAP) return null
        // Any app can start the activity, but only this one knows the token.
        if (intent.getStringExtra(TOKEN) != token(context)) return null
        val response = intent.getStringExtra(RESPONSE) ?: return null
        val content = JSONObject(response)
        // Android only does this for a tap.
        if (content.has("action")) {
            context.getSystemService(NotificationManager::class.java).cancel(content.getString("id"), 0)
        }
        return response
    }

    /** The time of [id] has come. */
    @Synchronized
    fun due(context: Context, id: String) {
        val json = store(context).getString(LATER + id, null) ?: return
        store(context).edit().remove(LATER + id).commit()
        try {
            post(context, JSONObject(json))
        } catch (error: RuntimeException) {
            // An update of the app may have dropped its icon.
            Log.w("Incular", "cannot show the notification $id", error)
        }
    }

    /**
     * Sets the alarms again. Android forgets them when the device restarts or the user stops the
     * app; one whose time has passed goes off at once.
     */
    @Synchronized
    fun restore(context: Context) {
        for (id in later(context)) {
            val json = store(context).getString(LATER + id, null) ?: continue
            schedule(context, id, JSONObject(json).getLong("at"))
        }
    }

    private fun store(context: Context): SharedPreferences {
        val store = context.getSharedPreferences(STORE, Context.MODE_PRIVATE)
        // Android restores preferences to a new device, where the notifications that this one
        // already showed would all go off again. It leaves this file out.
        if (File(context.noBackupFilesDir, STORE).createNewFile()) store.edit().clear().commit()
        return store
    }

    private fun later(context: Context): List<String> =
        store(context).all.keys.filter { it.startsWith(LATER) }.map { it.removePrefix(LATER) }

    private fun forget(context: Context, id: String) {
        if (!store(context).contains(LATER + id)) return
        val alarm = alarm(context, id)
        context.getSystemService(AlarmManager::class.java).cancel(alarm)
        alarm.cancel()
        store(context).edit().remove(LATER + id).commit()
    }

    private fun schedule(context: Context, id: String, at: Long) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val alarm = alarm(context, id)
        // From Android 12 on, the app needs a permission to be on time.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || alarms.canScheduleExactAlarms()) {
            alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarm)
        } else {
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarm)
        }
    }

    private fun alarm(context: Context, id: String): PendingIntent {
        val intent = Intent(context, NotificationReceiver::class.java).setData(address(id))
        return PendingIntent.getBroadcast(
            context, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    /** Android tells pending intents apart by their address, not by their extras. */
    private fun address(id: String, action: String? = null): Uri =
        Uri.Builder().scheme("dev.incular.notification").authority("").appendPath(id)
            .apply { action?.let(::appendPath) }.build()

    fun idOf(address: Uri): String? = address.lastPathSegment

    private fun post(context: Context, content: JSONObject) {
        val notification = build(context, content)
        context.getSystemService(NotificationManager::class.java)
            .notify(content.getString("id"), 0, notification)
    }

    /**
     * A [preview] only finds mistakes. It leaves out the taps: Android would change those of the
     * notification with this id that is on screen too.
     */
    private fun build(context: Context, content: JSONObject, preview: Boolean = false): Notification {
        val android = content.getJSONObject("android")
        val body = content.getString("body")
        val builder = Notification.Builder(context, channel(context, android.optJSONObject("channel")))
            .setSmallIcon(smallIcon(context, android.text("icon")))
            .setContentTitle(content.getString("title"))
            .setAutoCancel(true)
            .setShowWhen(true)
        if (body.isNotEmpty()) {
            builder.setContentText(body).setStyle(Notification.BigTextStyle().bigText(body))
        }
        if (content.getBoolean("silent")) {
            // A channel has the say on sounds; a member of a group can leave them to its summary,
            // and there is none.
            builder.setGroup(SILENT_GROUP).setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
        }
        if (preview) {
            launcher(context)
            return builder.build()
        }
        builder.setContentIntent(tap(context, content, null))
        val actions = content.getJSONArray("actions")
        for (index in 0 until actions.length()) {
            val action = actions.getJSONObject(index)
            val pressed = tap(context, content, action.getString("id"))
            builder.addAction(Notification.Action.Builder(null as Icon?, action.getString("label"), pressed).build())
        }
        return builder.build()
    }

    /** Opens the app with the response that `incular_platform::notifications::Response` reads. */
    private fun tap(context: Context, content: JSONObject, action: String?): PendingIntent {
        val id = content.getString("id")
        val response = JSONObject().put("id", id).put("data", content.text("data"))
        if (action == null) response.put("link", content.text("link")) else response.put("action", action)
        val intent = Intent(TAP, address(id, action))
            .setComponent(launcher(context))
            .putExtra(RESPONSE, response.toString())
            .putExtra(TOKEN, token(context))
            .addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP,
            )
        return PendingIntent.getActivity(
            context, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun launcher(context: Context): ComponentName =
        checkNotNull(context.packageManager.getLaunchIntentForPackage(context.packageName)?.component) {
            "the app has no launcher activity to open"
        }

    @Synchronized
    private fun token(context: Context): String {
        val store = store(context)
        return store.getString(TOKEN, null)
            ?: UUID.randomUUID().toString().also { store.edit().putString(TOKEN, it).commit() }
    }

    /** Makes the channel, or gives it its new name. */
    private fun channel(context: Context, channel: JSONObject?): String {
        val id = channel?.getString("id") ?: DEFAULT_CHANNEL
        val name = channel?.getString("name") ?: context.applicationInfo.loadLabel(context.packageManager)
        val importance = if (channel?.getBoolean("heads_up") == true) {
            NotificationManager.IMPORTANCE_HIGH
        } else {
            NotificationManager.IMPORTANCE_DEFAULT
        }
        context.getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel(id, name, importance))
        return id
    }

    private fun smallIcon(context: Context, name: String?): Icon {
        // Only the app's code knows the name.
        @Suppress("DiscouragedApi")
        val drawable = context.resources.getIdentifier(name ?: DEFAULT_ICON, "drawable", context.packageName)
        if (drawable != 0) return Icon.createWithResource(context, drawable)
        require(name == null) { "the app has no drawable named $name" }
        return outline(context)?.let(Icon::createWithBitmap)
            ?: Icon.createWithResource(context, android.R.drawable.ic_popup_reminder)
    }

    /** The outline of the app's icon, unless that is a plain square. */
    private fun outline(context: Context): Bitmap? {
        val icon = context.applicationInfo.loadIcon(context.packageManager) as? AdaptiveIconDrawable ?: return null
        val monochrome = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) icon.monochrome else null
        val layer: Drawable = monochrome ?: icon.foreground ?: return null
        val size = (24 * context.resources.displayMetrics.density).toInt()
        // The launcher crops a quarter of the visible size from each side of a layer.
        val margin = size / 4
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        layer.setBounds(-margin, -margin, size + margin, size + margin)
        layer.draw(Canvas(bitmap))
        val corners = listOf(0 to 0, size - 1 to 0, 0 to size - 1, size - 1 to size - 1)
        return bitmap.takeUnless { corners.all { (x, y) -> Color.alpha(it.getPixel(x, y)) == 0xFF } }
    }

    private fun hasReceiver(context: Context): Boolean = try {
        context.packageManager.getReceiverInfo(ComponentName(context, NotificationReceiver::class.java), 0)
        true
    } catch (_: PackageManager.NameNotFoundException) {
        false
    }

    private fun JSONObject.text(name: String): String? = if (isNull(name)) null else getString(name)
}

/** Shows notifications at their time, and sets the alarms for them again when Android forgot them. */
internal class NotificationReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.data?.let(Notifications::idOf)
        when {
            intent.action == Intent.ACTION_BOOT_COMPLETED || intent.action == Intent.ACTION_MY_PACKAGE_REPLACED ||
                intent.action == AlarmManager.ACTION_SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED ->
                Notifications.restore(context)
            id != null -> Notifications.due(context, id)
        }
    }
}
