package dev.portal.app

import android.content.ClipData
import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns

/**
 * One thing another app handed to Portal through the Share sheet.
 *
 * Only metadata is read here. File contents are opened later by the transfer
 * engine, through the URI grant, and never copied into app storage first.
 */
sealed interface SharedItem {
    data class Content(
        val uri: Uri,
        val displayName: String,
        val sizeBytes: Long?,
        val mimeType: String?,
    ) : SharedItem

    data class Link(val url: String) : SharedItem

    data class Text(val text: String, val subject: String?) : SharedItem
}

object ShareIntentParser {
    /** Upper bound so a hostile sender cannot make us enumerate unbounded URIs. */
    const val MAX_ITEMS = 500
    private const val MAX_TEXT_CHARS = 1_000_000

    fun parse(intent: Intent, resolver: ContentResolver): List<SharedItem> {
        val action = intent.action
        if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) {
            return emptyList()
        }

        val uris = LinkedHashSet<Uri>()
        when (action) {
            Intent.ACTION_SEND -> intent.streamExtra()?.let(uris::add)
            Intent.ACTION_SEND_MULTIPLE -> intent.streamListExtra().forEach(uris::add)
        }
        // Many senders put the grant on ClipData rather than EXTRA_STREAM.
        intent.clipData?.let { clip ->
            for (i in 0 until clip.itemCount) clip.getItemAt(i).uri?.let(uris::add)
        }

        val items = mutableListOf<SharedItem>()
        uris.asSequence()
            .filter { it.scheme == ContentResolver.SCHEME_CONTENT }
            .take(MAX_ITEMS)
            .mapTo(items) { describe(it, resolver, intent.type) }

        if (uris.isEmpty()) {
            val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
                ?: intent.clipData?.firstText()
            if (!text.isNullOrBlank()) {
                val bounded = text.take(MAX_TEXT_CHARS)
                items += classifyText(bounded, intent.getStringExtra(Intent.EXTRA_SUBJECT))
            }
        }
        return items
    }

    fun describe(uri: Uri, resolver: ContentResolver, fallbackType: String?): SharedItem.Content {
        var name: String? = null
        var size: Long? = null
        runCatching {
            resolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                null, null, null,
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (nameIdx >= 0 && !cursor.isNull(nameIdx)) name = cursor.getString(nameIdx)
                    if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) size = cursor.getLong(sizeIdx)
                }
            }
        }
        val mime = runCatching { resolver.getType(uri) }.getOrNull()
            ?.takeIf { it != "*/*" } ?: fallbackType?.takeIf { '*' !in it }
        return SharedItem.Content(
            uri = uri,
            // The name comes from another app; it is display-only here and is
            // sanitized by the core before it ever becomes a path. Providers
            // that hide the name get "<last segment>.<extension for MIME>".
            displayName = name ?: fallbackName(uri, mime),
            sizeBytes = size?.takeIf { it >= 0 },
            mimeType = mime,
        )
    }

    /** A single http(s) URL becomes a link; anything else is text. */
    fun classifyText(text: String, subject: String?): SharedItem {
        val bounded = text.take(MAX_TEXT_CHARS)
        return asLink(bounded) ?: SharedItem.Text(bounded, subject)
    }

    private fun fallbackName(uri: Uri, mime: String?): String {
        val base = uri.lastPathSegment?.substringAfterLast('/')?.takeIf { it.isNotBlank() } ?: "shared item"
        if ('.' in base) return base
        val ext = mime?.let { android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
        return if (ext != null) "$base.$ext" else base
    }

    private fun asLink(text: String): SharedItem.Link? {
        val trimmed = text.trim()
        if (trimmed.contains(Regex("\\s"))) return null
        val uri = runCatching { Uri.parse(trimmed) }.getOrNull() ?: return null
        return if (uri.scheme == "http" || uri.scheme == "https") SharedItem.Link(trimmed) else null
    }

    private fun ClipData.firstText(): String? =
        (0 until itemCount).firstNotNullOfOrNull { getItemAt(it).text?.toString() }

    @Suppress("DEPRECATION")
    private fun Intent.streamExtra(): Uri? =
        if (Build.VERSION.SDK_INT >= 33) {
            getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            getParcelableExtra(Intent.EXTRA_STREAM)
        }

    @Suppress("DEPRECATION")
    private fun Intent.streamListExtra(): List<Uri> =
        if (Build.VERSION.SDK_INT >= 33) {
            getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
        } else {
            getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
        }
}
