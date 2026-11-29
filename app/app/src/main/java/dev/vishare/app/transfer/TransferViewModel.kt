package dev.vishare.app.transfer

import android.app.Application
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.vishare.app.ui.Language
import dev.vishare.app.ui.SettingsStore
import dev.vishare.app.ui.ThemeMode
import dev.vishare.app.ui.UiSettings
import dev.vishare.app.ui.formatSize
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.vishare_ffi.ProgressInfo
import uniffi.vishare_ffi.SessionState
import java.util.concurrent.ConcurrentHashMap

/**
 * MVVM logic cho màn transfer: mirror state từ [TransferRunner.snapshot] (1 luồng poll),
 * View ([dev.vishare.app.ui.TransferScreen]) chỉ render + gửi thao tác qua [TransferActions].
 */
class TransferViewModel(application: Application) : AndroidViewModel(application), TransferActions {

    private val runner = TransferRunner.get(application)
    private val store = SettingsStore(application)

    private val _state = MutableStateFlow(TransferUiState())
    val state: StateFlow<TransferUiState> = _state.asStateFlow()

    private val _uiSettings = MutableStateFlow(store.load())
    val uiSettings: StateFlow<UiSettings> = _uiSettings.asStateFlow()

    private var pollJob: Job? = null
    private val accepting = ConcurrentHashMap.newKeySet<ULong>()
    private val pendingTargets = ConcurrentHashMap<ULong, TargetFd>()

    /** Mốc đo tốc độ: lúc bắt đầu gửi/nhận và byte đã chuyển ở lần poll trước. */
    private var transferStart = 0L
    private var lastSent = 0L
    private var lastSentAt = 0L
    private var lastSpeed = 0L

    /** Chỉ hiện thanh tiến độ khi transfer thật sự đang chạy (Rust giữ giá trị cũ sau khi xong). */
    private var transferActive = false

