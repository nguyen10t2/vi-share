package dev.vishare.app.transfer

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.util.Log
import dev.vishare.app.TestConfig
import dev.vishare.app.p2p.P2pController
import dev.vishare.app.smoke.FdHandover
import uniffi.vishare_ffi.CompletedInfo
import uniffi.vishare_ffi.IncomingInfo
import uniffi.vishare_ffi.RejectReasonFfi
import uniffi.vishare_ffi.Session
import java.io.File
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Engine truyền file giữa 2 máy: mã mời (QR payload) → QUIC → SAS → Paired → transfer theo FD.
 *
 * Dùng được cả headless (adb broadcast qua [TransferTriggerReceiver]: [confirm] tự
 * gửi file mẫu / tự nhận) lẫn UI ([confirmPairing] + các hàm blocking [awaitRequest],
 * [sendFileFd], [waitResult] — gọi từ thread nền).
 *
 * shortcut: QR image + quét mã chưa có (cần thư viện ngoài, thêm khi có thiết bị
 * để test) — UI trao mã mời dạng text.
 */
class TransferRunner private constructor(context: Context) {
    init {
        // JNA không tự load .so từ jniLibs trên Android — giống QuicSmoke.init().
        System.loadLibrary("vishare_ffi")
    }

    /** Bổ sung cho UI: luôn luôn có logcat, [onLog] là kênh thêm cho màn hình. */
    var onLog: (String) -> Unit = {}
    var onInvitation: (String) -> Unit = {}
    var onCredentials: (String, String) -> Unit = { _, _ -> }
    var onSas: (String) -> Unit = {}
    var onPaired: () -> Unit = {}

    private val executor = Executors.newCachedThreadPool()
    private val started = AtomicBoolean(false)
    private val registered = AtomicBoolean(false)
    private val p2p = P2pController(context.applicationContext, ::log).also {
        it.onGroupFormed = { if (started.compareAndSet(false, true)) executor.execute { hostSession() } }
        it.onConnected = { if (started.compareAndSet(false, true)) executor.execute { clientSession() } }
    }

    @Volatile private var session: Session? = null
    @Volatile private var pendingPayload: String? = null
    @Volatile private var role: String? = null
    @Volatile private var forcedAddress: String? = null
    @Volatile private var forcedSendName: String? = null

    /** Chọn tên file nằm trong external files dir để luồng headless gửi (test file lớn). */
    fun setSendFileName(name: String?) { forcedSendName = name }

    private fun log(message: String) {
        Log.i(TAG, message)
        onLog(message)
    }

    /** Đăng ký broadcast Wi-Fi P2P (idempotent — UI và receiver dùng chung instance). */
    fun start() {
        if (registered.compareAndSet(false, true)) p2p.register()
    }

    /** Dọn group P2P cũ (createGroup trả failed=2 nếu group vẫn còn). */
    fun reset() {
        session?.closeSession()
        session = null
        started.set(false)
        forcedAddress = null
        p2p.removeGroup()
    }

    fun stop() {
        session?.closeSession()
        session = null
        started.set(false)
        if (registered.compareAndSet(true, false)) p2p.unregister()
    }

    /** A: tạo nhóm Wi-Fi Direct, host Session trên interface p2p. */
    fun host() {
        session?.closeSession()
        session = null
        started.set(false)
        role = ROLE_HOST
        p2p.createGroup()
    }

    /** A: lấy SSID/passphrase group để máy B join-by-credentials. */
    fun requestCredentials() {
        p2p.requestGroupCredentials { ssid, pass ->
            log("GROUP_CREDENTIALS ssid=$ssid pass=$pass")
            onCredentials(ssid, pass)
        }
    }

    /** B: join group của A theo SSID/passphrase; sau khi formed sẽ tự clientSession(). */
    fun joinByCredentials(ssid: String, passphrase: String, payload: String? = null) {
        session?.closeSession()
        session = null
        started.set(false)
        role = ROLE_CLIENT
        pendingPayload = payload
        p2p.joinByCredentials(ssid, passphrase)
    }

    /** A qua Wi-Fi LAN hiện hữu — fallback khi OEM chặn P2P (đã gặp trên Xiaomi V2217). */
    fun hostLan() = executor.execute {
        val address = NetworkInterface.getByName("wlan0")?.inetAddresses?.toList()
            ?.filterIsInstance<Inet4Address>()?.firstOrNull()?.hostAddress
        if (address.isNullOrEmpty()) return@execute log("LAN HOST: no wlan0 address")
        // P2P callback có thể đã chiếm started — LAN là fallback, chiếm lại.
        session?.closeSession()
        session = null
        started.set(false)
        if (!started.compareAndSet(false, true)) return@execute
        role = ROLE_HOST
        forcedAddress = address
        log("LAN HOST: using $address")
        hostSession()
    }

    /** B: nhớ mã mời rồi quét/kết nối vào nhóm P2P của A. */
    fun client(payload: String) {
        session?.closeSession()
        session = null
        started.set(false)
        role = ROLE_CLIENT
        pendingPayload = payload
        p2p.discoverPeers()
    }

