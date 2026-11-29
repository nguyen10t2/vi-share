package dev.vishare.app.transfer

import android.net.Uri
import dev.vishare.app.ui.Language
import dev.vishare.app.ui.ThemeMode

/** Giai đoạn luồng ghép nối/truyền file. */
enum class Phase { Idle, Hosting, Joining, Connecting, Sas, Ready, Done }

/** File đến — model hiển thị, không phụ thuộc binding FFI. */
data class IncomingFile(val name: String, val size: Long, val blake3: String)

/** Tiến độ transfer realtime. */
data class TransferProgress(val filename: String, val sent: Long, val total: Long) {
    val percent: Int get() = if (total > 0) (sent * 100 / total).toInt().coerceIn(0, 100) else 0
}

/** Trạng thái màn hình transfer — ViewModel sinh ra, View chỉ render. */
data class TransferUiState(
    val phase: Phase = Phase.Idle,
    val isHost: Boolean = false,
    val invite: String? = null,
    val credentials: String? = null,
    val sas: String = "",
    val joinInput: String = "",
    val incoming: IncomingFile? = null,
    val result: String? = null,
    val resultOk: Boolean = true,
    val progress: TransferProgress? = null,
    val busy: Boolean = false,
    val logs: List<String> = emptyList(),
)

/** Hợp đồng View → ViewModel: mọi thao tác người dùng đi qua đây. */
interface TransferActions {
    fun receiveOverP2p()
    fun receiveOverLan()
    fun showCredentials()
    fun showJoin()
    fun join()
    fun updateJoinInput(value: String)
    fun confirmPairing()
    fun rejectPairing()
    fun cancel()
    fun sendFile(uri: Uri)
    fun acceptIncoming()
    fun declineIncoming()
    fun continueAfterDone()
    fun setThemeMode(mode: ThemeMode)
    fun setLanguage(language: Language)
}
