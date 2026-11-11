package dev.portal.app

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import java.io.File
import uniffi.portal_uniffi.FfiReceivedItem

data class SavedFile(val name: String, val uri: Uri?, val size: ULong, val risky: Boolean)

/**
 * Moves verified files from app-private staging into the shared Downloads
 * collection through MediaStore, under `Download/Portal/<relative folders>`.
 * No storage permission is needed on API 29+. Files are never opened here.
 */
object Downloads {
    fun publish(context: Context, item: FfiReceivedItem): SavedFile {
        val source = File(item.path)
        val name = item.name.substringAfterLast('/')
        val folder = item.name.substringBeforeLast('/', "")
        val relative = listOf(Environment.DIRECTORY_DOWNLOADS, "Portal", folder)
            .filter { it.isNotEmpty() }
            .joinToString("/")
        val mime = MimeTypeMap.getSingleton()
            .getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
            ?: "application/octet-stream"

        val resolver = context.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, mime)
            put(MediaStore.Downloads.RELATIVE_PATH, relative)
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val uri = runCatching {
            resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
        }.getOrNull()
        if (uri == null) return SavedFile(name, null, item.size, item.risky)

        return try {
            resolver.openOutputStream(uri)?.use { out -> source.inputStream().use { it.copyTo(out) } }
                ?: error("no output stream")
            resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            source.delete()
            SavedFile(name, uri, item.size, item.risky)
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            SavedFile(name, null, item.size, item.risky)
        }
    }
}