    /** B kết nối thẳng theo địa chỉ trong mã mời (2 máy cùng mạng Wi-Fi). */
    fun clientLan(payload: String) {
        session?.closeSession()
        started.set(false)
        role = ROLE_CLIENT
        pendingPayload = payload
        if (started.compareAndSet(false, true)) executor.execute { clientSession() }
    }

    /** Luồng headless (adb): ghép nối rồi tự gửi file mẫu / tự nhận vào thư mục app. */
    fun confirm() = executor.execute {
        if (!confirmPairing()) return@execute
        if (role == ROLE_HOST) autoReceive() else autoSend()
    }

    /** Ghép nối SAS → Paired. Blocking — gọi từ thread nền. */
    fun confirmPairing(): Boolean {
        val active = session ?: run {
            log("CONFIRM: no active session")
            return false
        }
        return try {
            log("SAS=${active.sas()} state=${active.state()}")
            active.confirm(CONFIRM_TIMEOUT_SEC)
            log("Paired: state=${active.state()}")
            onPaired()
            true
        } catch (error: Exception) {
            log("CONFIRM failed: ${error.javaClass.simpleName}:${error.message}")
            false
        }
    }

    /** Người dùng bấm "Không khớp" — hủy ghép nối, đóng connection. */
    fun reject() {
        val active = session ?: return
        session = null
        started.set(false)
        executor.execute {
            runCatching { active.reject() }.onFailure { log("reject: ${it.javaClass.simpleName}:${it.message}") }
            log("đã hủy ghép nối")
        }
    }

    // ── Thao tác transfer (blocking — UI gọi từ thread nền) ──────────────────

    /** Tiến độ transfer realtime (tên file + byte đã gửi/nhận). */
    fun progress(): TransferProgress? = try {
        session?.progress()?.let {
            TransferProgress(it.filename, it.sent.toLong(), it.total.toLong())
        }
    } catch (error: Exception) {
        null
    }

    /** Chờ 1 yêu cầu nhận file; `null` nếu hết thời gian. */
    fun awaitRequest(timeoutSecs: Long): IncomingInfo? = try {
        session?.nextRequest(timeoutSecs.toUInt())
    } catch (error: Exception) {
        log("nextRequest failed: ${error.javaClass.simpleName}:${error.message}")
        null
    }

    /** Đồng ý nhận file vào FD đích (Kotlin mở rồi `detachFd`). */
    fun acceptRequest(fileId: ULong, fd: Int): Boolean = try {
        val active = session ?: return false
        active.acceptTransfer(fileId, fd)
        true
    } catch (error: Exception) {
        log("acceptRequest failed: ${error.javaClass.simpleName}:${error.message}")
        false
    }

    /** Từ chối file đến với lý do. */
    fun rejectRequest(fileId: ULong, reason: RejectReasonFfi): Boolean = try {
        val active = session ?: return false
        active.rejectTransfer(fileId, reason)
        true
    } catch (error: Exception) {
        log("rejectRequest failed: ${error.javaClass.simpleName}:${error.message}")
        false
    }

    /** Gửi file từ FD đã `detachFd`; blocking tới khi xong, trả `"size=.. blake3=.."`. */
    fun sendFileFd(fd: Int, filename: String): String? = try {
        session?.requestTransfer(fd, filename)
    } catch (error: Exception) {
        log("send failed: ${error.javaClass.simpleName}:${error.message}")
        null
    }

