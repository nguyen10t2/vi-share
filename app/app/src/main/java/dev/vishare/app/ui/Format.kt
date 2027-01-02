package dev.vishare.app.ui

import java.util.Locale

/**
 * Quy ước hiển thị dung lượng (một chỗ cho cả app):
 * < 1 KB → B · < 1 MB → KB · < 1 GB → MB · ≥ 1 GB → GB, tối đa 3 chữ số thập phân.
 */
fun formatSize(bytes: Long): String {
    if (bytes < 0) return "—"
    val kb = bytes / 1024.0
    val mb = kb / 1024.0
    val gb = mb / 1024.0
    return when {
        bytes < KB -> "$bytes B"
        bytes < MB -> "${formatNumber(kb)} KB"
        bytes < GB -> "${formatNumber(mb)} MB"
        else -> "${formatNumber(gb)} GB"
    }
}

/** Tốc độ truyền: cùng đơn vị với [formatSize] + `/s`. */
fun formatSpeed(bytesPerSecond: Long): String = "${formatSize(bytesPerSecond)}/s"

/** Thời gian truyền: ms / giây / phút. */
fun formatDuration(durationMs: Long): String {
    if (durationMs < 0) return "—"
    if (durationMs < 1_000) return "$durationMs ms"
    val seconds = durationMs / 1000.0
    if (seconds < 60.0) return "${formatNumber(seconds)} s"
    val totalSeconds = durationMs / 1_000
    return "${totalSeconds / 60}m ${totalSeconds % 60}s"
}

private const val KB = 1024L
private const val MB = KB * 1024
private const val GB = MB * 1024

private fun formatNumber(value: Double): String =
    String.format(Locale.US, "%.3f", value).trimEnd('0').trimEnd('.')
