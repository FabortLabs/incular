package dev.incular

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.util.Log
import android.util.SparseArray
import java.lang.ref.WeakReference

/** Activities that Rust opens for a result, by the codes of `activity_requests.rs`. */
internal object ActivityResults {
    /** What `activity_requests.rs` counts through. */
    private val codes = 0x2000 until 0x3000

    /** The activity that waits for each code, until Android recreates it. */
    private val open = SparseArray<WeakReference<Activity>>()

    /** `nativeActivityResult` or `nativeActivityAbandoned` follows, unless this returns false. */
    @Suppress("DEPRECATION")
    @JvmStatic fun start(activity: Activity, intent: Intent, request: Int): Boolean {
        try {
            activity.startActivityForResult(intent, request)
        } catch (_: ActivityNotFoundException) {
            return false
        } catch (error: SecurityException) {
            // The other app does not let this one open it.
            Log.w("Incular", error)
            return false
        }
        open.put(request, WeakReference(activity))
        return true
    }

    /** Takes the result of [start]; false when it is not one. */
    fun onResult(request: Int, result: Int, data: Intent?): Boolean {
        if (request !in codes) return false
        // Otherwise a process that has ended asked, and nobody waits for the answer.
        if (open.indexOfKey(request) >= 0) {
            open.remove(request)
            IncularNative.nativeActivityResult(request, result, data)
        }
        return true
    }

    /** [activity] is destroyed. Android answers its successor, unless it was closed for good. */
    fun detach(activity: Activity) {
        if (!activity.isFinishing) return
        val abandoned = (0 until open.size()).filter { open.valueAt(it).get() === activity }.map(open::keyAt)
        for (request in abandoned) {
            open.remove(request)
            IncularNative.nativeActivityAbandoned(request)
        }
    }
}
