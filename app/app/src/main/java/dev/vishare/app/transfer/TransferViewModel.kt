package dev.vishare.app.transfer

import android.Manifest
import android.app.Application
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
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
import kotlinx.coroutines.launch
import uniffi.vishare_ffi.ProgressInfo
import uniffi.vishare_ffi.ReceiveProgressInfo
import uniffi.vishare_ffi.RejectReasonFfi
import uniffi.vishare_ffi.SessionPhaseFfi
import uniffi.vishare_ffi.SessionState
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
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

    private val sending = AtomicBoolean(false)
    private val nextKey = AtomicLong(0)
    private val pruning = AtomicBoolean(false)
    private val sessionLock = Any()

    /** Tăng mỗi lần reset/phiên mới — snapshot/prune cũ không được ghi vào state mới. */
    @Volatile
    private var sessionGeneration = 0L
    private val accepting = ConcurrentHashMap.newKeySet<ULong>()
    private val pendingTargets = ConcurrentHashMap<ULong, TargetFd>()
    private val incomingKeys = ConcurrentHashMap<ULong, Long>()
    private val receivedChecks = ConcurrentHashMap<Long, () -> Boolean>()

    /** Mục feed đang truyền — tách gửi/nhận để 2 chiều cùng lúc không gán nhầm tiến độ. */
    @Volatile
    private var activeSendKey: Long? = null

    /** Mốc đo tốc độ theo từng chiều. */
    @Volatile
    private var lastSent = 0L
    @Volatile
    private var lastSentAt = 0L
    private val receiveSamples = ConcurrentHashMap<ULong, Pair<Long, Long>>()

    init {
        runner.onInvitation = ::applyInvitation
        runner.onSas = { sas -> _state.update { it.copy(sas = sas) } }
        runner.onPaired = { peer ->
            inviteExpiryJob?.cancel()
            inviteExpiryJob = null
            resetSessionInternals()
            _state.update {
                it.copy(
                    phase = Phase.Connected,
                    peerName = peer ?: "…",
                    invite = null,
                    inviteExpired = false,
                    problem = null,
                    receivedFiles = emptyList(),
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
        if (!sending.compareAndSet(false, true)) {
            reportProblem(Problem(ProblemKind.SendBusy))
            return
        }
        val (name, size) = try {
            queryName(uri) to querySize(uri)
        } catch (error: Exception) {
            sending.set(false)
            reportProblem(Problem(ProblemKind.TransferFailed, error.message))
            return
        }
        val key = nextKey.incrementAndGet()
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
            try {
                activeSendKey = key
                lastSent = 0
                lastSentAt = 0
                _state.update { s ->
                    s.copy(transfers = s.transfers.map {
                        if (it.key == key) it.copy(status = TransferStatus.Sending) else it
                    })
                }
                val sent = try {
                    runner.sendUri(uri)
                } catch (error: Exception) {
                    reportProblem(Problem(ProblemKind.TransferFailed, error.message))
                    null
                }
                if (sent == null) reportProblem(Problem(ProblemKind.TransferFailed))
                _state.update { s ->
                    s.copy(transfers = s.transfers.map {
                        if (it.key != key) it
                        else if (sent == null) it.copy(status = TransferStatus.Failed)
                        else it.copy(status = TransferStatus.Done, name = sent.name, size = sent.size)
                    })
                }
            } finally {
                activeSendKey = null
                sending.set(false)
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
        resetSessionInternals()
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
        if (problem.kind == ProblemKind.TransferFailed || problem.kind == ProblemKind.SendBusy) {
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
        resetSessionInternals()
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
                receivedFiles = emptyList(),
            )
        }
    }

    /** Chốt generation mới + dọn map của phiên cũ trong cùng lock với snapshot/prune. */
    private fun resetSessionInternals(): Long = synchronized(sessionLock) {
        sessionGeneration += 1
        receiveSamples.clear()
        receivedChecks.clear()
        pendingTargets.values.forEach { runCatching(it::discard) }
        pendingTargets.clear()
        accepting.clear()
        incomingKeys.clear()
        sessionGeneration
    }

    private inline fun ifActive(generation: Long, block: () -> Unit): Boolean =
        synchronized(sessionLock) {
            if (sessionGeneration != generation) {
                false
            } else {
                block()
                true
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
        val generation = sessionGeneration
        pollJob = viewModelScope.launch(Dispatchers.IO) {
            var lastReceivedCheckAt: Long? = null
            while (isActive && sessionGeneration == generation) {
                runner.snapshot()?.let { applySnapshot(it, generation) }
                if (sessionGeneration != generation) break
                runner.drainChat().takeIf { it.isNotEmpty() }?.let { applyChatMessages(it, generation) }
                val now = SystemClock.elapsedRealtime()
                if (lastReceivedCheckAt == null ||
                    now - lastReceivedCheckAt >= RECEIVED_CHECK_INTERVAL_MS
                ) {
                    lastReceivedCheckAt = now
                    if (_state.value.receivedFiles.isNotEmpty()) {
                        schedulePruneReceived(generation)
                    }
                }
                delay(POLL_INTERVAL_MS)
            }
        }
    }

    /** Kiểm tra file đã nhận ở coroutine riêng — không chặn nhịp poll 300ms. */
    private fun schedulePruneReceived(generation: Long) {
        if (!pruning.compareAndSet(false, true)) return
        viewModelScope.launch(Dispatchers.IO) {
            try {
                pruneReceived(generation)
            } finally {
                pruning.set(false)
            }
        }
    }

    /** File đã nhận bị xoá khỏi thư mục → bỏ khỏi box file đã nhận. */
    private fun pruneReceived(generation: Long) {
        val checks = synchronized(sessionLock) {
            if (sessionGeneration != generation) return
            _state.value.receivedFiles.mapNotNull { file ->
                receivedChecks[file.key]?.let { file.key to it }
            }
        }
        if (checks.isEmpty()) return
        val missing = checks.filter { entry -> !entry.second() }.map { it.first }
        if (missing.isEmpty()) return
        ifActive(generation) {
            missing.forEach(receivedChecks::remove)
            _state.update { state ->
                state.copy(receivedFiles = state.receivedFiles.filterNot { it.key in missing })
            }
        }
    }

    private fun applySnapshot(snap: SessionState, generation: Long) {
        if (sessionGeneration != generation) return
        val incoming = snap.incoming
        // Tự động nhận: phiên do người dùng mở + đối phương quét QR tại chỗ → không hỏi lại.
        if (incoming != null) {
            var incomingKey: Long? = null
            ifActive(generation) {
                if (accepting.add(incoming.fileId)) {
                    val key = nextKey.incrementAndGet()
                    incomingKeys[incoming.fileId] = key
                    incomingKey = key
                    _state.update {
                        it.copy(
                            transfers = it.transfers + TransferItem(
                                key, incoming.filename, incoming.size.toLong(),
                                outgoing = false, status = TransferStatus.Queued,
                            )
                        )
                    }
                }
            }
            if (sessionGeneration != generation) return
            incomingKey?.let { accept(incoming.fileId, incoming.filename, generation) }
        }
        // Kết quả trước lỗi: Rust drain cả hai trong 1 snapshot, không được nuốt file đã xong.
        snap.completed.forEach { d ->
            var key: Long? = null
            var target: TargetFd? = null
            val active = ifActive(generation) {
                key = incomingKeys.remove(d.fileId)
                target = pendingTargets.remove(d.fileId)
                accepting.remove(d.fileId)
                receiveSamples.remove(d.fileId)
            }
            if (!active) return
            val foundKey = key
            val foundTarget = target
            try {
                val savedTarget = checkNotNull(foundTarget) { "Không tìm thấy file đích" }
                savedTarget.commit()
                val path = savedTarget.path()
                if (foundKey != null) {
                    val name = fileNameFromPath(path)
                    val durationMs = d.durationMs.toLong().coerceAtLeast(0L)
                    updateItem(foundKey, generation) {
                        it.copy(
                            status = TransferStatus.Done,
                            name = name,
                            size = d.size.toLong(),
                            savedPath = path,
                        )
                    }
                    addReceived(
                        generation,
                        foundKey,
                        ReceivedFile(foundKey, name, d.size.toLong(), durationMs),
                        savedTarget.exists,
                    )
                }
            } catch (error: Exception) {
                if (foundKey != null) {
                    updateItem(foundKey, generation) {
                        it.copy(status = TransferStatus.Failed, error = error.message)
                    }
                }
                if (sessionGeneration == generation) {
                    reportProblem(Problem(ProblemKind.TransferFailed, error.message))
                }
            }
        }
        snap.receiveErrors.forEach { failure ->
            var key: Long? = null
            var target: TargetFd? = null
            val active = ifActive(generation) {
                key = incomingKeys.remove(failure.fileId)
                target = pendingTargets.remove(failure.fileId)
                accepting.remove(failure.fileId)
                receiveSamples.remove(failure.fileId)
            }
            if (!active) return
            target?.let { runCatching(it::discard) }
            val foundKey = key
            if (foundKey != null) {
                updateItem(foundKey, generation) {
                    it.copy(status = TransferStatus.Failed, error = failure.message)
                }
            }
            if (sessionGeneration == generation) {
                reportProblem(Problem(ProblemKind.TransferFailed, failure.message))
            }
        }
        snap.error?.let { error ->
            if (sessionGeneration == generation) {
                reportProblem(Problem(ProblemKind.TransferFailed, error))
            }
        }
        // Máy kia ngắt kết nối: không được giả vờ vẫn "Đã kết nối".
        if (snap.phase == SessionPhaseFfi.DISCONNECTED) {
            if (sessionGeneration == generation) {
                reportProblem(Problem(ProblemKind.PeerDisconnected))
            }
            return
        }
        snap.progress?.takeIf { it.sending && it.total > 0u }
            ?.let { applyProgress(it, generation) }
        snap.receiveProgress.forEach { applyReceiveProgress(it, generation) }
    }

    private fun addReceived(
        generation: Long,
        key: Long,
        file: ReceivedFile,
        exists: () -> Boolean,
    ) {
        ifActive(generation) {
            receivedChecks[key] = exists
            _state.update { state ->
                val files = (state.receivedFiles + file).takeLast(RECEIVED_HISTORY_LIMIT)
                val kept = files.mapTo(HashSet()) { it.key }
                receivedChecks.keys.toList().filterNot { it in kept }.forEach(receivedChecks::remove)
                state.copy(receivedFiles = files)
            }
        }
    }

    private fun applyChatMessages(messages: List<String>, generation: Long) {
        _state.update { state ->
            if (sessionGeneration != generation) {
                state
            } else {
                state.copy(chatMessages = (state.chatMessages + messages).takeLast(CHAT_HISTORY_LIMIT))
            }
        }
    }

    private fun applyProgress(progress: ProgressInfo, generation: Long) {
        val key = activeSendKey
        if (key == null) return
        val now = SystemClock.elapsedRealtime()
        val done = progress.sent.toLong()
        val lastBytes = lastSent
        val lastAt = lastSentAt
        val speed = if (lastAt > 0 && now > lastAt && done >= lastBytes) {
            (done - lastBytes) * 1000 / (now - lastAt)
        } else 0L
        lastSent = done
        lastSentAt = now
        updateItem(key, generation) {
            it.copy(sent = done, size = progress.total.toLong(), speedBytesPerSec = speed)
        }
    }

    private fun applyReceiveProgress(progress: ReceiveProgressInfo, generation: Long) {
        val key = incomingKeys[progress.fileId] ?: return
        val now = SystemClock.elapsedRealtime()
        val done = progress.sent.toLong()
        var previous: Pair<Long, Long>? = null
        if (!ifActive(generation) { previous = receiveSamples.put(progress.fileId, done to now) }) {
            return
        }
        val speed = if (previous != null && now > previous.second && done >= previous.first) {
            (done - previous.first) * 1000 / (now - previous.second)
        } else 0L
        updateItem(key, generation) {
            it.copy(
                sent = done,
                size = progress.total.toLong(),
                speedBytesPerSec = speed,
                status = if (progress.active) TransferStatus.Receiving else TransferStatus.Queued,
            )
        }
    }

    /** Mở file đích rồi bàn fd cho Rust; commit/discard khi xong hoặc huỷ. */
    private fun accept(fileId: ULong, name: String, generation: Long) {
        viewModelScope.launch(Dispatchers.IO) {
            if (sessionGeneration != generation) return@launch
            val target = try {
                runner.prepareTarget(name)
            } catch (error: Exception) {
                if (sessionGeneration != generation) return@launch
                runner.rejectRequest(fileId, RejectReasonFfi.UNSUPPORTED)
                ifActive(generation) {
                    val key = incomingKeys.remove(fileId)
                    accepting.remove(fileId)
                    if (key != null) updateItem(key, generation) { it.copy(status = TransferStatus.Failed) }
                }
                if (sessionGeneration == generation) {
                    reportProblem(Problem(ProblemKind.TransferFailed, error.message))
                }
                return@launch
            }
            if (sessionGeneration != generation) {
                runCatching(target::discard)
                return@launch
            }
            val registered = ifActive(generation) { pendingTargets[fileId] = target }
            if (!registered) {
                runCatching(target::discard)
                return@launch
            }
            if (sessionGeneration != generation) return@launch
            if (runner.acceptRequest(fileId, target.fd)) return@launch
            val failed = ifActive(generation) {
                pendingTargets.remove(fileId)?.let { runCatching(it::discard) }
                val key = incomingKeys.remove(fileId)
                accepting.remove(fileId)
                if (key != null) updateItem(key, generation) { it.copy(status = TransferStatus.Failed) }
            }
            if (failed && sessionGeneration == generation) {
                reportProblem(Problem(ProblemKind.TransferFailed))
            }
        }
    }

    private fun updateItem(key: Long, generation: Long, transform: (TransferItem) -> TransferItem) {
        _state.update { s ->
            if (sessionGeneration != generation) {
                s
            } else {
                s.copy(transfers = s.transfers.map { if (it.key == key) transform(it) else it })
            }
        }
    }

    private companion object {
        const val POLL_INTERVAL_MS = 300L
        const val RECEIVED_CHECK_INTERVAL_MS = 1_000L
        const val CHAT_HISTORY_LIMIT = 50
        const val RECEIVED_HISTORY_LIMIT = 50

        // Tự thử lại khi QR không tới (channel P2P chết / hệ thống dọn nhóm).
        const val HOST_RETRY_MAX = 3
        const val HOST_RETRY_INTERVAL_MS = 8_000L
    }
}
