package dev.incular

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.ContentResolver
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.system.Os
import android.text.Html
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.file.Files
import java.nio.file.LinkOption
import java.util.UUID

/**
 * The clipboard for `src/shell/clipboard.rs`, on any thread. Images and files cross between apps
 * as `content:` addresses: this copies what those of other apps lead to, and [ClipboardProvider]
 * serves the app's own.
 */
internal object SystemClipboard {
    /** What `read` and `write` in `clipboard.rs` take and return. */
    private const val TEXT = 1
    private const val HTML = 2
    private const val IMAGE = 4
    private const val FILES = 8

    /** What a pasted image may take in memory, so that a crafted one cannot end the app. */
    private const val MAX_IMAGE_BYTES = 512L * 1024 * 1024

    private fun manager(context: Context) = context.getSystemService(ClipboardManager::class.java)

    /**
     * Makes the manager on the main thread. Before Android 9 no other thread could be the first
     * to ask for it; [context] keeps it for them.
     */
    @JvmStatic fun prepare(context: Context) {
        manager(context)
    }

    /** Checks without reading, which Android 12 and later would announce. */
    @JvmStatic fun hasText(context: Context): Boolean {
        val clipboard = manager(context) ?: return false
        return clipboard.hasPrimaryClip() && clipboard.primaryClipDescription?.hasMimeType("text/*") == true
    }

    /**
     * The text, the HTML, a [Bitmap] and an array of paths, each null unless [formats] asks for it
     * and the clipboard has it. Null for an empty clipboard, which it is for apps in the background.
     * Throws only if it could read none of them.
     */
    @JvmStatic fun read(context: Context, formats: Int): Array<Any?>? {
        val clip = manager(context)?.primaryClip ?: return null
        val items = (0 until clip.itemCount).map(clip::getItemAt)
        val uris = items.mapNotNull { it.uri }.filter { isReadable(context, it) }
        val resolver = context.contentResolver
        var failure: Exception? = null
        fun <T> attempt(format: Int, read: () -> T?): T? {
            if (formats and format == 0) return null
            return try {
                read()
            } catch (error: Exception) {
                failure = failure ?: error
                null
            }
        }
        val found = arrayOf<Any?>(
            attempt(TEXT) { items.firstNotNullOfOrNull { text(context, it) } },
            attempt(HTML) { items.firstNotNullOfOrNull { it.htmlText } },
            attempt(IMAGE) {
                uris.firstOrNull { resolver.getType(it)?.startsWith("image/") == true }?.let { decode(resolver, it) }
            },
            attempt(FILES) { if (uris.isEmpty()) null else copyAll(context, uris) },
        )
        failure?.let { if (found.all { value -> value == null }) throw it }
        return found
    }

    /**
     * Whether [uri] leads to contents that the app may take from a clip. Any app can write one, and
     * this app opens the address with its own rights. So an address of a file, or of a provider of
     * this app, could make it hand out its private files; only its own copies are fine.
     */
    private fun isReadable(context: Context, uri: Uri): Boolean {
        if (uri.scheme != ContentResolver.SCHEME_CONTENT) return false
        // The number of another user may stand before it.
        val authority = uri.authority?.substringAfterLast('@') ?: return false
        return authority == ClipboardProvider.authority(context) ||
            context.packageManager.resolveContentProvider(authority, 0)?.packageName != context.packageName
    }

    /** Addresses whose contents, not the address, `coerceToText` would give. */
    private val opened =
        setOf(ContentResolver.SCHEME_CONTENT, ContentResolver.SCHEME_FILE, ContentResolver.SCHEME_ANDROID_RESOURCE)

    /** The text of [item], or null if it has none that the app may read. */
    fun text(context: Context, item: ClipData.Item): String? {
        item.text?.let { return it.toString() }
        val uri = item.uri ?: return item.coerceToText(context).toString().ifEmpty { null }
        val isText = uri.scheme !in opened ||
            (isReadable(context, uri) && context.contentResolver.getType(uri)?.startsWith("text/") == true)
        return if (isText) item.coerceToText(context).toString() else null
    }

    private fun checkSize(width: Int, height: Int) {
        if (width.toLong() * height * 4 > MAX_IMAGE_BYTES) throw IOException("the image is too large: $width x $height")
    }

