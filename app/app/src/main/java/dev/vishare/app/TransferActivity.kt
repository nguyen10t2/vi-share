package dev.vishare.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.window.DialogProperties
import dev.vishare.app.transfer.TransferRunner
import dev.vishare.app.transfer.openTargetFd
import dev.vishare.app.ui.theme.ViShareTheme
import uniffi.vishare_ffi.IncomingInfo
import uniffi.vishare_ffi.RejectReasonFfi
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Màn hình chính: ghép nối (mã mời text) → SAS → gửi/nhận file.
 *
 * shortcut: mã mời trao dạng text (copy → tin nhắn) thay QR image/scan — thêm
 * thư viện QR khi có thiết bị để test camera ([`../../../docs/todos/phase-4-android-integration.md`](docs/todos/phase-4-android-integration.md)).
 */
class TransferActivity : ComponentActivity() {

    private val runner by lazy { TransferRunner.get(this) }
    private val executor = Executors.newCachedThreadPool()

    private val phase = mutableStateOf(Phase.Idle)
    private val invite = mutableStateOf<String?>(null)
    private val sasText = mutableStateOf("")
    private val joinInput = mutableStateOf("")
    private val logs = mutableStateListOf<String>()
    private val incoming = mutableStateOf<IncomingInfo?>(null)
    private val resultText = mutableStateOf<String?>(null)
    private val busy = mutableStateOf(false)
    private val isHost = mutableStateOf(false)
    private val receiving = AtomicBoolean(false)
    private val decision = ArrayBlockingQueue<Boolean>(1)

    private val picker = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri?.let(::sendUri)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        runner.onLog = ::appendLog
        runner.onInvitation = { payload -> runOnUiThread { invite.value = payload } }
        runner.onSas = { sas ->
            runOnUiThread {
                sasText.value = sas
                phase.value = Phase.Sas
                busy.value = false
            }
        }
        runner.onPaired = {
            runOnUiThread {
                phase.value = Phase.Ready
                busy.value = false
                if (isHost.value) startReceiveLoop()
            }
        }
        runner.start()