    /** Gửi file theo Uri (SAF) — tự mở FD nguồn + lấy tên hiển thị; blocking. */
    fun sendUri(uri: Uri): String? {
        val resolver = appContext.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null } ?: "file"
        val pfd = resolver.openFileDescriptor(uri, "r")
        if (pfd == null) {
            log("send: không mở được $uri")
            return null
        }
        return sendFileFd(pfd.detachFd(), name)
    }

    /** Chờ kết quả transfer phía người nhận; `null` nếu lỗi/hết thời gian. */
    fun waitResult(timeoutSecs: Long): CompletedInfo? = try {
        session?.waitResult(timeoutSecs.toUInt())
    } catch (error: Exception) {
        log("wait failed: ${error.javaClass.simpleName}:${error.message}")
        null
    }

    /** File đích trong thư mục app — tên đã sanitize (metadata từ peer không tin được). */
    fun receiveTarget(rawName: String): File {
        val dir = File(appContext.getExternalFilesDir(null), "received").also { it.mkdirs() }
        return File(dir, sanitizeFileName(rawName))
    }

    private val appContext = context.applicationContext

    // ── Luồng nội bộ ────────────────────────────────────────────────────────

    private fun hostSession() {
        val address = forcedAddress ?: p2p.localP2pAddress?.hostAddress
        if (address.isNullOrEmpty()) return log("HOST: no p2p address yet")
        val socket = try {
            // Port LAN cố định khác P2P — QR mang đúng port này.
            val port = if (forcedAddress == null) TestConfig.UDP_PORT else TestConfig.UDP_PORT + 1
            FdHandover.serverSocket(address, port)
        } catch (error: Exception) {
            return log("HOST: bind failed: ${error.javaClass.simpleName}:${error.message}")
        }
        log("HOST: socket bound $address:${socket.localPort}")
        log("HOST: ${FdHandover.tryBindP2pNetwork(p2p.findP2pNetwork(), socket)}")
        val fd = FdHandover.detach(socket).fd
        try {
            val active = Session.hostFromFd(fd, address, DEVICE_NAME)
            session = active
            val payload = active.invitationPayload()
            log("INVITATION=$payload")
            onInvitation(payload)
            executor.execute {
                try {
                    log("accept: waiting")
                    active.accept(TestConfig.ACCEPT_TIMEOUT_SEC.toUInt())
                    log("accept: ok SAS=${active.sas()} state=${active.state()}")
                    onSas(active.sas())
                } catch (error: Exception) {
                    log("accept failed: ${error.javaClass.simpleName}:${error.message}")
                }
            }
        } catch (error: Exception) {
            log("HOST failed: ${error.javaClass.simpleName}:${error.message}")
        }
    }

    private fun clientSession() {
        val payload = pendingPayload ?: return log("CLIENT: missing invitation payload")
        val active = try {
            Session.client(payload, DEVICE_NAME)
        } catch (error: Exception) {
            return log("CLIENT failed: ${error.javaClass.simpleName}:${error.message}")
        }
        session = active
        executor.execute {
            try {
                active.connect(CONFIRM_TIMEOUT_SEC)
                log("connect: ok SAS=${active.sas()} state=${active.state()}")
                onSas(active.sas())
            } catch (error: Exception) {
                log("connect failed: ${error.javaClass.simpleName}:${error.message}")
            }
        }
    }

    /** A (adb): chờ yêu cầu rồi từ chối — kiểm tra không byte nào được ghi. */
    fun rejectIncoming() = executor.execute {
        val request = awaitRequest(60)
        if (request == null) return@execute log("REJECT: no incoming request")
        val target = receiveTarget(request.filename)
        log("REJECT: ${request.filename} before=${target.length()}")
        rejectRequest(request.fileId, uniffi.vishare_ffi.RejectReasonFfi.DECLINED)
        log("REJECT: after=${target.length()} (phải = 0)")
    }

    /** Luồng headless: tự nhận 1 file vào thư mục app. */
    private fun autoReceive() {
        val request = awaitRequest(REQUEST_TIMEOUT_SEC) ?: return log("receive: no request")
        log("receive: filename=${request.filename} size=${request.size} blake3=${request.blake3}")
        val target = receiveTarget(request.filename)
        val fd = openTargetFd(target)
        acceptRequest(request.fileId, fd)
        val done = waitResult(RESULT_TIMEOUT_SEC)
        log("receive done: $done path=${target.absolutePath} bytes=${target.length()}")
    }

    /** Luồng headless: gửi file mẫu 1 MB (tạo nếu chưa có). */
    private fun autoSend() {
        val source = File(appContext.getExternalFilesDir(null), forcedSendName ?: "sample.bin")
        if (!source.exists()) {
            source.writeBytes(ByteArray(SAMPLE_SIZE) { (it % 251).toByte() })
            log("sample created: ${source.absolutePath} size=${source.length()}")
        }
        val fd = ParcelFileDescriptor.open(source, ParcelFileDescriptor.MODE_READ_ONLY).detachFd()
        log("send result: ${sendFileFd(fd, source.name)}")
    }

    companion object {
        private const val TAG = "ViShareTransfer"
        private const val DEVICE_NAME = "ViShare PoC"
        private const val ROLE_HOST = "host"
        private const val ROLE_CLIENT = "client"
        private const val SAMPLE_SIZE = 1_048_576
        private val CONFIRM_TIMEOUT_SEC = 120u
        private val REQUEST_TIMEOUT_SEC = 120L
        private val RESULT_TIMEOUT_SEC = 300L

        private var instance: TransferRunner? = null

        /** Singleton theo process — sống qua đổi cấu hình, UI + receiver dùng chung. */
        fun get(context: Context): TransferRunner =
            instance ?: TransferRunner(context.applicationContext).also { instance = it }
    }
}

/** Mở file đích (tạo/truncate) rồi `detachFd` — Rust sở hữu fd, Kotlin không close. */
internal fun openTargetFd(target: File): Int =
    ParcelFileDescriptor.open(
        target,
        ParcelFileDescriptor.MODE_CREATE or ParcelFileDescriptor.MODE_WRITE_ONLY or
            ParcelFileDescriptor.MODE_TRUNCATE,
    ).detachFd()

/** Tên file an toàn: chỉ basename, chặn `..` và ký tự điều khiển. */
internal fun sanitizeFileName(raw: String): String {
    val base = raw.substringAfterLast('/').substringAfterLast('\\')
        .filterNot { it.isISOControl() }
        .trim()
    return if (base.isEmpty() || base == "." || base == "..") "received.bin" else base
}
