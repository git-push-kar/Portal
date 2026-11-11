package dev.portal.app

import android.content.Context
import android.view.DragEvent

/** Turns a drop on the gate into items Portal can send. */
object GateDrop {
    fun extract(context: Context, event: DragEvent): List<SharedItem> {
        val clip = event.clipData ?: return emptyList()
        val out = mutableListOf<SharedItem>()
        for (i in 0 until clip.itemCount) {
            val item = clip.getItemAt(i)
            val uri = item.uri
            when {
                uri != null && (uri.scheme == "http" || uri.scheme == "https") ->
                    out += SharedItem.Link(uri.toString())
                uri != null && uri.scheme == "content" ->
                    out += ShareIntentParser.describe(uri, context.contentResolver, clip.description.getMimeType(0))
                else -> {
                    val text = item.text?.toString() ?: item.coerceToText(context)?.toString()
                    if (!text.isNullOrBlank()) out += ShareIntentParser.classifyText(text, null)
                }
            }
        }
        return out.take(ShareIntentParser.MAX_ITEMS)
    }
}
