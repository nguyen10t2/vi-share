package dev.vishare.app.ui

/**
 * Chuỗi hiển thị theo ngôn ngữ — chuyển tức thì bằng state (không recreate Activity).
 *
 * shortcut: bảng string trong code thay `strings.xml` — resource chỉ đổi được khi
 * recreate; nâng cấp khi cần xuất file dịch / lint dịch thuật.
 */
data class Strings(
    // Trạng thái
    val statusReady: String,
    val statusCreating: String,
    val statusWaitingPeer: String,
    val statusJoining: String,
    val statusConnecting: String,
    val statusReadyHost: String,
    val statusReadyClient: String,
    val statusDone: String,
    // Vai trò
    val roleTitle: String,
    val roleBody: String,
    val btnReceive: String,
    val btnSend: String,
    // Lời mời
    val invitePrompt: String,
    val inviteWaiting: String,
    val btnUseLan: String,
    val btnCopy: String,
    val btnCancel: String,
    // Tham gia
    val btnScan: String,
    val scanPrompt: String,
    val joinTitle: String,
    val joinPlaceholder: String,
    val btnConnect: String,
    val btnBack: String,
    val connectingText: String,
    // SAS
    val sasTitle: String,
    val sasHint: String,
    val incomingLabel: String,
    // Ghép nối xong
    val hostWaiting: String,
    val sendingText: String,
    val sentLabel: String,
    val btnPickFile: String,
    val btnEndSession: String,
    // Hoàn tất
    val doneTitle: String,
    val btnReceiveMore: String,
    val btnSendMore: String,
    val resultError: String,
    // Dialog file đến
    // Khác
    val logTitle: String,
    val settingsTitle: String,
    val themeLabel: String,
    val themeSystem: String,
    val themeLight: String,
    val themeDark: String,
    val langLabel: String,
) {
    companion object {
        fun of(language: Language): Strings = when (language) {
            Language.VI -> vi
            Language.EN -> en
        }

        val vi = Strings(
            statusReady = "Sẵn sàng",
            statusCreating = "Đang tạo phiên…",
            statusWaitingPeer = "Đã có mã mời — chờ máy kia kết nối",
            statusJoining = "Nhập mã mời từ máy nhận",
            statusConnecting = "Đang kết nối…",
            statusReadyHost = "Đã ghép nối — chờ file",
            statusReadyClient = "Đã ghép nối — sẵn sàng gửi",
            statusDone = "Hoàn tất",
            roleTitle = "Chia sẻ file giữa 2 máy",
            roleBody = "Một máy nhận, một máy gửi. Máy kia quét QR là tự kết nối — bạn chỉ cần chọn file.",
            btnReceive = "Nhận file",
            btnSend = "Gửi file",
            invitePrompt = "Máy kia quét mã này (hoặc dán đoạn mã bên dưới):",
            inviteWaiting = "Đang chờ nhóm Wi-Fi Direct…",
            btnUseLan = "Dùng mạng Wi-Fi hiện tại",
            btnCopy = "Sao chép",
            btnCancel = "Huỷ",
            btnScan = "Quét QR",
            scanPrompt = "Đưa camera vào mã QR trên máy kia",
            joinTitle = "Nhập đoạn mã từ máy nhận",
            joinPlaceholder = "vishare-pair.v1?...",
            btnConnect = "Kết nối",
            btnBack = "Quay lại",
            connectingText = "Đang bắt tay với máy nhận…",
            sasTitle = "Mã an toàn",
            sasHint = "Hai máy hiện cùng dãy số là an toàn — không cần bấm gì.",
            incomingLabel = "Đang nhận:",
            hostWaiting = "Đang chờ file từ máy kia…",
            sendingText = "Đang gửi…",
            sentLabel = "đã gửi",
            btnPickFile = "Chọn file để gửi",
            btnEndSession = "Kết thúc phiên",
            doneTitle = "Hoàn tất",
            btnReceiveMore = "Nhận tiếp",
            btnSendMore = "Gửi file khác",
            resultError = "Có lỗi — xem nhật ký",
            logTitle = "Nhật ký",
            settingsTitle = "Cài đặt",
            themeLabel = "Giao diện",
            themeSystem = "Theo hệ thống",
            themeLight = "Sáng",
            themeDark = "Tối",
            langLabel = "Ngôn ngữ",
        )

        val en = Strings(
            statusReady = "Ready",
            statusCreating = "Creating session…",
            statusWaitingPeer = "Invite ready — waiting for the other device",
            statusJoining = "Paste the invite from the receiver",
            statusConnecting = "Connecting…",
            statusReadyHost = "Paired — waiting for file",
            statusReadyClient = "Paired — ready to send",
            statusDone = "Done",
            roleTitle = "Share files between 2 devices",
            roleBody = "One device receives, one sends. The other device scans the QR and connects by itself — then just pick a file.",
            btnReceive = "Receive",
            btnSend = "Send",
            invitePrompt = "Scan this code (or paste the text below):",
            inviteWaiting = "Waiting for Wi-Fi Direct group…",
            btnUseLan = "Use current Wi-Fi network",
            btnCopy = "Copy",
            btnCancel = "Cancel",
            btnScan = "Scan QR",
            scanPrompt = "Point the camera at the QR code",
            joinTitle = "Paste the invite code",
            joinPlaceholder = "vishare-pair.v1?...",
            btnConnect = "Connect",
            btnBack = "Back",
            connectingText = "Handshaking with the receiver…",
            sasTitle = "Security code",
            sasHint = "Matching codes on both devices means the link is safe — no taps needed.",
            incomingLabel = "Receiving:",
            hostWaiting = "Waiting for a file…",
            sendingText = "Sending…",
            sentLabel = "sent",
            btnPickFile = "Choose a file",
            btnEndSession = "End session",
            doneTitle = "Done",
            btnReceiveMore = "Receive more",
            btnSendMore = "Send another",
            resultError = "Something failed — see log",
            logTitle = "Log",
            settingsTitle = "Settings",
            themeLabel = "Appearance",
            themeSystem = "System",
            themeLight = "Light",
            themeDark = "Dark",
            langLabel = "Language",
        )
    }
}
