package dev.incular

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.os.ext.SdkExtensions
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.FileNotFoundException
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap

/**
 * Pickers and documents for `shell/files.rs`. The intents are made on the main thread; the rest
 * asks other apps and may take long, so Rust calls it from others.
 *
 * Lists cross as one string with [SEPARATOR] between the values, which no name contains.
 */
internal object Files {
    private const val SEPARATOR = "\u0000"
    /** Providers keep a name as it is with this type. */
    private const val UNKNOWN_TYPE = "application/octet-stream"
    /** How often and after how many milliseconds to ask again for a folder that is loading. */
    private const val LOADING_TRIES = 40
    private const val LOADING_PAUSE = 500L

    /** What apps call files whose type Android has under one name only. */
    private val otherTypes = mapOf(
        "csv" to listOf("text/csv", "application/csv"),
        "rtf" to listOf("application/rtf"),
        "xml" to listOf("application/xml"),
    )

    private fun split(list: String) = list.split(SEPARATOR).filter { it.isNotEmpty() }

    /** Offers the files of [extensions] and [mimeTypes], or all if Android does not know one. */
    @JvmStatic fun openIntent(extensions: String, mimeTypes: String, many: Boolean): Intent {
        val asked = split(extensions)
        val known = asked.map { MimeTypeMap.getSingleton().getMimeTypeFromExtension(it) }
        val others = asked.flatMap { otherTypes[it].orEmpty() }
        val types = if (null in known) emptyList() else (known.filterNotNull() + others + split(mimeTypes)).distinct()
        return Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(types.singleOrNull() ?: "*/*")
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, many)
            .apply { if (types.size > 1) putExtra(Intent.EXTRA_MIME_TYPES, types.toTypedArray()) }
    }

    /** The photo picker, or on systems without it the pictures among the documents. */
    @JvmStatic fun photosIntent(many: Boolean): Intent {
        val hasPicker = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ||
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            SdkExtensions.getExtensionVersion(Build.VERSION_CODES.R) >= 2
        if (!hasPicker) return openIntent("", "image/*", many)
        return Intent(MediaStore.ACTION_PICK_IMAGES)
            .setType("image/*")
            .apply { if (many) putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, MediaStore.getPickImagesMaxLimit()) }
    }

    @JvmStatic fun saveIntent(name: String): Intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
        .addCategory(Intent.CATEGORY_OPENABLE)
        .setType(typeOf(name))
        .putExtra(Intent.EXTRA_TITLE, name)

    @JvmStatic fun folderIntent(): Intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)

    /** The addresses in the result of one of these intents. */
    @JvmStatic fun picked(data: Intent): String {
        val clip = data.clipData
        val many = if (clip == null) emptyList() else (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
        return many.ifEmpty { listOfNotNull(data.data) }.joinToString(SEPARATOR)
    }

    /** The name of a file and its size, which is empty when the other app does not tell. */
    @JvmStatic fun describe(context: Context, address: String): String {
        val uri = Uri.parse(address)
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val row = context.contentResolver.query(uri, columns, null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) to (if (it.isNull(1)) null else it.getLong(1)) else null
        }
        return listOf(row?.first ?: uri.lastPathSegment.orEmpty(), row?.second ?: "").joinToString(SEPARATOR)
    }

    /**
     * Rust uses a duplicate of the descriptor and calls [finish] or [fail] in the end. The app that
     * the file belongs to waits for that before it uploads what was written, and says there what
     * went wrong with a download. Detaching the descriptor would tell it at once that all is done.
     */
    @JvmStatic fun open(context: Context, address: String, mode: String): ParcelFileDescriptor =
        context.contentResolver.openFileDescriptor(Uri.parse(address), mode) ?: throw FileNotFoundException(address)

    /** Throws what the other app has against the file. */
    @JvmStatic fun check(file: ParcelFileDescriptor) = file.checkError()

    @JvmStatic fun finish(file: ParcelFileDescriptor) = file.use { it.checkError() }

    @JvmStatic fun fail(file: ParcelFileDescriptor) = file.closeWithError("the app could not write the file")

    @JvmStatic fun treeName(context: Context, tree: String): String {
        val uri = Uri.parse(tree)
        val root = DocumentsContract.buildDocumentUriUsingTree(uri, DocumentsContract.getTreeDocumentId(uri))
        return describe(context, root.toString()).substringBefore(SEPARATOR)
    }

    /** The address of the file at [path], or null. */
    @JvmStatic fun findInTree(context: Context, tree: String, path: String): String? =
        Tree(context, tree).run { find(path)?.takeUnless { it.isFolder }?.let { address(it.id).toString() } }

    /** Like [findInTree], but makes the file and the folders it is in. */
    @JvmStatic fun createInTree(context: Context, tree: String, path: String): String =
        // Two calls could each make the same folder, which Android would name differently.
        synchronized(creating.getOrPut(tree) { Any() }) {
            Tree(context, tree).run { address(create(path)).toString() }
        }

    private val creating = ConcurrentHashMap<String, Any>()

    /** Of each document the name, `d` for a folder, and the size or nothing. */
    @JvmStatic fun listTree(context: Context, tree: String, path: String): String = Tree(context, tree).run {
        val folder = find(path)?.takeIf { it.isFolder } ?: return ""
        children(folder.id).joinToString(SEPARATOR) { child ->
            listOf(child.name, if (child.isFolder) "d" else "", child.size ?: "").joinToString(SEPARATOR)
        }
    }

    @JvmStatic fun removeFromTree(context: Context, tree: String, path: String) {
        Tree(context, tree).run {
            val document = find(path) ?: return
            if (!DocumentsContract.deleteDocument(resolver, address(document.id))) throw FileNotFoundException(path)
        }
    }

    /** The type that lets a provider keep the extension of [name]. */
    private fun typeOf(name: String): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
            ?: UNKNOWN_TYPE

    private class Entry(val id: String, val name: String, val isFolder: Boolean, val size: Long?)

    /** Android finds documents by its own IDs only, so a path takes a list for each name. */
    private class Tree(context: Context, tree: String) {
        val resolver = context.contentResolver
        private val tree = Uri.parse(tree)
        private val root = Entry(DocumentsContract.getTreeDocumentId(this.tree), "", true, null)

        fun address(id: String): Uri = DocumentsContract.buildDocumentUriUsingTree(tree, id)

        fun children(folder: String): List<Entry> {
            val columns =
                arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE)
            val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, folder)
            var rows = resolver.query(uri, columns, null, null, null) ?: throw FileNotFoundException(folder)
            // An app that still loads the folder gives what it has. Taking that for all of it would
            // make copies of files that are there.
            var tries = 0
            while (rows.extras.getBoolean(DocumentsContract.EXTRA_LOADING)) {
                rows.close()
                if (++tries > LOADING_TRIES) throw IOException("the folder is still loading")
                Thread.sleep(LOADING_PAUSE)
                rows = resolver.query(uri, columns, null, null, null) ?: throw FileNotFoundException(folder)
            }
            return rows.use {
                generateSequence { if (it.moveToNext()) it else null }.map { row ->
                    val isFolder = row.getString(2) == Document.MIME_TYPE_DIR
                    val size = if (isFolder || row.isNull(3)) null else row.getLong(3)
                    Entry(row.getString(0), row.getString(1).orEmpty(), isFolder, size)
                }.toList()
            }
        }

        private fun child(folder: Entry, name: String): Entry? =
            if (folder.isFolder) children(folder.id).find { it.name == name } else null

        fun find(path: String): Entry? =
            path.split('/').filter { it.isNotEmpty() }.fold(root as Entry?) { folder, name ->
                folder?.let { child(it, name) }
            }

        fun create(path: String): String {
            val names = path.split('/')
            var folder = root
            for (name in names.dropLast(1)) {
                folder = child(folder, name)
                    ?: Entry(make(folder, Document.MIME_TYPE_DIR, name), name, true, null)
                if (!folder.isFolder) throw FileNotFoundException("$name is not a folder")
            }
            val name = names.last()
            val earlier = child(folder, name) ?: return make(folder, typeOf(name), name)
            if (earlier.isFolder) throw FileNotFoundException("$name is a folder")
            return earlier.id
        }

        private fun make(folder: Entry, type: String, name: String): String {
            val made = DocumentsContract.createDocument(resolver, address(folder.id), type, name)
                ?: throw FileNotFoundException(name)
            val kept = resolver.query(made, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            }
            // The app could not find it again, and each write would make one more.
            if (kept != null && kept != name) {
                DocumentsContract.deleteDocument(resolver, made)
                throw IOException("the folder cannot have a file named `$name`, only `$kept`")
            }
            return DocumentsContract.getDocumentId(made)
        }
    }
}