    init {
        runner.onLog = ::appendLog
        runner.onInvitation = { payload -> _state.update { it.copy(phase = Phase.Hosting, invite = payload) } }
        runner.onSas = { sas -> _state.update { it.copy(sas = sas) } }
        runner.onPaired = {
            _state.update { it.copy(phase = Phase.Ready, busy = false) }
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

    override fun receiveOverP2p() = startHost(overLan = false)

    override fun receiveOverLan() = startHost(overLan = true)

    override fun showJoin() {
        _state.update { it.copy(phase = Phase.Joining, isHost = false) }
    }

    override fun join() {
        val payload = _state.value.joinInput.trim()
        if (payload.isEmpty()) return
        _state.update { it.copy(phase = Phase.Connecting, isHost = false, busy = true, result = null) }
        // Mã mời tự chứa thông tin group P2P — runner tự join rồi kết nối.
        runner.client(payload)
    }

    override fun updateJoinInput(value: String) {
        _state.update { it.copy(joinInput = value) }
    }

    override fun cancel() {
        pollJob?.cancel()
        pollJob = null
        transferActive = false
        // Phiên bị huỷ giữa lúc nhận: xoá file dở (MediaStore row còn IS_PENDING sẽ vô hình).
        pendingTargets.values.forEach { runCatching(it::discard) }
        pendingTargets.clear()
        accepting.clear()
        runner.reset()
        TransferForegroundService.stop(getApplication())
        _state.update { TransferUiState(logs = it.logs) }
    }

    override fun sendFile(uri: Uri) {
        // Về Ready để thấy tiến độ/tốc độ; Done chỉ hiển thị khi xong.
        _state.update {
            it.copy(phase = Phase.Ready, busy = true, progress = null, result = null, error = null)
        }
        transferActive = true
        transferStart = System.currentTimeMillis()
        viewModelScope.launch(Dispatchers.IO) {
            val sent = runner.sendUri(uri)
            transferActive = false
            val elapsed = System.currentTimeMillis() - transferStart
            _state.update {
                if (sent == null) {
                    it.copy(busy = false, phase = Phase.Done, error = "Không gửi được file")
                } else {
                    it.copy(
                        busy = false,
                        phase = Phase.Done,
                        result = TransferResult(
                            name = sent.name,
                            size = sent.size,
                            speedBytesPerSec = speedOf(sent.size, elapsed),
                            savedPath = null,
                        ),
                    )
                }
            }
        }
    }

    override fun continueAfterDone() {
        _state.update {
            it.copy(phase = Phase.Ready, result = null, error = null, progress = null, incoming = null)
        }
    }

    override fun setThemeMode(mode: ThemeMode) = saveSettings(_uiSettings.value.copy(themeMode = mode))

    override fun setLanguage(language: Language) = saveSettings(_uiSettings.value.copy(language = language))

    // ── Nội bộ ──────────────────────────────────────────────────────────────

    private fun startHost(overLan: Boolean) {
        _state.update {
            it.copy(phase = Phase.Hosting, isHost = true, invite = null, result = null, progress = null)
        }
        TransferForegroundService.start(getApplication())
        if (overLan) runner.hostLan() else runner.host()
    }

    private fun saveSettings(settings: UiSettings) {
        _uiSettings.value = settings
        store.save(settings)
    }

    private fun appendLog(message: String) {
        _state.update { it.copy(logs = (it.logs + message).takeLast(LOG_CAP)) }
    }

    /** Một luồng poll duy nhất: snapshot() trả phase + SAS + progress + file đến + kết quả. */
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
        // Tự động nhận: phiên đã được người dùng mở + đối phương quét QR tại chỗ, nên
        // hỏi lại từng file chỉ làm chậm. Người dùng vẫn dừng được bằng "Kết thúc".
        if (incoming != null && accepting.add(incoming.fileId)) {
            appendLog("tự động nhận: ${incoming.filename} (${formatSize(incoming.size.toLong())})")
            accept(incoming.fileId, incoming.filename)
        }
        // Lỗi transfer (Rust drain 1 lần) — không hiện thì UI kẹt ở thanh tiến độ.
        snap.error?.let { error ->
            transferActive = false
            pendingTargets.keys.toList().forEach { pendingTargets.remove(it)?.discard() }
            appendLog("lỗi transfer: $error")
            _state.update { it.copy(phase = Phase.Done, error = error, progress = null) }
            return
        }
        val done = snap.completed.lastOrNull()
        if (done != null) transferActive = false
        val result = done?.let { d ->
            pendingTargets.remove(d.fileId)?.let { target ->
                target.commit()
                val elapsed = System.currentTimeMillis() - transferStart
                TransferResult(
                    name = d.filename,
                    size = d.size.toLong(),
                    speedBytesPerSec = speedOf(d.size.toLong(), elapsed),
                    savedPath = target.path(),
                )
            } ?: TransferResult(d.filename, d.size.toLong(), lastSpeed, savedPath = null)
        }
        val transferring = snap.progress?.takeIf { it.total > 0u }?.let(::measure)
        _state.update { s ->
            s.copy(
                sas = snap.sas.ifEmpty { s.sas },
                // Chỉ hiện thanh tiến độ khi transfer đang chạy — xong là tắt để không
                // còn thanh "treo" ở 100% (Rust vẫn giữ giá trị cũ sau khi hoàn tất).
                progress = if (transferActive && done == null) transferring else null,
                incoming = incoming?.let { IncomingFile(it.filename, it.size.toLong(), it.blake3) },
                result = result ?: s.result,
                phase = when {
                    done != null -> Phase.Done
                    // File mới đến sau khi Done → quay lại màn đang truyền để thấy tiến độ.
                    incoming != null && s.phase == Phase.Done -> Phase.Ready
                    else -> s.phase
                },
            )
        }
    }

    /** Tốc độ tức thời từ 2 lần poll liên tiếp; giữ giá trị cũ nếu chưa đủ 1 tick. */
    private fun measure(progress: ProgressInfo): TransferProgress {
        val now = System.currentTimeMillis()
        val sent = progress.sent.toLong()
        val speed = if (lastSentAt > 0 && now > lastSentAt && sent >= lastSent) {
            (sent - lastSent) * 1000 / (now - lastSentAt)
        } else {
            lastSpeed
        }
        lastSent = sent
        lastSentAt = now
        lastSpeed = speed
        return TransferProgress(progress.filename, sent, progress.total.toLong(), speed)
    }

    private fun speedOf(bytes: Long, elapsedMs: Long): Long =
        if (elapsedMs > 0) bytes * 1000 / elapsedMs else 0L

    /** Mở file đích rồi bàn fd cho Rust; [pendingTargets] chốt/xoá khi xong hoặc huỷ. */
    private fun accept(fileId: ULong, name: String) {
        transferActive = true
        transferStart = System.currentTimeMillis()
        lastSent = 0
        lastSentAt = 0
        lastSpeed = 0
        viewModelScope.launch(Dispatchers.IO) {
            val target = runner.prepareTarget(name)
            pendingTargets[fileId] = target
            if (!runner.acceptRequest(fileId, target.fd)) {
                pendingTargets.remove(fileId)?.discard()
                appendLog("nhận thất bại: $name")
            }
        }
    }

    private companion object {
        const val LOG_CAP = 200
        const val POLL_INTERVAL_MS = 300L
    }
}
