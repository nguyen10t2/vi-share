package dev.vishare.app.transfer

import android.Manifest
import android.app.Application
import android.content.pm.PackageManager
import android.os.Build
import android.net.Uri
import android.provider.OpenableColumns
import androidx.core.content.ContextCompat
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.vishare.app.ui.Language
import dev.vishare.app.ui.SettingsStore
import dev.vishare.app.ui.ThemeMode
import dev.vishare.app.ui.UiSettings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.launch
import uniffi.vishare_ffi.ProgressInfo
import uniffi.vishare_ffi.SessionPhaseFfi
import uniffi.vishare_ffi.SessionState
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/**
 * MVVM logic cho màn transfer: mirror state từ [TransferRunner.snapshot] (1 luồng poll),
 * View ([dev.vishare.app.ui.TransferScreen]) chỉ render + gửi thao tác qua [TransferActions].
 *
 * Hết vai trò Nhận/Gửi: sau khi ghép nối, feed 2 chiều — máy nào cũng gửi được,
 * mục nào cũng hiện chung (gửi/nhận) với tiến độ + tốc độ.
 */
class TransferViewModel(private val app: Application) : AndroidViewModel(app), TransferActions {

    private val runner = TransferRunner.get(app)
    private val store = SettingsStore(app)

    private val _state = MutableStateFlow(TransferUiState())
    val state: StateFlow<TransferUiState> = _state.asStateFlow()

    private val _uiSettings = MutableStateFlow(store.load())
    val uiSettings: StateFlow<UiSettings> = _uiSettings.asStateFlow()

    private var pollJob: Job? = null
    private var hostRetryJob: Job? = null

    /** Hết hạn QR của máy chủ — báo UI đúng lúc, không hiện mã chết. */
    private var inviteExpiryJob: Job? = null

    /** Giữ cho việc gửi tuần tự — file mới chờ file cũ xong. */
    private val sendMutex = Mutex()
    private val nextKey = AtomicLong(0)
    private val accepting = ConcurrentHashMap.newKeySet<ULong>()
    private val pendingTargets = ConcurrentHashMap<ULong, TargetFd>()
    private val incomingKeys = ConcurrentHashMap<ULong, Long>()

    /** Mục feed đang truyền — tách gửi/nhận để 2 chiều cùng lúc không gán nhầm tiến độ. */
    @Volatile
    private var activeSendKey: Long? = null
    @Volatile
    private var activeReceiveKey: Long? = null

    /** Mốc đo tốc độ theo từng chiều. */
    @Volatile
    private var lastSent = 0L
    @Volatile
    private var lastSentAt = 0L
    @Volatile
    private var lastReceived = 0L
    @Volatile
    private var lastReceivedAt = 0L

    init {
        runner.onInvitation = ::applyInvitation
        runner.onSas = { sas -> _state.update { it.copy(sas = sas) } }
        runner.onPaired = { peer ->
            inviteExpiryJob?.cancel()
            inviteExpiryJob = null
            _state.update {
                it.copy(
                    phase = Phase.Connected,
                    peerName = peer ?: "…",
                    invite = null,
                    inviteExpired = false,
                    problem = null,
                )
            }
            startSnapshotPolling()
        }
        runner.onProblem = ::reportProblem
        runner.start()
    }

    override fun onCleared() {
        // Runner là singleton dùng chung với adb receiver — chỉ gỡ callback của UI.
        runner.onInvitation = { _, _ -> }
        runner.onSas = {}
        runner.onPaired = {}
        runner.onProblem = {}
    }

    // ── TransferActions ─────────────────────────────────────────────────────

    override fun showMyQr() {
        if (!runner.isWifiEnabled()) {
            reportProblem(Problem(ProblemKind.WifiDisabled))
            return
        }
        val permission = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.NEARBY_WIFI_DEVICES
        else Manifest.permission.ACCESS_FINE_LOCATION
        if (ContextCompat.checkSelfPermission(app, permission) != PackageManager.PERMISSION_GRANTED) {
            reportProblem(Problem(ProblemKind.WifiPermissionMissing))
            return
        }
        _state.update { it.copy(phase = Phase.Hosting, invite = null, inviteExpired = false, problem = null) }
        startHosting()
    }

    /**
     * Dựng phiên máy chủ + tự thử lại nếu QR không tới (channel P2P chết / hệ thống dọn
     * nhóm khi app nền). Không quay vô hạn — [onForeground] phục hồi khi quay lại từ nền.
     */
    private fun startHosting() {
        hostRetryJob?.cancel()
        runner.host()
        hostRetryJob = viewModelScope.launch {
            repeat(HOST_RETRY_MAX) {
                delay(HOST_RETRY_INTERVAL_MS)
                val current = _state.value
                // Xong (đã có QR) hoặc đã chuyển trạng thái → dừng.
                if (current.phase != Phase.Hosting || current.invite != null) return@launch
                runner.host()
            }
            // Hết lượt mà vẫn không có QR → báo, không quay vô hạn.
            val current = _state.value
            if (current.phase == Phase.Hosting && current.invite == null) {
                handleProblem(Problem(ProblemKind.HostUnavailable))
            }
        }
    }

