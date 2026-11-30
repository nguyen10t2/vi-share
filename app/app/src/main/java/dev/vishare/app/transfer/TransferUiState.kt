package dev.vishare.app.transfer

import android.net.Uri

/** Giai đoạn ghép nối — hết vai trò Nhận/Gửi, sau khi kết nối ai truyền cho ai cũng được. */
enum class Phase { Idle, Hosting, Connecting, Connected }

/** Trạng thái một file trong feed — hiện chung cho cả 2 chiều gửi/nhận. */
enum class TransferStatus { Queued, Sending, Receiving, Done, Failed }

/**
 * Một mục trong feed truyền file (2 chiều). `outgoing = true` là mình gửi,
 * `false` là mình nhận — UI hiện chung, không phân vai trò.
 */
data class TransferItem(
    val key: Long,
    val name: String,
    val size: Long,
    val outgoing: Boolean,
    val status: TransferStatus,
    val sent: Long = 0,
    val speedBytesPerSec: Long = 0,
    /** Đường dẫn thật khi nhận xong (máy này); null nếu là bên gửi. */
    val savedPath: String? = null,
    val error: String? = null,
) {
    val progress: Int
        get() = if (size > 0) (sent * 100 / size).toInt().coerceIn(0, 100) else 0
}

/** Trạng thái màn hình transfer — ViewModel sinh ra, View chỉ render. */
data class TransferUiState(
    val phase: Phase = Phase.Idle,
    /** Tên máy kia khi đã ghép nối ("Đã kết nối với X"). */
    val peerName: String? = null,
    /** Mã QR mời khi đang chờ máy kia quét (máy chủ). */
    val invite: String? = null,
    val sas: String = "",
    /** Feed 2 chiều, mới nhất lên đầu. */
    val transfers: List<TransferItem> = emptyList(),
    val logs: List<String> = emptyList(),
)

/** Hợp đồng View → ViewModel: mọi thao tác người dùng đi qua đây. */
interface TransferActions {
    /** Hiện mã QR của mình (máy chủ — chờ máy kia quét). */
    fun showMyQr()
    /** Đã quét được mã của máy kia — bắt đầu ghép nối. */
    fun onQrScanned(payload: String)
    /** Chọn và gửi file sang máy kia. */
    fun sendFile(uri: Uri)
    /** Kết thúc phiên, quay về Idle. */
    fun endSession()
    /** Đổi SÁNG/TỐI. */
    fun toggleTheme()
    /** Đổi VI/EN. */
    fun toggleLanguage()
}
