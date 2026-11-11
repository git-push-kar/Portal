package dev.portal.app

import android.content.ContentResolver
import java.io.InputStream
import uniffi.portal_uniffi.FfiException
import uniffi.portal_uniffi.FfiItemSource
import uniffi.portal_uniffi.FfiReader

/**
 * Streams a shared `content://` item to the Rust core without copying it into
 * app storage. The core opens it twice: once to fingerprint, once to send.
 */
class ContentUriSource(
    private val resolver: ContentResolver,
    private val item: SharedItem.Content,
) : FfiItemSource {
    override fun name(): String = item.displayName.replace('/', '_').replace('\\', '_')

    override fun size(): ULong {
        item.sizeBytes?.let { return it.toULong() }
        // Some providers do not report a size; measure it once.
        return try {
            resolver.openInputStream(item.uri)?.use { stream ->
                var total = 0L
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = stream.read(buf)
                    if (n < 0) break
                    total += n
                }
                total.toULong()
            } ?: throw FfiException.Channel(detail = "cannot open ${name()}")
        } catch (e: FfiException) {
            throw e
        } catch (e: Exception) {
            throw FfiException.Channel(detail = "cannot read ${name()}: ${e.javaClass.simpleName}")
        }
    }

    override fun mime(): String? = item.mimeType

    override fun open(): FfiReader {
        val stream = try {
            resolver.openInputStream(item.uri)
        } catch (e: Exception) {
            throw FfiException.Channel(detail = "cannot open ${name()}: ${e.javaClass.simpleName}")
        } ?: throw FfiException.Channel(detail = "cannot open ${name()}")
        return StreamReader(stream)
    }

    private class StreamReader(private val stream: InputStream) : FfiReader {
        override fun read(max: UInt): ByteArray {
            val buf = ByteArray(max.toInt().coerceIn(1, 256 * 1024))
            val n = try {
                stream.read(buf)
            } catch (e: Exception) {
                throw FfiException.Channel(detail = "read failed: ${e.javaClass.simpleName}")
            }
            return if (n <= 0) ByteArray(0) else buf.copyOf(n)
        }

        override fun release() {
            runCatching { stream.close() }
        }
    }
}
