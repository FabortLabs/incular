package dev.incular

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.os.Build
import android.util.SparseArray
import android.view.textservice.SentenceSuggestionsInfo
import android.view.textservice.SpellCheckerSession
import android.view.textservice.SuggestionsInfo
import android.view.textservice.TextInfo
import android.view.textservice.TextServicesManager
import java.util.Locale

/**
 * The system's spell checker, other apps' text actions and the share sheet, following Flutter's
 * `SpellCheckPlugin`, `ProcessTextPlugin` and `PlatformPlugin.share`.
 */
internal class TextServices(private val activity: Activity) : SpellCheckerSession.SpellCheckerSessionListener {
    private val manager = activity.getSystemService(TextServicesManager::class.java)
    private var session: SpellCheckerSession? = null
    private var actions = emptyMap<String, ResolveInfo>()
    /** The Rust token of each opened text action, by request code. */
    private val requests = SparseArray<Long>()
    private var nextRequest = 1

    fun close() {
        session?.close()
        session = null
    }

    /** Whether the user has a spell checker on that Flutter supports: from Android 12, Gboard's. */
    fun isSpellCheckerAvailable(): Boolean {
        val manager = manager ?: return false
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return true
        return manager.isSpellCheckerEnabled && manager.enabledSpellCheckerInfos.any { it.packageName == GBOARD }
    }

    /** Starts checking [text]; the answer goes to `nativeSpellingResults`. */
    fun checkSpelling(locale: String, text: String): Boolean {
        // An app that names no language ("und") gets the phone's.
        val language = Locale.forLanguageTag(locale).takeIf { it.language.isNotEmpty() } ?: Locale.getDefault()
        val session = session
            ?: manager?.newSpellCheckerSession(null, language, this, true)?.also { session = it }
            ?: return false
        session.getSentenceSuggestions(arrayOf(TextInfo(text)), MAX_SUGGESTIONS)
        return true
    }

    override fun onGetSentenceSuggestions(results: Array<out SentenceSuggestionsInfo?>) {
        IncularNative.nativeSpellingResults(results.firstOrNull()?.let(::encode).orEmpty())
    }

    @Deprecated("Android calls onGetSentenceSuggestions instead")
    override fun onGetSuggestions(results: Array<out SuggestionsInfo>) {}

    private fun encode(sentence: SentenceSuggestionsInfo): String =
        (0 until sentence.suggestionsCount).mapNotNull { at ->
            val word = sentence.getSuggestionsInfoAt(at)
            val suggestions = (0 until word.suggestionsCount).map(word::getSuggestionAt).filter(String::isNotEmpty)
            val start = sentence.getOffsetAt(at)
            suggestions.takeIf { it.isNotEmpty() }
                ?.let { (listOf(start, start + sentence.getLengthAt(at)) + it).joinToString(UNIT) }
        }.joinToString(RECORD)

    /** Tells Rust which text actions the installed apps offer. */
    fun sendProcessTextActions() {
        val manager = activity.packageManager
        val query = Intent(Intent.ACTION_PROCESS_TEXT).setType(TEXT)
        val found = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            manager.queryIntentActivities(query, PackageManager.ResolveInfoFlags.of(0))
        } else {
            manager.queryIntentActivities(query, 0)
        }
        actions = found.associateBy { it.activityInfo.name }
        IncularNative.nativeProcessTextActions(
            actions.entries.joinToString(RECORD) { (id, info) -> id + UNIT + info.loadLabel(manager) },
        )
    }

    /** Opens the app behind the action [id] with [text]. */
    @Suppress("DEPRECATION")
    fun processText(token: Long, id: String, text: String, readOnly: Boolean) {
        val target = actions[id]?.activityInfo
        val request = nextRequest++
        requests.put(request, token)
        try {
            if (target == null) throw ActivityNotFoundException(id)
            activity.startActivityForResult(
                Intent(Intent.ACTION_PROCESS_TEXT)
                    .setClassName(target.packageName, target.name)
                    .setType(TEXT)
                    .putExtra(Intent.EXTRA_PROCESS_TEXT, text)
                    .putExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, readOnly),
                request,
            )
        } catch (_: RuntimeException) {
            // The app is gone, or does not let others open it.
            requests.remove(request)
            IncularNative.nativeProcessTextResult(token, false, null)
        }
    }

    /** Takes the answer of an app opened by [processText]; false when it is not one. */
    fun onActivityResult(request: Int, result: Int, data: Intent?): Boolean {
        val token = requests.get(request) ?: return false
        requests.remove(request)
        val text = data?.takeIf { result == Activity.RESULT_OK }?.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)
        IncularNative.nativeProcessTextResult(token, true, text?.toString())
        return true
    }

    fun share(text: String) {
        val send = Intent(Intent.ACTION_SEND).setType(TEXT).putExtra(Intent.EXTRA_TEXT, text)
        activity.startActivity(Intent.createChooser(send, null))
    }

    private companion object {
        const val GBOARD = "com.google.android.inputmethod.latin"
        const val MAX_SUGGESTIONS = 5
        const val TEXT = "text/plain"

        /** The separators `activity_reports.rs` splits at. */
        const val UNIT = "\u001f"
        const val RECORD = "\u001e"
    }
}
