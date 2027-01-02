package dev.vishare.app.transfer

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import java.io.File

private const val DEST_DIR = "ViShare"

/** FD đích bàn giao cho Rust + đường dẫn hiển thị; [commit] chốt khi nhận xong,
 *  [discard] xoá file dở khi phiên bị huỷ giữa chừng. */
data class TargetFd(
    val fd: Int,
    /** Đường dẫn hiển thị — gọi **sau** [commit] vì MediaStore chốt tên lúc đó. */
    val path: () -> String,
    /** File đích còn tồn tại không — true khi không xác định được (giữ entry thay vì gỡ oan). */
    val exists: () -> Boolean,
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
        val fd = try {
            requireNotNull(resolver.openFileDescriptor(uri, "w")).detachFd()
        } catch (error: Exception) {
            resolver.delete(uri, null, null)
            throw error
        }
        return TargetFd(
            fd = fd,
            // MediaStore tự đổi tên khi trùng ("big (2).bin") và chỉ chốt tên sau khi
            // clear IS_PENDING → đọc lúc commit, không lúc insert.
            path = { "$DEST_DIR/${displayName(resolver, uri) ?: name}" },
            exists = {
                runCatching { mediaStoreFileExists(resolver, uri) }.getOrDefault(true)
            },
            commit = {
                check(resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null) == 1) {
                    "Không thể hoàn tất file trong MediaStore"
                }
            },
            discard = { resolver.delete(uri, null, null) },
        )
    }
    // API 26–28: ghi thẳng vào Download/ViShare (cần WRITE_EXTERNAL_STORAGE).
    val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), DEST_DIR)
        .also { it.mkdirs() }
    val (file, fd) = openExclusiveTarget(dir, name)
    return TargetFd(
        fd,
        path = { file.absolutePath },
        exists = { file.exists() },
        commit = {},
        discard = { file.delete() },
    )
}

private fun openExclusiveTarget(dir: File, name: String): Pair<File, Int> {
    val source = File(name)
    val extension = source.extension
    val stem = if (extension.isEmpty()) name else name.dropLast(extension.length + 1)
    for (index in 0..10_000) {
        val candidateName = if (index == 0) name else {
            "$stem ($index)" + if (extension.isEmpty()) "" else ".$extension"
        }
        val file = File(dir, candidateName)
        val descriptor = try {
            Os.open(
                file.absolutePath,
                OsConstants.O_WRONLY or OsConstants.O_CREAT or OsConstants.O_EXCL or
                    OsConstants.O_NOFOLLOW or
                    (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) OsConstants.O_CLOEXEC else 0),
                438, // 0666; system umask still applies
            )
        } catch (error: ErrnoException) {
            if (error.errno == OsConstants.EEXIST && index < 10_000) continue
            throw error
        }
        val duplicate = try {
            ParcelFileDescriptor.dup(descriptor)
        } catch (error: Exception) {
            Os.close(descriptor)
            // shortcut: an empty file may remain on dup failure; clean up only with identity verification.
            throw error
        }
        try {
            Os.close(descriptor)
            return file to duplicate.detachFd()
        } catch (error: Exception) {
            duplicate.close()
            throw error
        }
    }
    error("Không thể tạo file đích")
}

private fun displayName(resolver: android.content.ContentResolver, uri: Uri): String? =
    resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }

/**
 * Hàng MediaStore còn sống, không bị trash, và file thật còn trên đĩa.
 * Cursor null = provider không trả lời → coi là không xác định (true) để giữ entry.
 */
@Suppress("DEPRECATION") // DATA vẫn là cách kiểm tra file thật khi MediaStore stale
private fun mediaStoreFileExists(resolver: android.content.ContentResolver, uri: Uri): Boolean {
    val projection = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        arrayOf(
            OpenableColumns.DISPLAY_NAME,
            MediaStore.MediaColumns.IS_TRASHED,
            MediaStore.MediaColumns.DATA,
        )
    } else {
        arrayOf(OpenableColumns.DISPLAY_NAME, MediaStore.MediaColumns.DATA)
    }
    val cursor = resolver.query(uri, projection, null, null, null) ?: return true
    return cursor.use {
        if (!it.moveToFirst()) return@use false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val trashed = it.getColumnIndex(MediaStore.MediaColumns.IS_TRASHED)
            if (trashed >= 0 && it.getInt(trashed) != 0) return@use false
        }
        val data = it.getColumnIndex(MediaStore.MediaColumns.DATA)
        val path = if (data >= 0 && !it.isNull(data)) it.getString(data) else null
        path?.let { saved ->
            try {
                Os.stat(saved)
                true
            } catch (error: ErrnoException) {
                // Chỉ chắc chắn mất khi path không tồn tại; EACCES… vẫn coi là chưa rõ.
                if (error.errno == OsConstants.ENOENT || error.errno == OsConstants.ENOTDIR) false
                else true
            }
        } ?: true
    }
}
