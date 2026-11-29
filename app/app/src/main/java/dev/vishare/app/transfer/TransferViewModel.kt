package dev.vishare.app.transfer

import android.app.Application
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.vishare.app.ui.Language
import dev.vishare.app.ui.SettingsStore
import dev.vishare.app.ui.ThemeMode
import dev.vishare.app.ui.UiSettings
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.vishare_ffi.RejectReasonFfi

/**
 * MVVM logic cho màn transfer: giữ state, gọi [TransferRunner], không đụng Compose.
 *
 * View ([dev.vishare.app.ui.TransferScreen]) chỉ render [TransferUiState] và
 * gửi thao tác qua [TransferActions].
 */
class TransferViewModel(application: Application) : AndroidViewModel(application), TransferActions {

    private val runner = TransferRunner.get(application)
    private val store = SettingsStore(application)

    private val _state = MutableStateFlow(TransferUiState())
    val state: StateFlow<TransferUiState> = _state.asStateFlow()

    private val _uiSettings = MutableStateFlow(store.load())
    val uiSettings: StateFlow<UiSettings> = _uiSettings.asStateFlow()

    /** Quyết định Nhận/Từ chối cho dialog file đến — receive loop chờ giá trị này. */
    private var decision: CompletableDeferred<Boolean>? = null
    private var progressJob: kotlinx.coroutines.Job? = null

    init {
        runner.onLog = ::appendLog
        runner.onInvitation = { payload -> _state.update { it.copy(phase = Phase.Hosting, invite = payload) } }
        runner.onCredentials = { ssid, pass ->
            _state.update { it.copy(credentials = "ssid=$ssid pass=$pass") }
        }
        runner.onSas = { sas -> _state.update { it.copy(phase = Phase.Sas, sas = sas, busy = false) } }
        runner.onPaired = {
            _state.update { it.copy(phase = Phase.Ready, busy = false) }
            startProgressPolling()
            if (_state.value.isHost) startReceiveLoop()
        }
        runner.start()
    }

    override fun onCleared() {
        // Runner là singleton dùng chung với adb receiver — chỉ gỡ callback của UI.
        runner.onLog = {}
        runner.onInvitation = {}
        runner.onCredentials = { _, _ -> }
        runner.onSas = {}
        runner.onPaired = {}
    }

    // ── TransferActions ─────────────────────────────────────────────────────

    override fun receiveOverP2p() = startHost(overLan = false)

    override fun receiveOverLan() = startHost(overLan = true)

    override fun showCredentials() = runner.requestCredentials()

    override fun showJoin() {
        _state.update { it.copy(phase = Phase.Joining, isHost = false) }
    }

    override fun join() {
        val payload = _state.value.joinInput.trim()
        if (payload.isEmpty()) return
        _state.update { it.copy(phase = Phase.Connecting, isHost = false, busy = true, result = null) }
        TransferForegroundService.start(getApplication())
        // shortcut: addr 192.168.49.x = subnet P2P của Android → phải vào nhóm trước.
        if (payload.contains("addr=192.168.49.")) runner.client(payload) else runner.clientLan(payload)
    }

    override fun updateJoinInput(value: String) {
        _state.update { it.copy(joinInput = value) }
    }

    override fun confirmPairing() {
        _state.update { it.copy(busy = true) }
        viewModelScope.launch(Dispatchers.IO) { runner.confirmPairing() }
    }

    override fun rejectPairing() {
        runner.reject()
        _state.update { it.copy(phase = Phase.Idle, busy = false) }
    }

    override fun cancel() {
        runner.reset()
        progressJob?.cancel()
        progressJob = null
        TransferForegroundService.stop(getApplication())
        _state.update { TransferUiState(logs = it.logs) }
    }

    override fun sendFile(uri: Uri) {
        _state.update { it.copy(busy = true) }
        viewModelScope.launch(Dispatchers.IO) {
            val sent = runner.sendUri(uri)
            _state.update {
                it.copy(busy = false, phase = Phase.Done, result = sent, resultOk = sent != null)
            }
        }
    }

    override fun acceptIncoming() {
        decision?.complete(true)
    }

    override fun declineIncoming() {
        decision?.complete(false)
    }

    override fun continueAfterDone() {
        _state.update { it.copy(phase = Phase.Ready, result = null) }
        if (_state.value.isHost) startReceiveLoop()
    }

    override fun setThemeMode(mode: ThemeMode) = saveSettings(_uiSettings.value.copy(themeMode = mode))

    override fun setLanguage(language: Language) = saveSettings(_uiSettings.value.copy(language = language))

    // ── Nội bộ ──────────────────────────────────────────────────────────────

    private fun startHost(overLan: Boolean) {
        _state.update {
            it.copy(phase = Phase.Hosting, isHost = true, invite = null, result = null)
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

    /** Poll progress Rust mỗi 300ms — thay spinner bằng tên file + % trên cả 2 máy. */
    private fun startProgressPolling() {
        progressJob?.cancel()
        progressJob = viewModelScope.launch(Dispatchers.IO) {
            while (isActive) {
                val progress = runner.progress()
                if (progress != null && progress.total > 0) {
                    _state.update { it.copy(progress = progress) }
                }
                kotlinx.coroutines.delay(PROGRESS_INTERVAL_MS)
            }
        }
    }

    /** Vòng chờ file đến (máy nhận) — mỗi lần 1 file, bấm "Nhận tiếp" để chờ tiếp. */
    private fun startReceiveLoop() {
        viewModelScope.launch(Dispatchers.IO) {
            while (isActive) {
                val request = try {
                    runner.awaitRequest(REQUEST_TIMEOUT_SEC) ?: continue
                } catch (error: Exception) {
                    appendLog("nhận: ${error.javaClass.simpleName}:${error.message}")
                    break
                }
                val answer = CompletableDeferred<Boolean>()
                decision = answer
                _state.update {
                    it.copy(incoming = IncomingFile(request.filename, request.size.toLong(), request.blake3))
                }
                val accept = withTimeoutOrNull(DECISION_TIMEOUT_MS) { answer.await() } ?: false
                _state.update { it.copy(incoming = null) }
                if (!accept) {
                    runner.rejectRequest(request.fileId, RejectReasonFfi.DECLINED)
                    continue
                }
                val target = runner.receiveTarget(request.filename)
                runner.acceptRequest(request.fileId, openTargetFd(target))
                val done = runner.waitResult(RESULT_TIMEOUT_SEC)
                _state.update {
                    it.copy(
                        phase = Phase.Done,
                        result = done?.let { d ->
                            "${d.filename}\nsize=${d.size}\nblake3=${d.blake3.take(16)}…"
                        },
                        resultOk = done != null,
                    )
                }
                return@launch
            }
        }
    }

    private companion object {
        const val LOG_CAP = 200
        const val REQUEST_TIMEOUT_SEC = 60L
        const val RESULT_TIMEOUT_SEC = 300L
        const val DECISION_TIMEOUT_MS = 60_000L
        const val PROGRESS_INTERVAL_MS = 300L
    }
}
