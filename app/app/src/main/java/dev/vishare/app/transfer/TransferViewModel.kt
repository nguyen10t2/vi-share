package dev.vishare.app.transfer

import android.app.Application
import android.net.Uri
import android.provider.OpenableColumns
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
    /** Giữ cho việc gửi tuần tự — file mới chờ file cũ xong. */
    private val sendMutex = Mutex()
    private val nextKey = AtomicLong(0)
    private val accepting = ConcurrentHashMap.newKeySet<ULong>()
    private val pendingTargets = ConcurrentHashMap<ULong, TargetFd>()
    private val incomingKeys = ConcurrentHashMap<ULong, Long>()

    /** Mục feed đang truyền (để map tiến độ từ Rust vào đúng mục). */
    @Volatile private var activeKey: Long? = null
    /** Mốc đo tốc độ. */
    @Volatile private var transferStart = 0L
    @Volatile private var lastSent = 0L
    @Volatile private var lastSentAt = 0L

    init {
        runner.onLog = ::appendLog
        runner.onInvitation = { payload -> _state.update { it.copy(phase = Phase.Hosting, invite = payload) } }
        runner.onSas = { sas -> _state.update { it.copy(sas = sas) } }
        runner.onPaired = { peer ->
            _state.update {
                it.copy(phase = Phase.Connected, peerName = peer ?: "…", invite = null)
            }
            startSnapshotPolling()
        }
        runner.start()
    }

    override fun onCleared() {
        // Runner là singleton dùng chung với adb receiver — chỉ gỡ callback của UI.
        runner.onLog = {}
        runner.onInvitation = {}
        runner.onSas = {}
        runner.onPaired = {}
    }

    // ── TransferActions ─────────────────────────────────────────────────────

    override fun showMyQr() {
        _state.update { it.copy(phase = Phase.Hosting, invite = null) }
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
            repeat(HOST_RETRY_MAX) { attempt ->
                delay(HOST_RETRY_INTERVAL_MS)
                val current = _state.value
                // Xong (đã có QR) hoặc đã chuyển trạng thái → dừng.
                if (current.phase != Phase.Hosting || current.invite != null) return@launch
                appendLog("QR chưa tới — thử lại (${attempt + 1}/$HOST_RETRY_MAX)")
                runner.host()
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
        _state.update { it.copy(phase = Phase.Connecting) }
        runner.client(payload)
    }

    override fun sendFile(uri: Uri) {
        val name = queryName(uri)
        val size = querySize(uri)
        val key = nextKey.incrementAndGet()
        // Xếp hàng tuần tự: file mới chờ file cũ xong (không đè tiến độ, không mất file).
        _state.update {
            it.copy(transfers = it.transfers + TransferItem(key, name, size, outgoing = true, status = TransferStatus.Queued))
        }
        viewModelScope.launch(Dispatchers.IO) {
            sendMutex.withLock {
                activeKey = key
                transferStart = System.currentTimeMillis()
                lastSent = 0
                lastSentAt = 0
                _state.update { s ->
                    s.copy(transfers = s.transfers.map {
                        if (it.key == key) it.copy(status = TransferStatus.Sending) else it
                    })
                }
                val sent = runner.sendUri(uri)
                activeKey = null
                _state.update { s ->
                    s.copy(transfers = s.transfers.map {
                        if (it.key != key) it
                        else if (sent == null) it.copy(status = TransferStatus.Failed, error = "Không gửi được file")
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
        activeKey = null
        pendingTargets.values.forEach { runCatching(it::discard) }
        pendingTargets.clear()
        accepting.clear()
        incomingKeys.clear()
        runner.reset()
        TransferForegroundService.stop(getApplication())
        _state.update { TransferUiState(logs = it.logs) }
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

    private fun appendLog(message: String) {
        _state.update { it.copy(logs = (it.logs + message).takeLast(LOG_CAP)) }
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
            activeKey = key
            transferStart = System.currentTimeMillis()
            lastSent = 0
            lastSentAt = 0
            _state.update {
                it.copy(transfers = it.transfers + TransferItem(
                    key, incoming.filename, incoming.size.toLong(),
                    outgoing = false, status = TransferStatus.Receiving,
                ))
            }
            accept(incoming.fileId, incoming.filename)
        }
        snap.error?.let { error ->
            activeKey?.let { key -> updateItem(key) { it.copy(status = TransferStatus.Failed, error = error) } }
            activeKey = null
            appendLog("lỗi transfer: $error")
            return
        }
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
            activeKey = null
        }
        snap.progress?.takeIf { it.total > 0u }?.let(::applyProgress)
    }

    private fun applyProgress(progress: ProgressInfo) {
        val key = activeKey ?: return
        val now = System.currentTimeMillis()
        val sent = progress.sent.toLong()
        val speed = if (lastSentAt > 0 && now > lastSentAt && sent >= lastSent) {
            (sent - lastSent) * 1000 / (now - lastSentAt)
        } else 0L
        lastSent = sent
        lastSentAt = now
        updateItem(key) { it.copy(sent = sent, size = progress.total.toLong(), speedBytesPerSec = speed) }
    }

    /** Mở file đích rồi bàn fd cho Rust; commit/discard khi xong hoặc huỷ. */
    private fun accept(fileId: ULong, name: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val target = runner.prepareTarget(name)
            pendingTargets[fileId] = target
            if (!runner.acceptRequest(fileId, target.fd)) {
                pendingTargets.remove(fileId)?.discard()
                val key = incomingKeys.remove(fileId)
                if (key != null) updateItem(key) { it.copy(status = TransferStatus.Failed, error = "Nhận thất bại") }
            }
        }
    }

    private fun updateItem(key: Long, transform: (TransferItem) -> TransferItem) {
        _state.update { s -> s.copy(transfers = s.transfers.map { if (it.key == key) transform(it) else it }) }
    }

    private companion object {
        const val LOG_CAP = 200
        const val POLL_INTERVAL_MS = 300L
        // Tự thử lại khi QR không tới (channel P2P chết / hệ thống dọn nhóm).
        const val HOST_RETRY_MAX = 3
        const val HOST_RETRY_INTERVAL_MS = 8_000L
    }
}
