package dev.incular

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.ext.SdkExtensions
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.FileNotFoundException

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

    private fun split(list: String) = list.split(SEPARATOR).filter { it.isNotEmpty() }

    /** Offers the files of [extensions] and [mimeTypes], or all if Android does not know one. */
    @JvmStatic fun openIntent(extensions: String, mimeTypes: String, many: Boolean): Intent {
        val known = split(extensions).map { MimeTypeMap.getSingleton().getMimeTypeFromExtension(it) }
        val types = if (null in known) emptyList() else (known.filterNotNull() + split(mimeTypes)).distinct()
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

    /** A descriptor that Rust closes. */
    @JvmStatic fun openDescriptor(context: Context, address: String, mode: String): Int =
        (context.contentResolver.openFileDescriptor(Uri.parse(address), mode) ?: throw FileNotFoundException(address))
            .detachFd()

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
        Tree(context, tree).run { address(create(path)).toString() }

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
            val rows = resolver.query(uri, columns, null, null, null) ?: throw FileNotFoundException(folder)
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
            return DocumentsContract.getDocumentId(made ?: throw FileNotFoundException(name))
        }
    }
}
