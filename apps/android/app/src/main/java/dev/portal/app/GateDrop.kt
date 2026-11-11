package dev.portal.app

import android.content.ClipDescription
import android.content.Context
import android.net.Uri
import android.view.DragEvent
import java.io.File

/** Turns a drop on the gate into items Portal can send. */
object GateDrop {
    /** What a drag carries, decided from its description before the drop. */
    enum class Kind { Text, Files, Unsupported }

    /** MIME type launchers use for app icons and shortcuts. Never sent. */
    private const val MIME_INTENT = "text/vnd.android.intent"

    fun kind(description: ClipDescription?): Kind {
        if (description == null || description.mimeTypeCount == 0) return Kind.Unsupported
        val types = (0 until description.mimeTypeCount).map { description.getMimeType(it) }
        if (types.all { it == MIME_INTENT }) return Kind.Unsupported
        val files = types.any {
            it != MIME_INTENT && it != ClipDescription.MIMETYPE_TEXT_PLAIN &&
                it != ClipDescription.MIMETYPE_TEXT_HTML && it != ClipDescription.MIMETYPE_TEXT_URILIST
        }
        return if (files) Kind.Files else Kind.Text
    }

    /**
     * Reads the drop. Links and text are kept as text. Files are copied into
     * `outgoing/` right away, because the read grant from the source app only
     * lasts while the receiving Activity holds it. App icons/shortcuts
     * (launch intents) are never turned into text.
     */
    fun extract(context: Context, event: DragEvent): List<SharedItem> {
        val clip = event.clipData ?: return emptyList()
        val out = mutableListOf<SharedItem>()
        for (i in 0 until clip.itemCount) {
            val item = clip.getItemAt(i)
            val uri = item.uri ?: item.intent?.let { intentUri(it) }
            when {
                uri != null && (uri.scheme == "http" || uri.scheme == "https") ->
                    out += SharedItem.Link(uri.toString())
                uri != null && (uri.scheme == "content" || uri.scheme == "file") ->
                    copyToOutgoing(context, uri, clip.description)?.let { out += it }
                item.intent != null -> {} // an app icon or shortcut: nothing to send
                item.text != null && item.text.isNotBlank() ->
                    out += ShareIntentParser.classifyText(item.text.toString(), null)
                item.htmlText != null ->
                    android.text.Html.fromHtml(item.htmlText, 0).toString().takeIf { it.isNotBlank() }
                        ?.let { out += ShareIntentParser.classifyText(it, null) }
            }
        }
        return out.take(ShareIntentParser.MAX_ITEMS)
    }

    private fun intentUri(intent: android.content.Intent): Uri? {
        @Suppress("DEPRECATION")
        val stream = intent.getParcelableExtra<Uri>(android.content.Intent.EXTRA_STREAM)
        return stream ?: intent.data?.takeIf { it.scheme == "content" || it.scheme == "http" || it.scheme == "https" }
    }

    /** Copies a dropped file into app storage; null if it cannot be read. */
    private fun copyToOutgoing(context: Context, uri: Uri, description: ClipDescription): SharedItem.Content? {
        val described = ShareIntentParser.describe(uri, context.contentResolver, description.getMimeType(0))
        val dir = outgoingDir(context)
        val name = described.displayName.replace('/', '_').replace('\\', '_').ifBlank { "dropped" }
        val target = uniqueFile(dir, name)
        return runCatching {
            context.contentResolver.openInputStream(uri)!!.use { input ->
                target.outputStream().use { input.copyTo(it) }
            }
            SharedItem.Content(Uri.fromFile(target), name, target.length(), described.mimeType)
        }.onFailure { target.delete() }.getOrNull()
    }

    fun outgoingDir(context: Context): File = File(context.cacheDir, "outgoing").apply { mkdirs() }

    /** Drops copies older than a day (transfers finish long before that). */
    fun cleanOutgoing(context: Context) {
        val cutoff = System.currentTimeMillis() - 24 * 3600 * 1000L
        outgoingDir(context).listFiles()?.filter { it.lastModified() < cutoff }?.forEach { it.delete() }
    }

    private fun uniqueFile(dir: File, name: String): File {
        var candidate = File(dir, name)
        var n = 1
        while (candidate.exists()) {
            val dot = name.lastIndexOf('.')
            val stem = if (dot > 0) name.substring(0, dot) else name
            val ext = if (dot > 0) name.substring(dot) else ""
            candidate = File(dir, "$stem ($n)$ext")
            n++
        }
        return candidate
    }
}
