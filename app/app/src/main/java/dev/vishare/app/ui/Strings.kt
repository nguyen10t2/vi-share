package dev.vishare.app.ui

/**
 * Bảng string vi/en — đổi ngôn ngữ tức thì (không recreate Activity).
 *
 * shortcut: string nằm ở Kotlin thay `strings.xml` để đổi ngôn ngữ không cần
 * recreate Activity (tốn state). Nâng lên resources nếu sau này cần plurals/ICU.
 */
data class Strings(
    // Hero / Idle
    val heroTitle: String,
    val heroBody: String,
    val btnScan: String,
    val btnShowQr: String,
    // Sheet chọn cách ghép nối
    val sheetTitle: String,
    val sheetScanDesc: String,
    val sheetShowQrDesc: String,
    // Đang chờ máy kia quét QR (máy chủ)
    val hostingTitle: String,
    val hostingBody: String,
    val hostingExpired: String,
    val btnNewQr: String,
    val btnCopy: String,
    val btnCancel: String,
    // Đang kết nối
    val connectingTitle: String,
    val sasTitle: String,
    val sasHint: String,
    // Đã kết nối
    val connectedWith: String,
    val btnSendFile: String,
    val btnEndSession: String,
    // Feed truyền file
    val feedTitle: String,
    val feedEmpty: String,
    val statusQueued: String,
    val statusSending: String,
    val statusReceiving: String,
    val statusSent: String,
    val statusReceived: String,
    val statusFailed: String,
    val speedLabel: String,
    val btnOpenFolder: String,
    // Đảo nổi
    val cdScanQr: String,
    val cdTheme: String,
    val langVi: String,
    val langEn: String,
    // Lỗi luồng phải hiện cho người dùng
    val btnDismiss: String,
    val problemQrExpired: String,
    val problemHostQrExpired: String,
    val problemQrInvalid: String,
    val problemHostUnavailable: String,
    val problemPeerUnreachable: String,
    val problemPeerDisconnected: String,
    val problemTransferFailed: String,
) {
    companion object {
        fun of(language: Language): Strings = when (language) {
            Language.VI -> vi
            Language.EN -> en
        }

        val vi = Strings(
            heroTitle = "Chia sẻ file giữa hai máy",
            heroBody = "Quét mã QR để ghép nối. Sau khi kết nối, máy nào cũng gửi được cho máy kia.",
            btnScan = "Quét QR",
            btnShowQr = "Mã QR của tôi",
            sheetTitle = "Ghép nối",
            sheetScanDesc = "Quét mã QR trên máy kia để kết nối",
            sheetShowQrDesc = "Hiện mã QR để máy kia quét",
            hostingTitle = "Đưa mã này cho máy kia quét",
            hostingBody = "Máy kia mở app, chọn Quét QR và quét mã bên dưới.",
            hostingExpired = "Mã QR đã hết hạn. Tạo mã mới để máy kia quét.",
            btnNewQr = "Tạo mã mới",
            btnCopy = "Sao chép",
            btnCancel = "Huỷ",
            connectingTitle = "Đang kết nối…",
            sasTitle = "Mã an toàn",
            sasHint = "Hai máy hiện cùng dãy số là an toàn — không cần bấm gì.",
            connectedWith = "Đã kết nối với",
            btnSendFile = "Chọn file để gửi",
            btnEndSession = "Kết thúc phiên",
            feedTitle = "Truyền file",
            feedEmpty = "Chưa có file nào. Chọn file để gửi sang máy kia.",
            statusQueued = "Chờ gửi",
            statusSending = "Đang gửi",
            statusReceiving = "Đang nhận",
            statusSent = "Đã gửi",
            statusReceived = "Đã nhận",
            statusFailed = "Thất bại",
            speedLabel = "Tốc độ",
            btnOpenFolder = "Mở thư mục",
            cdScanQr = "Quét mã QR",
            cdTheme = "Đổi giao diện sáng tối",
            langVi = "vi",
            langEn = "en",
            btnDismiss = "Đóng",
            problemQrExpired = "Mã QR đã hết hạn. Nhờ máy kia tạo mã mới rồi quét lại.",
            problemHostQrExpired = "Mã QR đã hết hạn mà chưa có máy nào kết nối. Tạo mã mới rồi thử lại.",
            problemQrInvalid = "Mã vừa quét không phải mã ViShare hoặc đã bị hỏng.",
            problemHostUnavailable = "Không tạo được kết nối Wi-Fi Direct. Bật Wi-Fi rồi thử lại.",
            problemPeerUnreachable = "Không kết nối được với máy kia. Để hai máy gần nhau rồi thử lại.",
            problemPeerDisconnected = "Máy kia đã ngắt kết nối.",
            problemTransferFailed = "Truyền file thất bại. Kiểm tra kết nối rồi thử lại.",
        )

        val en = Strings(
            heroTitle = "Share files between two devices",
            heroBody = "Scan the QR code to pair. Once connected, either device can send to the other.",
            btnScan = "Scan QR",
            btnShowQr = "My QR code",
            sheetTitle = "Pair",
            sheetScanDesc = "Scan the QR code on the other device to connect",
            sheetShowQrDesc = "Show a QR code for the other device to scan",
            hostingTitle = "Show this code to the other device",
            hostingBody = "On the other device, open the app, tap Scan QR, and scan the code below.",
            hostingExpired = "This QR code has expired. Make a new one for the other device to scan.",
            btnNewQr = "New code",
            btnCopy = "Copy",
            btnCancel = "Cancel",
            connectingTitle = "Connecting…",
            sasTitle = "Security code",
            sasHint = "Same code on both devices means the link is safe — no taps needed.",
            connectedWith = "Connected to",
            btnSendFile = "Choose a file",
            btnEndSession = "End session",
            feedTitle = "Transfers",
            feedEmpty = "No files yet. Choose a file to send to the other device.",
            statusQueued = "Queued",
            statusSending = "Sending",
            statusReceiving = "Receiving",
            statusSent = "Sent",
            statusReceived = "Received",
            statusFailed = "Failed",
            speedLabel = "Speed",
            btnOpenFolder = "Open folder",
            cdScanQr = "Scan QR code",
            cdTheme = "Toggle light and dark",
            langVi = "vi",
            langEn = "en",
            btnDismiss = "Dismiss",
            problemQrExpired = "This QR code has expired. Ask the other device for a new one, then scan again.",
            problemHostQrExpired = "This QR code expired before any device connected. Make a new one and try again.",
            problemQrInvalid = "That code is not a ViShare code, or it is damaged.",
            problemHostUnavailable = "Could not start Wi-Fi Direct. Turn Wi-Fi on and try again.",
            problemPeerUnreachable = "Could not reach the other device. Keep the phones close and try again.",
            problemPeerDisconnected = "The other device disconnected.",
            problemTransferFailed = "File transfer failed. Check the connection and try again.",
        )
    }
}
