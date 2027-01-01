package dev.incular

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.File
import java.io.FileNotFoundException

/**
 * Gives other apps the images and files this one copied or shares. Android lets an app read an
 * address once the user pastes it there or picks that app; the provider is not exported otherwise.
 */
class ClipboardProvider : ContentProvider() {
    internal companion object {
        private const val COPIED = "copied"
        private const val SHARED = "shared"

        private fun base(context: Context) = File(context.cacheDir, "incular-clipboard")

        fun root(context: Context) = File(base(context), COPIED)

        /** Like [root], for [ShareSheet]. A later copy leaves it alone. */
        fun sharedRoot(context: Context) = File(base(context), SHARED)

        fun authority(context: Context) = "${context.packageName}.incular.clipboard"

        /** The address of a [file] under [root] or [sharedRoot]. */
        fun uri(context: Context, file: File): Uri {
            val authority = authority(context)
            checkNotNull(context.packageManager.resolveContentProvider(authority, 0)) {
                "AndroidManifest.xml lacks the provider dev.incular.ClipboardProvider for $authority"
            }
            val builder = Uri.Builder().scheme("content").authority(authority)
            file.relativeTo(base(context)).invariantSeparatorsPath.split('/').forEach(builder::appendPath)
            return builder.build()
        }
    }

    private fun file(uri: Uri): File {
        val context = context ?: throw FileNotFoundException()
        val segments = uri.pathSegments
        // A segment may hold an escaped slash.
        if (segments.size < 3 || segments[0] !in setOf(COPIED, SHARED) ||
            segments.any { it == "." || it == ".." || '/' in it }
        ) {
            throw FileNotFoundException(uri.toString())
        }
        return segments.fold(base(context), ::File)
    }

    override fun onCreate(): Boolean = true

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw SecurityException("these files are read-only")
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(uri.lastPathSegment.orEmpty().substringAfterLast('.', "").lowercase())
            ?: "application/octet-stream"

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor {
        val file = file(uri)
        val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val values = columns.map { column ->
            when (column) {
                OpenableColumns.DISPLAY_NAME -> file.name
                OpenableColumns.SIZE -> file.length()
                else -> null
            }
        }
        return MatrixCursor(columns, 1).apply { addRow(values) }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = throw UnsupportedOperationException()

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int =
        throw UnsupportedOperationException()

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int =
        throw UnsupportedOperationException()
}
