package dev.vishare.app.transfer

import android.annotation.SuppressLint
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.net.wifi.p2p.WifiP2pConfig
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Log
import dev.vishare.app.TestConfig
import dev.vishare.app.p2p.GroupInfo
import dev.vishare.app.p2p.P2pController
import dev.vishare.app.smoke.FdHandover
import uniffi.vishare_ffi.BandFfi
import uniffi.vishare_ffi.CompletedInfo
import uniffi.vishare_ffi.IncomingInfo
import uniffi.vishare_ffi.InviteErrorFfi
import uniffi.vishare_ffi.RejectReasonFfi
import uniffi.vishare_ffi.Session
import uniffi.vishare_ffi.SessionPhaseFfi
import uniffi.vishare_ffi.SessionState
import uniffi.vishare_ffi.checkInvitation
import java.io.File
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Engine truyền file giữa 2 máy: mã mời (QR payload) → QUIC → SAS ngầm → Paired → transfer FD.
 *
 * Luồng production: A [host] → hiện QR; B [client] tự join group + kết nối + xác nhận
 * SAS ngầm (Rust lo) → chọn file → [sendUri]; A nhận vào `Download/ViShare` qua
 * [prepareTarget] + [acceptRequest]. UI điều khiển bằng [snapshot] (1 lần gọi/state).
 *
 * shortcut: file nhận vào `Download/ViShare` (public, dễ tìm) — đổi sang SAF tree do
 * người dùng chọn nếu cần tuỳ biến thư mục.
 */
class TransferRunner private constructor(context: Context) {
    init {
        // JNA không tự load .so từ jniLibs trên Android — giống QuicSmoke.init().
        System.loadLibrary("vishare_ffi")
    }

    /** Bổ sung cho UI: luôn luôn có logcat, [onLog] là kênh thêm cho màn hình. */
    var onLog: (String) -> Unit = {}
    var onInvitation: (payload: String, expiresInSecs: Long) -> Unit = { _, _ -> }
    var onSas: (String) -> Unit = {}
    /** Ghép nối thành công — kèm tên máy kia (từ HELLO) để UI hiện "Đã kết nối với X". */
    var onPaired: (peerName: String?) -> Unit = {}
    /** Lỗi luồng phải hiện cho người dùng — không chỉ nằm trong log. */
    var onProblem: (Problem) -> Unit = {}

    private val executor = Executors.newCachedThreadPool()
    private val started = AtomicBoolean(false)
    private val registered = AtomicBoolean(false)
    private val p2p = P2pController(context.applicationContext, ::log).also {
        it.onGroupFormed = {
            if (started.compareAndSet(false, true)) {
                val ready = CountDownLatch(1)
                it.requestGroupCredentials { group ->
                    groupCredentials = group
                    ready.countDown()
                }
                executor.execute {
                    runCatching { ready.await(CREDENTIALS_WAIT_SEC, TimeUnit.SECONDS) }
                    hostSession()
                }
            }
        }
        it.onConnected = {
            // Chỉ máy B mới "kết nối tới GO"; máy A nhận nhóm ở onGroupFormed.
            if (role == ROLE_CLIENT && started.compareAndSet(false, true)) {
                executor.execute { connectSession() }
            }
        }
    }

    @Volatile private var session: Session? = null
    @Volatile private var role: String? = null
    @Volatile private var forcedAddress: String? = null
    @Volatile private var forcedSendName: String? = null
    @Volatile private var groupCredentials: GroupInfo? = null
    @Volatile private var autoTransferRequested = false
    /** Mã mời B đã quét — kiểm hạn lại trước khi connect (join group có thể lâu). */
    @Volatile private var clientPayload: String? = null

