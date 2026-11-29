package dev.vishare.app.ui

import java.util.Locale

/**
 * Quy ước hiển thị dung lượng (một chỗ cho cả app):
 * < 1 KB → B · < 1 MB → KB · < 1 GB → MB · ≥ 1 GB → GB.
 */
fun formatSize(bytes: Long): String {
    if (bytes < 0) return "—"
    val kb = bytes / 1024.0
    val mb = kb / 1024.0
    val gb = mb / 1024.0
    return when {
        bytes < KB -> "$bytes B"
        bytes < MB -> "${oneDecimal(kb)} KB"
        bytes < GB -> "${oneDecimal(mb)} MB"
        else -> "${oneDecimal(gb)} GB"
    }
}

/** Tốc độ truyền: cùng đơn vị với [formatSize] + `/s`. */
fun formatSpeed(bytesPerSecond: Long): String = "${formatSize(bytesPerSecond)}/s"

private const val KB = 1024L
private const val MB = KB * 1024
private const val GB = MB * 1024

private fun oneDecimal(value: Double): String = String.format(Locale.US, "%.1f", value)
