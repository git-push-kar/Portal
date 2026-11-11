package dev.portal.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.net.Uri
import android.util.Size

/** Small previews for notifications: a PDF's first page, or a media thumbnail. */
object Previews {
    private const val WIDTH = 720

    fun load(context: Context, uri: Uri, mime: String?): Bitmap? = runCatching {
        when {
            mime == "application/pdf" -> pdfFirstPage(context, uri)
            mime != null && (mime.startsWith("image/") || mime.startsWith("video/")) ->
                context.contentResolver.loadThumbnail(uri, Size(WIDTH, WIDTH), null)
            else -> null
        }
    }.getOrNull()

    private fun pdfFirstPage(context: Context, uri: Uri): Bitmap? {
        val fd = context.contentResolver.openFileDescriptor(uri, "r") ?: return null
        fd.use { descriptor ->
            PdfRenderer(descriptor).use { renderer ->
                if (renderer.pageCount == 0) return null
                renderer.openPage(0).use { page ->
                    val height = (WIDTH.toFloat() * page.height / page.width).toInt().coerceIn(1, WIDTH * 2)
                    val bitmap = Bitmap.createBitmap(WIDTH, height, Bitmap.Config.ARGB_8888)
                    bitmap.eraseColor(Color.WHITE)
                    page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                    return bitmap
                }
            }
        }
    }
}
