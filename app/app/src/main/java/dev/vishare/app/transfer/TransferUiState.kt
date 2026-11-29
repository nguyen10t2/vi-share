package dev.vishare.app.transfer

import android.net.Uri
import dev.vishare.app.ui.Language
import dev.vishare.app.ui.ThemeMode

/** Giai đoạn luồng ghép nối/truyền file. */
enum class Phase { Idle, Hosting, Joining, Connecting, Ready, Done }

/** File đến — model hiển thị, không phụ thuộc binding FFI. */
data class IncomingFile(val name: String, val size: Long, val blake3: String)

/** Tiến độ transfer realtime. */
data class TransferProgress(
    val filename: String,
    val sent: Long,
    val total: Long,
    /** Tốc độ tức thời đo được (byte/giây); 0 khi chưa có mốc so sánh. */
    val speedBytesPerSec: Long = 0,
) {
    val percent: Int get() = if (total > 0) (sent * 100 / total).toInt().coerceIn(0, 100) else 0
}

/** Kết quả 1 file đã xong — hiển thị cho người dùng, không nhét digest thô vào UI. */
data class TransferResult(
    val name: String,
    val size: Long,
    val speedBytesPerSec: Long,
    /** Đường dẫn thật trên máy này; null khi là bên gửi (file nằm ở máy kia). */
    val savedPath: String?,
)

/** Trạng thái màn hình transfer — ViewModel sinh ra, View chỉ render. */
data class TransferUiState(
    val phase: Phase = Phase.Idle,
    val isHost: Boolean = false,
    val invite: String? = null,
    val sas: String = "",
    val joinInput: String = "",
    val incoming: IncomingFile? = null,
    val result: TransferResult? = null,
    val error: String? = null,
    val busy: Boolean = false,
    val progress: TransferProgress? = null,
    val logs: List<String> = emptyList(),
)

/** Hợp đồng View → ViewModel: mọi thao tác người dùng đi qua đây. */
interface TransferActions {
    fun receiveOverP2p()
    fun receiveOverLan()
    fun showJoin()
    fun join()
    fun updateJoinInput(value: String)
    fun cancel()
    fun sendFile(uri: Uri)
    fun continueAfterDone()
    fun setThemeMode(mode: ThemeMode)
    fun setLanguage(language: Language)
}
