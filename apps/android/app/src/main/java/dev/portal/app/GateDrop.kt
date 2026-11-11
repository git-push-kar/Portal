package dev.portal.app

import android.content.Context
import android.view.DragEvent

/** Turns a drop on the gate into items Portal can send. */
object GateDrop {
    fun extract(context: Context, event: DragEvent): List<SharedItem> {
        val clip = event.clipData ?: return emptyList()
        takeUriPermissions(event)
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

    /**
     * Files dragged from other apps arrive as content URIs that need the
     * drag's read grant. Activities get it from requestDragAndDropPermissions;
     * an overlay has no Activity, so this calls the same platform object
     * directly. If the platform refuses, reading fails cleanly and the user
     * is told to use Share instead.
     */
    private fun takeUriPermissions(event: DragEvent) {
        runCatching {
            val cls = Class.forName("android.view.DragAndDropPermissions")
            val obtain = cls.getDeclaredMethod("obtain", DragEvent::class.java).apply { isAccessible = true }
            val permissions = obtain.invoke(null, event) ?: return
            cls.getDeclaredMethod("takeTransient").apply { isAccessible = true }.invoke(permissions)
        }
    }
}
