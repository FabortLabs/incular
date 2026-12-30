package dev.incular.printing

import android.app.Activity
import android.app.Application
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintJob
import android.print.PrintJobInfo
import android.print.PrintManager
import java.io.IOException
import kotlin.concurrent.thread

/** The Android half of `incular-printing`; its Rust half calls this on the main thread. */
@Suppress("unused")
object Printing {
    /** Writes the PDF of job [id] to the open [file], and says whether that worked. May take a while. */
    @JvmStatic
    private external fun nativeWrite(id: Long, file: Int): Boolean

    /** The window of job [id] has closed. [state] is a `PrintJobInfo.STATE_*`. */
    @JvmStatic
    private external fun nativeFinished(id: Long, state: Int)

    /** Opens Android's print window, which ends in [nativeFinished]. False if this device cannot print. */
    @JvmStatic
    fun open(activity: Activity, id: Long, name: String): Boolean {
        if (!activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PRINTING)) return false
        val manager = activity.getSystemService(PrintManager::class.java) ?: return false
        val document = Document(activity, id, name)
        document.job = manager.print(name, document, null)
        activity.application.registerActivityLifecycleCallbacks(document)
        return true
    }

    /** A finished PDF: whatever paper the user picks, its pages stay the same. */
    private class Document(
        private val activity: Activity,
        private val id: Long,
        private val name: String,
    ) : PrintDocumentAdapter(), Application.ActivityLifecycleCallbacks {
        var job: PrintJob? = null
        private val main = Handler(Looper.getMainLooper())
        private var isLaidOut = false
        private var isReported = false

        override fun onLayout(
            oldAttributes: PrintAttributes?,
            newAttributes: PrintAttributes?,
            signal: CancellationSignal?,
            callback: LayoutResultCallback,
            extras: Bundle?,
        ) {
            val info = PrintDocumentInfo.Builder(name)
                .setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT)
                .setPageCount(PrintDocumentInfo.PAGE_COUNT_UNKNOWN)
                .build()
            // Android asks again for other paper. Nothing has changed then.
            callback.onLayoutFinished(info, !isLaidOut)
            isLaidOut = true
        }

        override fun onWrite(
            pages: Array<out PageRange>?,
            file: ParcelFileDescriptor,
            signal: CancellationSignal?,
            callback: WriteResultCallback,
        ) {
            // Android closes the file when the screen goes away, so the thread has its own.
            val copy = try {
                file.dup()
            } catch (_: IOException) {
                callback.onWriteFailed(null)
                return
            }
            thread(name = "incular-print") {
                val isWritten = try {
                    copy.use { nativeWrite(id, it.fd) }
                } catch (_: IOException) {
                    false
                }
                main.post {
                    when {
                        signal?.isCanceled == true -> callback.onWriteCancelled()
                        // Always all of them. Android picks the pages that the user chose.
                        isWritten -> callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES))
                        else -> callback.onWriteFailed(null)
                    }
                }
            }
        }

        override fun onFinish() = report(PATIENCE)

        /** Another process sets the state, which may arrive a moment after the window closed. */
        private fun report(tries: Int) {
            val state = job?.info?.state ?: PrintJobInfo.STATE_CREATED
            if (state == PrintJobInfo.STATE_CREATED && tries > 0) {
                main.postDelayed({ report(tries - 1) }, PAUSE)
                return
            }
            if (isReported) return
            isReported = true
            activity.application.unregisterActivityLifecycleCallbacks(this)
            nativeFinished(id, state)
        }

        /** Android then forgets this adapter, without [onFinish]. */
        override fun onActivityDestroyed(activity: Activity) {
            if (activity === this.activity) report(PATIENCE)
        }

        override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
        override fun onActivityStarted(activity: Activity) = Unit
        override fun onActivityResumed(activity: Activity) = Unit
        override fun onActivityPaused(activity: Activity) = Unit
        override fun onActivityStopped(activity: Activity) = Unit
        override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit

        private companion object {
            const val PATIENCE = 10
            const val PAUSE = 100L
        }
    }
}
