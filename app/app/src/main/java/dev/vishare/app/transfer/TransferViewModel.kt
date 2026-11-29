package dev.vishare.app.transfer

import android.app.Application
import android.net.Uri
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
import kotlinx.coroutines.launch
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
        // Phiên bị huỷ giữa lúc nhận: xoá file dở (MediaStore row còn IS_PENDING sẽ vô hình).
        pendingTargets.values.forEach { runCatching(it::discard) }
        pendingTargets.clear()
        accepting.clear()
        runner.reset()
        TransferForegroundService.stop(getApplication())
        _state.update { TransferUiState(logs = it.logs) }
    }

    override fun sendFile(uri: Uri) {
        _state.update { it.copy(busy = true, progress = null) }
        viewModelScope.launch(Dispatchers.IO) {
            val sent = runner.sendUri(uri)
            _state.update {
                it.copy(busy = false, phase = Phase.Done, result = sent, resultOk = sent != null)
            }
        }
    }

    override fun continueAfterDone() {
        _state.update { it.copy(phase = Phase.Ready, result = null) }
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
            appendLog("tự động nhận: ${incoming.filename} (${incoming.size} B)")
            accept(incoming.fileId, incoming.filename)
        }
        // Lỗi transfer (Rust drain 1 lần) — không hiện thì UI kẹt ở thanh tiến độ.
        snap.error?.let { error ->
            pendingTargets.keys.toList().forEach { pendingTargets.remove(it)?.discard() }
            appendLog("lỗi transfer: $error")
            _state.update { it.copy(phase = Phase.Done, result = error, resultOk = false, progress = null) }
            return
        }
        val done = snap.completed.lastOrNull()
        val resultText = done?.let { d ->
            pendingTargets.remove(d.fileId)?.let { target ->
                target.commit()
                "${target.path()}\nsize=${d.size}\nblake3=${d.blake3.take(16)}…"
            } ?: d.filename
        }
        _state.update { s ->
            s.copy(
                sas = snap.sas.ifEmpty { s.sas },
                progress = snap.progress
                    ?.takeIf { it.total > 0u }
                    ?.let { TransferProgress(it.filename, it.sent.toLong(), it.total.toLong()) },
                incoming = incoming?.let { IncomingFile(it.filename, it.size.toLong(), it.blake3) },
                result = resultText ?: s.result,
                resultOk = if (done != null) true else s.resultOk,
                phase = if (done != null) Phase.Done else s.phase,
            )
        }
    }

    /** Mở file đích rồi bàn fd cho Rust; [pendingTargets] chốt/xoá khi xong hoặc huỷ. */
    private fun accept(fileId: ULong, name: String) {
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
