package dev.incular

import android.content.Context
import android.view.View
import java.util.concurrent.ConcurrentHashMap

/** A native view inside an Incular layout, made by a [PlatformViewFactory] for an `AndroidView` widget. */
interface PlatformView {
    /** The view to show, always the same one. */
    val view: View

    /** The widget is gone and the view was removed. */
    fun dispose() {}

    /** A focused native view may consume Back before the framework. */
    fun canHandleBack(): Boolean = false
    fun handleBack(): Boolean = false
}

/** Makes the views of one type. */
fun interface PlatformViewFactory {
    /**
     * Makes a view. [context] follows the activity when Android recreates it, so the view keeps
     * working. [params] are the bytes the widget passed as its creation parameters.
     */
    fun create(context: Context, viewId: Long, params: ByteArray): PlatformView

    companion object {
        private val factories = ConcurrentHashMap<String, PlatformViewFactory>()

        /** Notify the host when the focused native view's Back availability changes. */
        @JvmStatic fun backAvailabilityChanged() = PlatformViewHost.backAvailabilityChanged()

        /** Uses [factory] for `AndroidView` widgets of [viewType] from now on. */
        @JvmStatic fun register(viewType: String, factory: PlatformViewFactory) {
            factories[viewType] = factory
        }

        /**
         * The registered factory, or one for the class that [viewType] names: a factory that needs
         * no arguments, or a view that needs only a context.
         */
        internal fun find(viewType: String): PlatformViewFactory? {
            factories[viewType]?.let { return it }
            val named = try {
                Class.forName(viewType, true, PlatformViewFactory::class.java.classLoader)
            } catch (_: ClassNotFoundException) {
                return null
            }
            return when {
                PlatformViewFactory::class.java.isAssignableFrom(named) ->
                    named.getDeclaredConstructor().newInstance() as PlatformViewFactory
                View::class.java.isAssignableFrom(named) -> PlatformViewFactory { context, _, _ ->
                    val made = named.getConstructor(Context::class.java).newInstance(context) as View
                    object : PlatformView {
                        override val view = made
                    }
                }
                else -> null
            }
        }
    }
}