    /** Quay lại từ nền: nếu đang kẹt chờ QR thì dựng lại — không cần đóng app bật lại. */
    fun onForeground() {
        val current = _state.value
        if (current.phase == Phase.Hosting && current.invite == null) startHosting()
    }

    override fun onQrScanned(payload: String) {
        if (payload.isBlank()) return
        _state.update { it.copy(phase = Phase.Connecting, problem = null) }
        runner.client(payload)
    }

    override fun sendFile(uri: Uri) {
        val name = queryName(uri)
        val size = querySize(uri)
        val key = nextKey.incrementAndGet()
        // Xếp hàng tuần tự: file mới chờ file cũ xong (không đè tiến độ, không mất file).
        _state.update {
            it.copy(
                transfers = it.transfers + TransferItem(
                    key,
                    name,
                    size,
                    outgoing = true,
                    status = TransferStatus.Queued
                )
            )
        }
        viewModelScope.launch(Dispatchers.IO) {
            sendMutex.withLock {
                activeSendKey = key
                lastSent = 0
                lastSentAt = 0
                _state.update { s ->
                    s.copy(transfers = s.transfers.map {
                        if (it.key == key) it.copy(status = TransferStatus.Sending) else it
                    })
                }
                val sent = runner.sendUri(uri)
                activeSendKey = null
                if (sent == null) reportProblem(Problem(ProblemKind.TransferFailed))
                _state.update { s ->
                    s.copy(transfers = s.transfers.map {
                        if (it.key != key) it
                        else if (sent == null) it.copy(status = TransferStatus.Failed)
                        else it.copy(status = TransferStatus.Done, name = sent.name, size = sent.size)
                    })
                }
            }
        }
    }

    override fun endSession() {
        pollJob?.cancel()
        pollJob = null
        hostRetryJob?.cancel()
        hostRetryJob = null
        inviteExpiryJob?.cancel()
        inviteExpiryJob = null
        activeSendKey = null
        activeReceiveKey = null
        pendingTargets.values.forEach { runCatching(it::discard) }
        pendingTargets.clear()
        accepting.clear()
        incomingKeys.clear()
        runner.reset()
        TransferForegroundService.stop(getApplication())
        _state.update { TransferUiState() }
    }

    override fun dismissProblem() {
        _state.update { it.copy(problem = null) }
    }

    override fun toggleTheme() {
        saveSettings(_uiSettings.value.copy(themeMode = if (_uiSettings.value.themeMode == ThemeMode.DARK) ThemeMode.LIGHT else ThemeMode.DARK))
    }

    override fun toggleLanguage() {
        saveSettings(_uiSettings.value.copy(language = if (_uiSettings.value.language == Language.VI) Language.EN else Language.VI))
    }

    // ── Nội bộ ──────────────────────────────────────────────────────────────

    private fun saveSettings(settings: UiSettings) {
        _uiSettings.value = settings
        store.save(settings)
    }

    /** Có QR mới: hiện lên + hẹn giờ báo hết hạn đúng TTL Rust trả về. */
    private fun applyInvitation(payload: String, expiresInSecs: Long) {
        _state.update {
            it.copy(phase = Phase.Hosting, invite = payload, inviteExpired = false, problem = null)
        }
        inviteExpiryJob?.cancel()
        inviteExpiryJob = viewModelScope.launch {
            delay(expiresInSecs.coerceAtLeast(1) * 1000)
            _state.update {
                if (it.phase == Phase.Hosting && it.invite == payload) it.copy(inviteExpired = true) else it
            }
        }
    }

    /** Lỗi luồng từ runner (thread nền) → xử lý trên main. */
    private fun reportProblem(problem: Problem) {
        viewModelScope.launch { handleProblem(problem) }
    }

    /**
     * Lỗi ghép nối/mất kết nối → đóng phiên, về Idle kèm băng lỗi.
     * Lỗi truyền file → giữ phiên, chỉ hiện băng lỗi (mục feed đã đánh dấu thất bại).
     */
    private fun handleProblem(problem: Problem) {
        if (problem.kind == ProblemKind.TransferFailed) {
            _state.update { it.copy(problem = problem) }
            return
        }
        pollJob?.cancel()
        pollJob = null
        hostRetryJob?.cancel()
        hostRetryJob = null
        inviteExpiryJob?.cancel()
        inviteExpiryJob = null
        activeSendKey = null
        activeReceiveKey = null
        pendingTargets.values.forEach { runCatching(it::discard) }
        pendingTargets.clear()
        accepting.clear()
        incomingKeys.clear()
        runner.reset()
        TransferForegroundService.stop(getApplication())
        _state.update {
            it.copy(
                phase = Phase.Idle,
                peerName = null,
                invite = null,
                inviteExpired = false,
                sas = "",
                problem = problem,
                // Phiên chết giữa chừng: mục đang dở phải hiện "thất bại", không kẹt thanh tiến độ.
                transfers = it.transfers.map { item ->
                    if (item.isActive) item.copy(status = TransferStatus.Failed) else item
                },
            )
        }
    }

