package dev.incular

import android.app.Activity
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import java.io.File

/** Opens the share sheet for `src/shell/share.rs`. */
internal object ShareSheet {
    /** Where that file writes contents that have no path. */
    @JvmStatic fun folder(context: Context): String = ClipboardProvider.sharedRoot(context).path

    /** Main thread. */
    @JvmStatic fun open(activity: Activity, title: String?, text: String?, paths: Array<String>) {
        val uris = uris(activity, paths.map(::File))
        val action = if (uris.size > 1) Intent.ACTION_SEND_MULTIPLE else Intent.ACTION_SEND
        val send = Intent(action).setType(type(activity, uris))
        text?.let { send.putExtra(Intent.EXTRA_TEXT, it) }
        title?.let { send.putExtra(Intent.EXTRA_SUBJECT, it).putExtra(Intent.EXTRA_TITLE, it) }
        when (uris.size) {
            0 -> {}
            1 -> send.putExtra(Intent.EXTRA_STREAM, uris[0])
            else -> send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        }
        if (uris.isNotEmpty()) {
            // Android lets the chosen app read what is in the clip, and the sheet show it.
            send.clipData = ClipData.newUri(activity.contentResolver, title, uris[0]).apply {
                uris.drop(1).forEach { addItem(ClipData.Item(it)) }
            }
            send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        activity.startActivity(Intent.createChooser(send, title))
    }

    /** Files from [folder] are there already. The others get a link to them there. */
    private fun uris(context: Context, files: List<File>): List<Uri> {
        val root = ClipboardProvider.sharedRoot(context)
        val directory by lazy { SystemClipboard.newDirectory(root) }
        return files.mapIndexed { index, file ->
            val served = if (file.startsWith(root)) file else SystemClipboard.link(directory, index, file)
            ClipboardProvider.uri(context, served)
        }
    }

    /** What all files have in common: their type, its first half, or nothing. */
    private fun type(context: Context, uris: List<Uri>): String {
        val types = uris.map { context.contentResolver.getType(it) ?: "application/octet-stream" }.distinct()
        val kinds = types.map { it.substringBefore('/') }.distinct()
        return when {
            types.isEmpty() -> "text/plain"
            types.size == 1 -> types[0]
            kinds.size == 1 -> "${kinds[0]}/*"
            else -> "*/*"
        }
    }
}