    private val appContext = context.applicationContext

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
        role = null
        started.set(false)
        forcedAddress = null
        clientPayload = null
        p2p.removeGroup()
    }

    fun stop() {
        session?.closeSession()
        session = null
        role = null
        started.set(false)
        clientPayload = null
        if (registered.compareAndSet(true, false)) p2p.unregister()
    }

    /** A: tạo nhóm Wi-Fi Direct, host Session — QR mời chứa cả thông tin group. */
    fun host() {
        closeSession()
        role = ROLE_HOST
        p2p.requestGroupCredentials { group -> groupCredentials = group }
        // Dọn nhóm cũ (nếu còn) để createGroup không fail "already exists" → không sinh QR.
        p2p.removeGroup()
        p2p.createGroup()
    }

    /** A qua Wi-Fi LAN hiện hữu — fallback khi OEM chặn P2P (đã gặp trên Xiaomi V2217). */
    fun hostLan() = executor.execute {
        val address = NetworkInterface.getByName("wlan0")?.inetAddresses?.toList()
            ?.filterIsInstance<Inet4Address>()?.firstOrNull()?.hostAddress
        if (address.isNullOrEmpty()) return@execute log("LAN HOST: no wlan0 address")
        forcedAddress = address
        log("LAN HOST: using $address")
        hostSession()
    }

    /** B: tham gia phiên theo mã mời — tự join group P2P (nếu có trong QR) rồi kết nối. */
    fun client(payload: String) {
        closeSession()
        role = ROLE_CLIENT
        inviteProblem(payload)?.let {
            log("CLIENT: mã mời không dùng được ($it)")
            return onProblem(it)
        }
        val active = try {
            Session.client(payload, DEVICE_NAME)
        } catch (error: Exception) {
            log("CLIENT failed: ${error.javaClass.simpleName}:${error.message}")
            // Kiểm lại để báo đúng "hết hạn" thay vì lỗi chung.
            return onProblem(inviteProblem(payload) ?: Problem(ProblemKind.QrInvalid))
        }
        session = active
        clientPayload = payload
        val network = active.inviteNetwork()
        val ssid = network?.groupSsid
        val pass = network?.groupPassphrase
        if (!ssid.isNullOrEmpty() && !pass.isNullOrEmpty()) {
            val band = network.groupBand?.toP2pBand()
            log("invite: join group $ssid band=${network.groupBand ?: "auto"}")
            started.set(false)
            // formed → onConnected → connectSession; join thất bại phải báo, không treo "Đang kết nối".
            p2p.joinByCredentials(ssid, pass, band) {
                onProblem(Problem(ProblemKind.PeerUnreachable))
            }
        } else {
            started.set(true)
            executor.execute { connectSession() }
        }
    }

    /** Mã quét được có dùng được không — Rust phân loại, Kotlin chỉ dịch sang UI. */
    private fun inviteProblem(payload: String): Problem? = try {
        checkInvitation(payload)
        null
    } catch (error: InviteErrorFfi) {
        val kind = when (error) {
            is InviteErrorFfi.Expired -> ProblemKind.QrExpired
            is InviteErrorFfi.NotVishare, is InviteErrorFfi.Corrupt -> ProblemKind.QrInvalid
        }
        Problem(kind)
    } catch (error: Exception) {
        log("invite check: ${error.javaClass.simpleName}:${error.message}")
        Problem(ProblemKind.QrInvalid)
    }

    /** B kết nối thẳng theo địa chỉ trong mã mời — alias của [client] (mã mời đã
     *  tự chứa thông tin group, không cần phân biệt). */
    fun clientLan(payload: String) = client(payload)

    /** Toàn bộ trạng thái UI trong 1 lần gọi — UI chỉ poll cái này. */
    fun snapshot(): SessionState? = try {
        session?.snapshot()
    } catch (error: Exception) {
        log("snapshot: ${error.javaClass.simpleName}:${error.message}")
        null
    }

    /** File đích trong `Download/ViShare` (dễ tìm) — fd bàn giao cho Rust, [TargetFd.commit]
     *  gọi khi transfer xong (clear `IS_PENDING` trên Android 10+).
     *  shortcut: app bị kill giữa chừng thì row `IS_PENDING` còn lại do MediaStore tự dọn
     *  (hệ thống xoá pending item sau ~7 ngày); huỷ bình thường đã xoá ngay ở [TargetFd.discard]. */
    fun prepareTarget(rawName: String): TargetFd {
        val name = sanitizeFileName(rawName)
        val resolver = appContext.contentResolver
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

    // ── Thao tác transfer (blocking — UI gọi từ thread nền) ──────────────────

    /** Chờ 1 yêu cầu nhận file; `null` nếu hết thời gian. */
    fun awaitRequest(timeoutSecs: Long): IncomingInfo? = try {
        session?.nextRequest(timeoutSecs.toUInt())
    } catch (error: Exception) {
        log("nextRequest failed: ${error.javaClass.simpleName}:${error.message}")
        null
    }

    /** Đồng ý nhận file vào FD đích ([prepareTarget] sinh fd). */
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
        onProblem(Problem(ProblemKind.TransferFailed, error.message))
        null
    }

    /** Gửi file theo Uri (SAF) — tự mở FD nguồn + lấy tên hiển thị; blocking. */
    fun sendUri(uri: Uri): SendResult? {
        val resolver = appContext.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null } ?: "file"
        val pfd = resolver.openFileDescriptor(uri, "r")
        if (pfd == null) {
            log("send: không mở được $uri")
            onProblem(Problem(ProblemKind.TransferFailed))
            return null
        }
        val size = pfd.statSize
        return if (sendFileFd(pfd.detachFd(), name) != null) SendResult(name, size) else null
    }

    /** Chờ kết quả transfer phía người nhận; `null` nếu lỗi/hết thời gian. */
    fun waitResult(timeoutSecs: Long): CompletedInfo? = try {
        session?.waitResult(timeoutSecs.toUInt())
    } catch (error: Exception) {
        log("wait failed: ${error.javaClass.simpleName}:${error.message}")
        null
    }

    /** Người dùng bấm "Không khớp"/Huỷ — hủy ghép nối, đóng connection. */
    fun reject() {
        val active = session ?: return
        session = null
        started.set(false)
        executor.execute {
            runCatching { active.reject() }.onFailure { log("reject: ${it.javaClass.simpleName}:${it.message}") }
            log("đã hủy ghép nối")
        }
    }

    // ── Luồng nội bộ ────────────────────────────────────────────────────────

    private fun closeSession() {
        session?.closeSession()
        session = null
        started.set(false)
    }

    private fun hostSession() {
        if (role != ROLE_HOST) return // phiên đã bị huỷ/thay trước khi tới đây
        val address = forcedAddress ?: p2p.localP2pAddress?.hostAddress
        if (address.isNullOrEmpty()) {
            log("HOST: no p2p address yet")
            return onProblem(Problem(ProblemKind.HostUnavailable))
        }
        val socket = try {
            val port = if (forcedAddress == null) TestConfig.UDP_PORT else TestConfig.UDP_PORT + 1
            FdHandover.serverSocket(address, port)
        } catch (error: Exception) {
            log("HOST: bind failed: ${error.javaClass.simpleName}:${error.message}")
            return onProblem(Problem(ProblemKind.HostUnavailable))
        }
        log("HOST: socket bound $address:${socket.localPort}")
        log("HOST: ${FdHandover.tryBindP2pNetwork(p2p.findP2pNetwork(), socket)}")
        val fd = FdHandover.detach(socket).fd
        try {
            val active = Session.hostFromFd(
                fd, address, DEVICE_NAME,
                groupCredentials?.ssid, groupCredentials?.passphrase,
                groupCredentials?.frequencyMhz?.toUInt(),
            )
            session = active
            val info = active.invitationInfo()
            log("INVITATION=${info.payload}")
            onInvitation(info.payload, info.expiresInSecs.toLong())
            executor.execute {
                try {
                    log("accept: waiting")
                    // accept() tự xác nhận SAS ngầm → trả về khi đã Paired.
                    // Chờ lâu hơn TTL để UI kịp báo "mã hết hạn" trước khi accept bỏ cuộc.
                    active.accept((info.expiresInSecs + ACCEPT_GRACE_SEC).toUInt())
                    if (session !== active) return@execute // người dùng đã tạo phiên mới
                    log("accept: ok SAS=${active.sas()} state=${active.state()}")
                    onSas(active.sas())
                    onPaired(active.peerName())
                    runAutoTransfer()
                } catch (error: Exception) {
                    log("accept failed: ${error.javaClass.simpleName}:${error.message}")
                    if (session !== active) return@execute // lỗi của phiên cũ — bỏ qua
                    // accept hết hạn đúng bằng TTL của QR → nói rõ là mã hết hạn.
                    val expired = runCatching { active.invitationInfo().expiresInSecs == 0uL }
                        .getOrDefault(false)
                    onProblem(Problem(if (expired) ProblemKind.HostQrExpired else ProblemKind.PeerUnreachable))
                }
            }
        } catch (error: Exception) {
            log("HOST failed: ${error.javaClass.simpleName}:${error.message}")
            onProblem(Problem(ProblemKind.HostUnavailable))
        }
    }

    private fun connectSession() {
        val active = session ?: return log("CLIENT: chưa có session")
        clientPayload?.let { payload ->
            inviteProblem(payload)?.let {
                log("CLIENT: mã hết hạn trước khi kết nối")
                return onProblem(it)
            }
        }
        executor.execute {
            try {
                // connect() tự join HELLO + xác nhận SAS ngầm → trả về khi đã Paired.
                active.connect(CONFIRM_TIMEOUT_SEC)
                if (session !== active) return@execute
                log("connect: ok SAS=${active.sas()} state=${active.state()}")
                onSas(active.sas())
                onPaired(active.peerName())
                runAutoTransfer()
            } catch (error: Exception) {
                log("connect failed: ${error.javaClass.simpleName}:${error.message}")
                if (session === active) onProblem(Problem(ProblemKind.PeerUnreachable))
            }
        }
    }

    /** Luồng headless (adb): ghép nối xong thì tự gửi/nhận file mẫu. */
    fun autoTransfer() {
        autoTransferRequested = true
        runAutoTransfer()
    }

    private fun runAutoTransfer() {
        if (!autoTransferRequested) return
        executor.execute {
            val deadline = System.currentTimeMillis() + CONFIRM_TIMEOUT_SEC.toLong() * 1000
            while (session?.state() != SessionPhaseFfi.PAIRED && System.currentTimeMillis() < deadline) {
                Thread.sleep(100)
            }
            if (session?.state() != SessionPhaseFfi.PAIRED) return@execute log("autoTransfer: chưa Paired")
            autoTransferRequested = false
            if (role == ROLE_HOST) autoReceive() else autoSend()
        }
    }

    /** Luồng headless: tự nhận 1 file vào thư mục đích chuẩn. */
    private fun autoReceive() {
        val request = awaitRequest(REQUEST_TIMEOUT_SEC) ?: return log("receive: no request")
        log("receive: filename=${request.filename} size=${request.size}")
        val target = prepareTarget(request.filename)
        if (!acceptRequest(request.fileId, target.fd)) {
            target.discard()
            return log("receive: accept failed")
        }
        val done = waitResult(RESULT_TIMEOUT_SEC)
        if (done == null) {
            target.discard()
            return log("receive failed: no result — đã xoá file dở")
        }
        target.commit()
        log("receive done: $done path=${target.path()}")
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

    /** Luồng headless (adb test): chờ yêu cầu rồi từ chối — kiểm tra không ghi byte nào. */
    fun rejectIncoming() = executor.execute {
        val request = awaitRequest(60) ?: return@execute log("REJECT: no incoming request")
        log("REJECT: ${request.filename} size=${request.size}")
        val ok = rejectRequest(request.fileId, RejectReasonFfi.DECLINED)
        log("REJECT: sent=$ok — không byte nào được ghi")
    }

    /** Chọn tên file nằm trong external files dir để luồng headless gửi (test file lớn). */
    fun setSendFileName(name: String?) {
        forcedSendName = name
    }

    companion object {
        private const val TAG = "ViShareTransfer"
        // Tên thiết bị = model máy để 2 bên phân biệt được nhau trên UI.
        private val DEVICE_NAME: String = Build.MODEL.ifBlank { "ViShare" }
        private const val ROLE_HOST = "host"
        private const val ROLE_CLIENT = "client"
        private const val SAMPLE_SIZE = 1_048_576
        private const val DEST_DIR = "ViShare"
        private const val CREDENTIALS_WAIT_SEC = 2L
        /** Chờ thêm sau khi QR hết hạn — đủ để UI hiện "mã hết hạn" rồi người dùng tạo mã mới. */
        private const val ACCEPT_GRACE_SEC = 30uL
        private val CONFIRM_TIMEOUT_SEC = 120u
        private val REQUEST_TIMEOUT_SEC = 120L
        private val RESULT_TIMEOUT_SEC = 300L

        private var instance: TransferRunner? = null

        /** Singleton theo process — sống qua đổi cấu hình, UI + receiver dùng chung. */
        fun get(context: Context): TransferRunner =
            instance ?: TransferRunner(context.applicationContext).also { instance = it }
    }
}

/** FD đích bàn giao cho Rust + đường dẫn hiển thị; [commit] chốt khi nhận xong,
 *  [discard] xoá file dở khi phiên bị huỷ giữa chừng. */
data class TargetFd(
    val fd: Int,
    /** Đường dẫn hiển thị — gọi **sau** [commit] vì MediaStore chốt tên lúc đó. */
    val path: () -> String,
    val commit: () -> Unit,
    val discard: () -> Unit,
)

/** Kết quả gửi — đủ cho UI hiện thông báo hoàn tất. */
data class SendResult(val name: String, val size: Long)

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

/** Băng trong QR (Rust) → hằng số băng của Android. */
@SuppressLint("InlinedApi") // hằng số băng được inline — giá trị chỉ dùng để gọi API 29+
private fun BandFfi.toP2pBand(): Int = when (this) {
    BandFfi.TWO_GHZ -> WifiP2pConfig.GROUP_OWNER_BAND_2GHZ
    BandFfi.FIVE_GHZ -> WifiP2pConfig.GROUP_OWNER_BAND_5GHZ
    BandFfi.SIX_GHZ -> WifiP2pConfig.GROUP_OWNER_BAND_6GHZ
}
