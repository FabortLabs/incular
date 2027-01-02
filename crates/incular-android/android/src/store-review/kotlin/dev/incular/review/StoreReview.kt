package dev.incular.review

import com.google.android.play.core.review.ReviewManagerFactory
import dev.incular.IncularNative

/** Google Play's review prompt, called by `incular-android` (`src/shell/store_review.rs`) on the main thread. */
internal object StoreReview {
    /** [asked] is false when Play could not be reached. One call answers one [request]. */
    @JvmStatic private external fun nativeAnswer(asked: Boolean)

    @JvmStatic fun request() {
        val activity = IncularNative.activity ?: return nativeAnswer(false)
        val manager = ReviewManagerFactory.create(activity)
        manager.requestReviewFlow().addOnCompleteListener { flow ->
            if (!flow.isSuccessful || activity.isDestroyed) return@addOnCompleteListener nativeAnswer(false)
            // Play says when it is done, and not whether it showed anything.
            manager.launchReviewFlow(activity, flow.result).addOnCompleteListener { nativeAnswer(true) }
        }
    }
}