    private fun decode(resolver: ContentResolver, uri: Uri): Bitmap? {
        val image = if (Build.VERSION.SDK_INT >= 28) {
            // Turns photos upright too.
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri)) { decoder, info, _ ->
                checkSize(info.size.width, info.size.height)
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                decoder.isUnpremultipliedRequired = true
                decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB))
            }
        } else {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
            checkSize(bounds.outWidth, bounds.outHeight)
            val options = BitmapFactory.Options().apply { inPremultiplied = false }
            resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) } ?: return null
        }
        return if (image.config == Bitmap.Config.ARGB_8888) image else image.copy(Bitmap.Config.ARGB_8888, false)
    }

    /** All of them or none: a shorter list would hide that a file is missing. */
    private fun copyAll(context: Context, uris: List<Uri>): Array<String> {
        val copies = mutableListOf<String>()
        try {
            uris.mapTo(copies) { copy(context, it) }
        } catch (error: Exception) {
            copies.forEach { File(it).parentFile?.let(::remove) }
            throw error
        }
        return copies.toTypedArray()
    }

    /** Puts what this returns under a directory of its own, so that it keeps its name. */
    private fun copy(context: Context, uri: Uri): String {
        val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: uri.lastPathSegment
        // Another app chose the name.
        val safe = File(name.orEmpty()).name.takeUnless { it.isEmpty() || it == "." || it == ".." } ?: "file"
        val file = File(newDirectory(received(context)), safe)
        val source = context.contentResolver.openInputStream(uri) ?: throw FileNotFoundException(uri.toString())
        try {
            source.use { input -> file.outputStream().use { input.copyTo(it) } }
        } catch (error: Exception) {
            file.parentFile?.let(::remove)
            throw error
        }
        return file.path
    }

    /**
     * Replaces the clipboard with one item that holds the text, the HTML and the image, whose
     * pixels are RGBA and not premultiplied, and one item for each path. Returns what it wrote.
     */
    @JvmStatic fun write(
        context: Context,
        text: String?,
        html: String?,
        pixels: ByteBuffer?,
        width: Int,
        height: Int,
        files: Array<String>?,
    ): Int {
        val clipboard = manager(context) ?: return 0
        val directory = if (pixels != null || files != null) startWriting(context) else null
        try {
            val (clip, written) = clip(context, directory, text, html, pixels, width, height, files) ?: return 0
            synchronized(writing) {
                clipboard.setPrimaryClip(clip)
                // Nothing leads to what earlier copies left.
                val kept = writing + setOfNotNull(directory)
                ClipboardProvider.root(context).listFiles()?.filter { it !in kept }?.forEach(::remove)
            }
            return written
        } catch (error: Exception) {
            directory?.let(::remove)
            throw error
        } finally {
            directory?.let { synchronized(writing) { writing.remove(it) } }
        }
    }

    /** Directories of clips that other threads are still making. */
    private val writing = mutableSetOf<File>()

    private fun startWriting(context: Context): File = synchronized(writing) {
        newDirectory(ClipboardProvider.root(context)).also(writing::add)
    }

    /** The clip and what is in it, or null for nothing. */
    private fun clip(
        context: Context,
        directory: File?,
        text: String?,
        html: String?,
        pixels: ByteBuffer?,
        width: Int,
        height: Int,
        files: Array<String>?,
    ): Pair<ClipData, Int>? {
        var written = 0
        val types = mutableListOf<String>()
        val items = mutableListOf<ClipData.Item>()
        val image = pixels?.let {
            written = written or IMAGE
            types += "image/png"
            ClipboardProvider.uri(context, writePng(directory!!, it, width, height))
        }
        if (text != null || html != null || image != null) {
            // Android demands a plain version of HTML.
            val plain = text ?: html?.let(::plainText)
            if (plain != null) types.add(0, ClipDescription.MIMETYPE_TEXT_PLAIN)
            if (html != null) types.add(0, ClipDescription.MIMETYPE_TEXT_HTML)
            if (text != null) written = written or TEXT
            if (html != null) written = written or HTML
            items += ClipData.Item(plain, html, null, image)
        }
        if (files != null) {
            written = written or FILES
            files.forEachIndexed { index, path ->
                val uri = ClipboardProvider.uri(context, link(directory!!, index, File(path)))
                types += context.contentResolver.getType(uri) ?: "application/octet-stream"
                items += ClipData.Item(uri)
            }
        }
        if (items.isEmpty()) return null
        val clip = ClipData(ClipDescription(null, types.distinct().toTypedArray()), items[0])
        items.drop(1).forEach(clip::addItem)
        return clip to written
    }

    /** Unlike `deleteRecursively`, does not follow a copied file's link into the app's folders. */
    private fun remove(file: File) {
        if (Files.isDirectory(file.toPath(), LinkOption.NOFOLLOW_LINKS)) file.listFiles()?.forEach(::remove)
        file.delete()
    }

    private fun plainText(html: String): CharSequence = Html.fromHtml(html, Html.FROM_HTML_MODE_COMPACT).trim()

    private fun writePng(directory: File, pixels: ByteBuffer, width: Int, height: Int): File {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.isPremultiplied = false
        bitmap.copyPixelsFromBuffer(pixels)
        val file = File(directory, "image.png")
        file.outputStream().buffered().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
        bitmap.recycle()
        return file
    }

    /** A link needs no copy of a large file and, unlike a table in memory, outlives the process. */
    private fun link(directory: File, index: Int, source: File): File {
        if (!source.isFile) throw FileNotFoundException("$source is not a file")
        // Two of them may have the same name.
        val link = File(File(directory, index.toString()).apply { mkdirs() }, source.name)
        Os.symlink(source.absolutePath, link.path)
        return link
    }

    private var emptied = false

    /** Copies for the app, without those an earlier process left. */
    @Synchronized private fun received(context: Context): File {
        val root = File(context.cacheDir, "incular-clipboard/received")
        if (!emptied) remove(root)
        emptied = true
        return root
    }

    private fun newDirectory(parent: File): File =
        File(parent, UUID.randomUUID().toString()).apply { mkdirs() }

    /** When the clip the app last heard of was copied; null while nobody listens. */
    private var heardOf: Long? = null

    /** Main thread, like the two below. */
    @JvmStatic fun watch(context: Context): Boolean {
        val clipboard = manager(context) ?: return false
        heardOf = copiedAt(context)
        clipboard.addPrimaryClipChangedListener {
            heardOf = copiedAt(context)
            IncularNative.nativeClipboardChanged()
        }
        return true
    }

    /** The app is in front again. Since Android 10 it does not hear what others copied meanwhile. */
    fun check(context: Context) {
        val before = heardOf ?: return
        val now = copiedAt(context)
        heardOf = now
        if (now != before) IncularNative.nativeClipboardChanged()
    }

    /** Android does not announce this as a read. */
    private fun copiedAt(context: Context): Long =
        manager(context)?.primaryClipDescription?.timestamp ?: 0
}
