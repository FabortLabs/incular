package dev.incular

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.AtomicFile
import org.json.JSONObject
import java.io.File

/** A browser Custom Tab; no embedded WebView. All calls are on the UI thread. */
internal object WebAuth {
    private const val LIFETIME = 300_000L
    private const val MAX = 8192
    private var liveState: String? = null
    private var paused = false
    private val handler = Handler(Looper.getMainLooper())

    private fun file(activity: Activity) = AtomicFile(File(activity.noBackupFilesDir, "incular-web-auth-pending"))

    private data class Pending(val redirect: String, val state: String, val time: Long)

    /** Atomic write before leaving our process; no credential-bearing URL. */
    private fun save(activity: Activity, value: Pending): Boolean {
        val file = file(activity)
        return try {
            val stream = file.startWrite()
            try {
                stream.write(JSONObject().put("redirect", value.redirect).put("state", value.state)
                    .put("time", value.time).toString().toByteArray(Charsets.UTF_8))
                file.finishWrite(stream)
                true
            } catch (_: Exception) {
                file.failWrite(stream)
                false
            }
        } catch (_: Exception) {
            false
        }
    }

    private fun pending(activity: Activity): Pending? {
        val file = file(activity)
        return try {
            val data = file.openRead().use { input ->
                val bytes = ByteArray(MAX * 4 + 1)
                var count = 0
                while (count < bytes.size) {
                    val read = input.read(bytes, count, bytes.size - count)
                    if (read <= 0) break
                    count += read
                }
                if (count == bytes.size) return null
                bytes.copyOf(count)
            }
            val json = JSONObject(String(data, Charsets.UTF_8))
            val value = Pending(json.getString("redirect"), json.getString("state"), json.getLong("time"))
            if (value.redirect.length > MAX || value.state.length > MAX) {
                file.delete()
                null
            } else if (value.state.isNotEmpty() && System.currentTimeMillis() - value.time !in 0..LIFETIME) {
                // Expire the secret but retain only the most recent dedicated
                // callback route so late intents aren't ordinary app links.
                val tombstone = value.copy(state = "")
                if (!save(activity, tombstone)) file.delete()
                tombstone
            } else value
        } catch (_: Exception) {
            null
        }
    }

    fun open(activity: Activity, address: String, redirect: String, state: String): Boolean {
        if (address.length > MAX || redirect.length > MAX || state.length > MAX) return false
        // Do not launch a browser if this application did not declare a
        // callback handler at all. HTTPS links also need domain verification.
        val callback = Intent(Intent.ACTION_VIEW, Uri.parse(redirect))
            .addCategory(Intent.CATEGORY_BROWSABLE).setPackage(activity.packageName)
        if (runCatching { callback.resolveActivity(activity.packageManager) }.getOrNull() == null) return false
        // Only pending routing metadata (not code/token/verifier), app-private
        // and excluded from backup. Commit BEFORE opening the browser.
        if (!save(activity, Pending(redirect, state, System.currentTimeMillis()))) return false
        liveState = state
        paused = false
        return try {
            // Custom Tabs protocol: the session binder extra must be present
            // (a null binder is allowed). Browser owns cookies and UI.
            val extras = Bundle()
            extras.putBinder("android.support.customtabs.extra.SESSION", null)
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(address))
                .addCategory(Intent.CATEGORY_BROWSABLE)
                .putExtras(extras)
            activity.startActivity(intent)
            true
        } catch (_: Exception) {
            cancel(activity, state)
            false
        }
    }

    private fun port(uri: Uri): Int = if (uri.port != -1) uri.port
        else if (uri.scheme.equals("https", ignoreCase = true)) 443 else if (uri.scheme.equals("http", ignoreCase = true)) 80 else -1

    /** Consume only the pending redirect route, even with invalid state; never
     * send authorization credentials to generic link or intent listeners. */
    fun consume(activity: Activity, intent: Intent): Boolean {
        if (intent.action != Intent.ACTION_VIEW) return false
        val uri = intent.data ?: return false
        val saved = pending(activity) ?: return false
        val expected = Uri.parse(saved.redirect)
        val sameScheme = uri.scheme.equals(expected.scheme, ignoreCase = true)
        val https = expected.scheme == "https"
        val sameHost = if (https) uri.host.equals(expected.host, ignoreCase = true) else uri.host == expected.host
        fun path(value: Uri) = value.encodedPath.orEmpty().ifEmpty { if (https) "/" else "" }
        val exactRoute = sameScheme && sameHost &&
            port(uri) == port(expected) && path(uri) == path(expected)
        // A matching state's wrong-path callback is not an ordinary app link
        // either. Consume it without accepting it or disclosing its query.
        val knownAttempt = saved.state.isNotEmpty() && sameScheme &&
            runCatching { uri.getQueryParameters("state").contains(saved.state) }.getOrDefault(false)
        if (!exactRoute && !knownAttempt) return false
        val address = uri.toString()
        // Don't keep the credential-bearing VIEW intent as the Activity's
        // current intent (rotation/recents can replay it).
        intent.data = null
        intent.action = null
        val exactlyOneState = runCatching {
            uri.getQueryParameters("state").singleOrNull() == saved.state
        }.getOrDefault(false)
        if (exactRoute && saved.state.isNotEmpty() && address.length <= MAX &&
            uri.userInfo == null && uri.fragment == null && exactlyOneState) {
            // Claim the persisted transaction BEFORE exposing the credential
            // to Rust. Process death during handoff must not replay the code.
            // A storage failure leaves the request unanswered (fail closed).
            if (save(activity, saved.copy(state = ""))) {
                val accepted = IncularNative.nativeWebAuthResult(address, saved.redirect, saved.state)
                cancel(activity, saved.state)
                if (!accepted) IncularNative.nativeWebAuthCancelled(saved.state)
            }
        }
        return true
    }

    fun cancel(activity: Activity, state: String) {
        val saved = pending(activity)
        if (saved?.state == state && !save(activity, saved.copy(state = ""))) {
            file(activity).delete()
        }
        if (liveState == state) {
            liveState = null
            paused = false
        }
    }

    fun onPause() {
        if (liveState != null) paused = true
    }

    fun onResume(activity: Activity) {
        val state = liveState ?: return
        if (!paused) return
        // A redirect-intent normally precedes resume; allow delayed delivery.
        // Returning to the app without one means the tab was dismissed.
        handler.postDelayed({
            if (liveState == state && paused && activity.hasWindowFocus()) {
                cancel(activity, state)
                IncularNative.nativeWebAuthCancelled(state)
            }
        }, 300)
    }
}