    private fun queryName(uri: Uri): String =
        app.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { c -> if (c.moveToFirst()) c.getString(0) else null } ?: "file"

    private fun querySize(uri: Uri): Long =
        app.contentResolver.openFileDescriptor(uri, "r")?.use { it.statSize } ?: 0L

    /**
     * Một luồng poll duy nhất: snapshot() trả phase + progress + file đến + kết quả.
     *
     * shortcut: poll 300ms thay vì push — Rust có thể push tiến độ qua foreign trait
     * `SessionListener` (`on_progress`/`on_complete`), nhưng blocking+poll đơn giản hơn và
     * 1 lần gọi/300ms không phải điểm nghẽn. Nâng cấp khi cần progress real-time mượt hơn.
     * Xem `docs/todos/phase-4-android-integration.md` §1.
     */
    private fun startSnapshotPolling() {
        pollJob?.cancel()
        pollJob = viewModelScope.launch(Dispatchers.IO) {
            while (isActive) {
                runner.snapshot()?.let(::applySnapshot)
                delay(POLL_INTERVAL_MS)
            }
        }
    }

    private fun applySnapshot(snap: SessionState) {
        val incoming = snap.incoming
        // Tự động nhận: phiên do người dùng mở + đối phương quét QR tại chỗ → không hỏi lại.
        if (incoming != null && accepting.add(incoming.fileId)) {
            val key = nextKey.incrementAndGet()
            incomingKeys[incoming.fileId] = key
            activeReceiveKey = key
            lastReceived = 0
            lastReceivedAt = 0
            _state.update {
                it.copy(
                    transfers = it.transfers + TransferItem(
                        key, incoming.filename, incoming.size.toLong(),
                        outgoing = false, status = TransferStatus.Receiving,
                    )
                )
            }
            accept(incoming.fileId, incoming.filename)
        }
        // Kết quả trước lỗi: Rust drain cả hai trong 1 snapshot, không được nuốt file đã xong.
        snap.completed.forEach { d ->
            val key = incomingKeys.remove(d.fileId)
            val target = pendingTargets.remove(d.fileId)
            target?.commit()
            val path = target?.path()
            if (key != null) {
                updateItem(key) {
                    it.copy(status = TransferStatus.Done, name = d.filename, size = d.size.toLong(), savedPath = path)
                }
            }
            if (activeReceiveKey == key) activeReceiveKey = null
        }
        snap.error?.let { error ->
            activeReceiveKey?.let { key -> updateItem(key) { it.copy(status = TransferStatus.Failed, error = error) } }
            activeReceiveKey = null
            // Không để lại file dở IS_PENDING / FD rò khi transfer lỗi.
            pendingTargets.values.forEach { runCatching(it::discard) }
            pendingTargets.clear()
            incomingKeys.clear()
            accepting.clear()
            reportProblem(Problem(ProblemKind.TransferFailed, error))
            return
        }
        // Máy kia ngắt kết nối: không được giả vờ vẫn "Đã kết nối".
        if (snap.phase == SessionPhaseFfi.DISCONNECTED) {
            reportProblem(Problem(ProblemKind.PeerDisconnected))
            return
        }
        snap.progress?.takeIf { it.total > 0u }?.let(::applyProgress)
    }

    private fun applyProgress(progress: ProgressInfo) {
        val key = if (progress.sending) activeSendKey else activeReceiveKey
        if (key == null) return
        val now = System.currentTimeMillis()
        val done = progress.sent.toLong()
        val lastBytes = if (progress.sending) lastSent else lastReceived
        val lastAt = if (progress.sending) lastSentAt else lastReceivedAt
        val speed = if (lastAt > 0 && now > lastAt && done >= lastBytes) {
            (done - lastBytes) * 1000 / (now - lastAt)
        } else 0L
        if (progress.sending) {
            lastSent = done
            lastSentAt = now
        } else {
            lastReceived = done
            lastReceivedAt = now
        }
        updateItem(key) { it.copy(sent = done, size = progress.total.toLong(), speedBytesPerSec = speed) }
    }

    /** Mở file đích rồi bàn fd cho Rust; commit/discard khi xong hoặc huỷ. */
    private fun accept(fileId: ULong, name: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val target = runner.prepareTarget(name)
            pendingTargets[fileId] = target
            if (!runner.acceptRequest(fileId, target.fd)) {
                pendingTargets.remove(fileId)?.discard()
                val key = incomingKeys.remove(fileId)
                if (key != null) updateItem(key) { it.copy(status = TransferStatus.Failed) }
                reportProblem(Problem(ProblemKind.TransferFailed))
            }
        }
    }

    private fun updateItem(key: Long, transform: (TransferItem) -> TransferItem) {
        _state.update { s -> s.copy(transfers = s.transfers.map { if (it.key == key) transform(it) else it }) }
    }

    private companion object {
        const val POLL_INTERVAL_MS = 300L

        // Tự thử lại khi QR không tới (channel P2P chết / hệ thống dọn nhóm).
        const val HOST_RETRY_MAX = 3
        const val HOST_RETRY_INTERVAL_MS = 8_000L
    }
}
