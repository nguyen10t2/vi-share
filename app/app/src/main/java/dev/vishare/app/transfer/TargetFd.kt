package dev.vishare.app.transfer

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import java.io.File

private const val DEST_DIR = "ViShare"

/** FD đích bàn giao cho Rust + đường dẫn hiển thị; [commit] chốt khi nhận xong,
 *  [discard] xoá file dở khi phiên bị huỷ giữa chừng. */
data class TargetFd(
    val fd: Int,
    /** Đường dẫn hiển thị — gọi **sau** [commit] vì MediaStore chốt tên lúc đó. */
    val path: () -> String,
    val commit: () -> Unit,
    val discard: () -> Unit,
)

internal fun prepareTarget(context: Context, rawName: String): TargetFd {
    val name = sanitizeFileName(rawName)
    val resolver = context.contentResolver
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, "application/octet-stream")
            put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/$DEST_DIR")
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val uri = requireNotNull(resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)) {
            "MediaStore insert thất bại"
        }
        val fd = requireNotNull(resolver.openFileDescriptor(uri, "w")).detachFd()
        return TargetFd(
            fd = fd,
            // MediaStore tự đổi tên khi trùng ("big (2).bin") và chỉ chốt tên sau khi
            // clear IS_PENDING → đọc lúc commit, không lúc insert.
            path = { "$DEST_DIR/${displayName(resolver, uri) ?: name}" },
            commit = {
                resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            },
            discard = { resolver.delete(uri, null, null) },
        )
    }
    // API 26–28: ghi thẳng vào Download/ViShare (cần WRITE_EXTERNAL_STORAGE).
    val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), DEST_DIR)
        .also { it.mkdirs() }
    val file = File(dir, name)
    return TargetFd(openTargetFd(file), path = { file.absolutePath }, commit = {}, discard = { file.delete() })
}

private fun displayName(resolver: android.content.ContentResolver, uri: Uri): String? =
    resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