        setContent {
            ViShareTheme {
                TransferScreen()
            }
        }
    }

    override fun onDestroy() {
        // Singleton sống qua đổi cấu hình — chỉ gỡ callback của UI, không đóng session.
        runner.onLog = {}
        runner.onInvitation = {}
        runner.onSas = {}
        runner.onPaired = {}
        super.onDestroy()
    }

    // ── Luồng nghiệp vụ ─────────────────────────────────────────────────────

    private fun appendLog(message: String) {
        runOnUiThread {
            logs.add(message)
            if (logs.size > 200) logs.removeAt(0)
        }
    }

    private fun startHost(overLan: Boolean) {
        isHost.value = true
        phase.value = Phase.Hosting
        invite.value = null
        resultText.value = null
        if (overLan) runner.hostLan() else runner.host()
    }

    private fun startClient() {
        val payload = joinInput.value.trim()
        if (payload.isEmpty()) return
        isHost.value = false
        phase.value = Phase.Connecting
        busy.value = true
        resultText.value = null
        // shortcut: addr 192.168.49.x = subnet P2P của Android → phải vào nhóm trước;
        // còn lại kết nối thẳng theo địa chỉ trong mã mời.
        if (payload.contains("addr=192.168.49.")) runner.client(payload) else runner.clientLan(payload)
    }

    private fun confirmPair() {
        busy.value = true
        executor.execute { runner.confirmPairing() }
    }

    private fun rejectPair() {
        busy.value = false
        runner.reject()
        phase.value = Phase.Idle
    }

    private fun cancelSession() {
        receiving.set(false)
        runner.reset()
        phase.value = Phase.Idle
        invite.value = null
        busy.value = false
    }

    private fun sendUri(uri: Uri) {
        busy.value = true
        executor.execute {
            val name = displayName(uri) ?: "file"
            val pfd = contentResolver.openFileDescriptor(uri, "r")
            if (pfd == null) {
                runOnUiThread {
                    busy.value = false
                    resultText.value = "không mở được file"
                    phase.value = Phase.Done
                }
                return@execute
            }
            val sent = runner.sendFileFd(pfd.detachFd(), name)
            runOnUiThread {
                busy.value = false
                resultText.value = sent ?: "gửi lỗi — xem nhật ký"
                phase.value = Phase.Done
            }
        }
    }

    private fun displayName(uri: Uri): String? =
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }

    private fun startReceiveLoop() {
        receiving.set(true)
        executor.execute {
            while (receiving.get()) {
                val request = try {
                    runner.awaitRequest(60) ?: continue
                } catch (error: Exception) {
                    appendLog("nhận: ${error.javaClass.simpleName}:${error.message}")
                    break
                }
                decision.clear()
                runOnUiThread { incoming.value = request }
                val accept = decision.poll(60, TimeUnit.SECONDS) ?: false
                runOnUiThread { incoming.value = null }
                if (!receiving.get()) break
                if (!accept) {
                    runner.rejectRequest(request.fileId, RejectReasonFfi.DECLINED)
                    continue
                }
                val target = runner.receiveTarget(request.filename)
                runner.acceptRequest(request.fileId, openTargetFd(target))
                val done = runner.waitResult(300)
                runOnUiThread {
                    resultText.value = done?.let {
                        "nhận ${it.filename}\nsize=${it.size}\nblake3=${it.blake3.take(16)}…"
                    } ?: "nhận lỗi — xem nhật ký"
                    phase.value = Phase.Done
                }
                return@execute
            }
        }
    }

    // ── UI ──────────────────────────────────────────────────────────────────

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun TransferScreen() {
        Scaffold(
            topBar = {
                TopAppBar(
                    title = { Text("ViShare") },
                    actions = {
                        TextButton(onClick = {
                            startActivity(Intent(this@TransferActivity, MainActivity::class.java))
                        }) { Text("PoC") }
                    },
                )
            },
        ) { padding ->
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(padding)
                    .verticalScroll(rememberScrollState())
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = statusLabel(),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
                when (phase.value) {
                    Phase.Idle -> RoleCard()
                    Phase.Hosting -> HostingCard()
                    Phase.Joining -> JoiningCard()
                    Phase.Connecting -> ConnectingCard()
                    Phase.Sas -> SasCard()
                    Phase.Ready -> ReadyCard()
                    Phase.Done -> DoneCard()
                }
                LogCard()
            }
        }
        incoming.value?.let { request -> IncomingDialog(request) }
    }

    private fun statusLabel(): String = when (phase.value) {
        Phase.Idle -> "Sẵn sàng"
        Phase.Hosting -> "Đang tạo phiên…"
        Phase.Joining -> "Nhập mã mời từ máy nhận"
        Phase.Connecting -> "Đang kết nối…"
        Phase.Sas -> "Xác nhận mã an toàn"
        Phase.Ready -> if (isHost.value) "Đã ghép nối — chờ file" else "Đã ghép nối — sẵn sàng gửi"
        Phase.Done -> "Hoàn tất"
    }

    @Composable
    private fun RoleCard() = Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Chia sẻ file giữa 2 máy", style = MaterialTheme.typography.titleMedium)
            Text(
                "Một máy nhận — một máy gửi. Hai máy sẽ hiện cùng mã an toàn, " +
                    "chỉ ghép nối khi số trùng nhau.",
                style = MaterialTheme.typography.bodyMedium,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { startHost(overLan = false) }) { Text("Nhận file") }
                OutlinedButton(onClick = { phase.value = Phase.Joining }) { Text("Gửi file") }
            }
        }
    }

    @Composable
    private fun HostingCard() = Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            val payload = invite.value
            if (payload == null) {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                Text("Đang chờ nhóm Wi-Fi Direct…", style = MaterialTheme.typography.bodyMedium)
                OutlinedButton(onClick = { startHost(overLan = true) }) {
                    Text("Dùng mạng Wi-Fi hiện tại")
                }
            } else {
                Text("Đưa đoạn mã này cho máy kia:", style = MaterialTheme.typography.bodyMedium)
                val clipboard = LocalClipboardManager.current
                SelectionContainer {
                    Text(
                        text = payload,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        maxLines = 4,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { clipboard.setText(AnnotatedString(payload)) }) { Text("Sao chép") }
                    OutlinedButton(onClick = ::cancelSession) { Text("Huỷ") }
                }
            }
        }
    }

    @Composable
    private fun JoiningCard() = Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Nhập đoạn mã từ máy nhận", style = MaterialTheme.typography.titleMedium)
            OutlinedTextField(
                value = joinInput.value,
                onValueChange = { joinInput.value = it },
                modifier = Modifier.fillMaxWidth(),
                minLines = 2,
                placeholder = { Text("vishare-pair.v1?...") },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = ::startClient, enabled = joinInput.value.isNotBlank()) { Text("Kết nối") }
                OutlinedButton(onClick = { phase.value = Phase.Idle }) { Text("Quay lại") }
            }
        }
    }

    @Composable
    private fun ConnectingCard() = Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            Text("Đang bắt tay với máy nhận…", style = MaterialTheme.typography.bodyMedium)
            OutlinedButton(onClick = ::cancelSession) { Text("Huỷ") }
        }
    }

    @Composable
    private fun SasCard() = Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            Modifier.padding(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Mã an toàn", style = MaterialTheme.typography.titleMedium)
            Text(
                text = sasText.value,
                fontFamily = FontFamily.Monospace,
                style = MaterialTheme.typography.displaySmall,
                letterSpacing = 4.sp,
            )
            Text(
                "Hai máy phải hiển thị đúng dãy số này. Không khớp → Huỷ ghép nối.",
                style = MaterialTheme.typography.bodySmall,
            )
            if (busy.value) {
                CircularProgressIndicator(modifier = Modifier.size(24.dp))
                Text("Đang chờ máy kia xác nhận…", style = MaterialTheme.typography.bodySmall)
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = ::confirmPair) { Text("Khớp") }
                    OutlinedButton(
                        onClick = ::rejectPair,
                        colors = ButtonDefaults.outlinedButtonColors(
                            contentColor = MaterialTheme.colorScheme.error,
                        ),
                    ) { Text("Không khớp") }
                }
            }
        }
    }

    @Composable
    private fun ReadyCard() = Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (isHost.value) {
                Text("Đang chờ file từ máy kia…", style = MaterialTheme.typography.bodyMedium)
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            } else if (busy.value) {
                Text("Đang gửi…", style = MaterialTheme.typography.bodyMedium)
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            } else {
                Button(onClick = { picker.launch(arrayOf("*/*")) }) { Text("Chọn file để gửi") }
            }
            OutlinedButton(onClick = ::cancelSession) { Text("Kết thúc phiên") }
        }
    }

    @Composable
    private fun DoneCard() = Card(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Hoàn tất", style = MaterialTheme.typography.titleMedium)
            resultText.value?.let {
                Text(
                    text = it,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (isHost.value) {
                    Button(onClick = {
                        resultText.value = null
                        phase.value = Phase.Ready
                        startReceiveLoop()
                    }) { Text("Nhận tiếp") }
                } else {
                    Button(onClick = { picker.launch(arrayOf("*/*")) }) { Text("Gửi file khác") }
                }
                OutlinedButton(onClick = ::cancelSession) { Text("Kết thúc phiên") }
            }
        }
    }

    @Composable
    private fun IncomingDialog(request: IncomingInfo) {
        AlertDialog(
            onDismissRequest = {}, // không có nút bỏ qua — security.md §6
            properties = DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false),
            title = { Text("Máy kia muốn gửi file") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(request.filename, style = MaterialTheme.typography.titleSmall)
                    Text("${request.size} byte", style = MaterialTheme.typography.bodySmall)
                    Text(
                        "blake3 ${request.blake3.take(16)}…",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                    )
                }
            },
            confirmButton = {
                Button(onClick = { decision.offer(true) }) { Text("Nhận") }
            },
            dismissButton = {
                OutlinedButton(
                    onClick = { decision.offer(false) },
                    colors = ButtonDefaults.outlinedButtonColors(
                        contentColor = MaterialTheme.colorScheme.error,
                    ),
                ) { Text("Từ chối") }
            },
        )
    }

    @Composable
    private fun LogCard() {
        val open = remember { mutableStateOf(false) }
        OutlinedCard(
            modifier = Modifier
                .fillMaxWidth()
                .clickable { open.value = !open.value },
        ) {
            Column(Modifier.padding(12.dp)) {
                Text(
                    text = if (open.value) "Nhật ký  ▲" else "Nhật ký  ▼",
                    style = MaterialTheme.typography.titleSmall,
                )
                if (open.value) {
                    SelectionContainer {
                        Text(
                            text = logs.joinToString("\n"),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(max = 220.dp)
                                .verticalScroll(rememberScrollState()),
                        )
                    }
                }
            }
        }
    }

    private enum class Phase { Idle, Hosting, Joining, Connecting, Sas, Ready, Done }
}
