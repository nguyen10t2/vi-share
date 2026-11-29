package dev.vishare.app.ui

import android.app.DownloadManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import dev.vishare.app.transfer.Phase
import dev.vishare.app.transfer.TransferActions
import dev.vishare.app.transfer.TransferUiState

/** Chiều rộng tối đa của cột nội dung — tablet/màn rộng giữ chữ dễ đọc, không kéo bẹt. */
private val CONTENT_MAX_WIDTH = 640.dp

/**
 * Màn transfer — thuần Compose: chỉ render [TransferUiState], không giữ logic
 * (mọi thao tác đi qua [TransferActions]).
 *
 * Luồng UX: A "Nhận file" → hiện QR; B "Quét QR" → tự ghép nối ngầm → chọn file →
 * gửi; A bấm "Nhận" trong dialog là xong. SAS hiển thị để đối chiếu, không cần bấm.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TransferScreen(
    state: TransferUiState,
    strings: Strings,
    settings: UiSettings,
    actions: TransferActions,
    onOpenPoc: () -> Unit,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("ViShare") },
                // shortcut: nút + màn PoC là công cụ dev — xóa khi hoàn thành v0.1.0
                actions = { TextButton(onClick = onOpenPoc) { Text("PoC") } },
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
            // Responsive: nội dung co giãn theo màn, nhưng không bị kéo bẹt trên tablet.
            Column(
                modifier = Modifier
                    .widthIn(max = CONTENT_MAX_WIDTH)
                    .fillMaxWidth()
                    .align(Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = statusLabel(state, strings),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
                when (state.phase) {
                    Phase.Idle -> RoleCard(strings, actions)
                    Phase.Hosting -> HostingCard(state, strings, actions)
                    Phase.Joining -> JoiningCard(state, strings, actions)
                    Phase.Connecting -> ConnectingCard(state, strings, actions)
                    Phase.Ready -> ReadyCard(state, strings, actions)
                    Phase.Done -> DoneCard(state, strings, actions)
                }
                SettingsCard(settings, strings, actions)
                LogCard(state, strings)
            }
        }
    }
}

private fun statusLabel(state: TransferUiState, strings: Strings): String = when (state.phase) {
    Phase.Idle -> strings.statusReady
    Phase.Hosting -> if (state.invite == null) strings.statusCreating else strings.statusWaitingPeer
    Phase.Joining -> strings.statusJoining
    Phase.Connecting -> strings.statusConnecting
    Phase.Ready -> if (state.isHost) strings.statusReadyHost else strings.statusReadyClient
    Phase.Done -> strings.statusDone
}

@Composable
private fun RoleCard(strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(strings.roleTitle, style = MaterialTheme.typography.titleMedium)
        Text(strings.roleBody, style = MaterialTheme.typography.bodyMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onClick = actions::receiveOverP2p) { Text(strings.btnReceive) }
            OutlinedButton(onClick = actions::showJoin) { Text(strings.btnSend) }
        }
    }
}

@Composable
private fun HostingCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    Column(
        Modifier.padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val payload = state.invite
        if (payload == null) {
            LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            Text(strings.inviteWaiting, style = MaterialTheme.typography.bodyMedium)
            OutlinedButton(onClick = actions::receiveOverLan) { Text(strings.btnUseLan) }
            OutlinedButton(onClick = actions::cancel) { Text(strings.btnCancel) }
        } else {
            QrImage(payload)
            Text(strings.invitePrompt, style = MaterialTheme.typography.bodyMedium)
            val clipboard = LocalClipboardManager.current
            SelectionContainer {
                Text(
                    text = payload,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { clipboard.setText(AnnotatedString(payload)) }) { Text(strings.btnCopy) }
                OutlinedButton(onClick = actions::cancel) { Text(strings.btnCancel) }
            }
        }
    }
}

@Composable
private fun JoiningCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    val scanLauncher = rememberLauncherForActivityResult(ScanContract()) { result ->
        result.contents?.let { code ->
            actions.updateJoinInput(code)
            actions.join()
        }
    }
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(strings.joinTitle, style = MaterialTheme.typography.titleMedium)
        Button(
            onClick = {
                scanLauncher.launch(
                    ScanOptions()
                        .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                        .setOrientationLocked(false)
                        .setPrompt(strings.scanPrompt),
                )
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(strings.btnScan) }
        OutlinedTextField(
            value = state.joinInput,
            onValueChange = actions::updateJoinInput,
            modifier = Modifier.fillMaxWidth(),
            minLines = 2,
            placeholder = { Text(strings.joinPlaceholder) },
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onClick = actions::join, enabled = state.joinInput.isNotBlank()) { Text(strings.btnConnect) }
            OutlinedButton(onClick = actions::cancel) { Text(strings.btnBack) }
        }
    }
}

@Composable
private fun ConnectingCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
        Text(strings.connectingText, style = MaterialTheme.typography.bodyMedium)
        if (state.sas.isNotEmpty()) {
            Text(
                text = state.sas,
                fontFamily = FontFamily.Monospace,
                style = MaterialTheme.typography.titleLarge,
                letterSpacing = 3.sp,
            )
        }
        OutlinedButton(onClick = actions::cancel) { Text(strings.btnCancel) }
    }
}

@Composable
private fun ReadyCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    val picker = rememberFilePicker(actions::sendFile)
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (state.sas.isNotEmpty()) {
            Text("${strings.sasTitle}: ${state.sas}", style = MaterialTheme.typography.labelLarge)
            Text(strings.sasHint, style = MaterialTheme.typography.bodySmall)
        }
        val incoming = state.incoming
        if (incoming != null && state.progress == null) {
            Text("${strings.incomingLabel} ${incoming.name}", style = MaterialTheme.typography.bodyMedium)
        }
        val progress = state.progress
        when {
            progress != null && progress.total > 0 -> {
                Text("${progress.filename} — ${progress.percent}%", style = MaterialTheme.typography.titleSmall)
                LinearProgressIndicator(
                    progress = { progress.percent / 100f },
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    "${formatSize(progress.sent)} / ${formatSize(progress.total)}" +
                        if (progress.speedBytesPerSec > 0) " · ${formatSpeed(progress.speedBytesPerSec)}" else "",
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            // Chờ file / đang gửi: chỉ chữ tĩnh — thanh trượt chạy hoài rất khó chịu.
            state.isHost -> Text(strings.hostWaiting, style = MaterialTheme.typography.bodyMedium)
            state.busy -> Text(strings.sendingText, style = MaterialTheme.typography.bodyMedium)
            else -> Button(onClick = { picker() }, modifier = Modifier.fillMaxWidth()) { Text(strings.btnPickFile) }
        }
        OutlinedButton(onClick = actions::cancel) { Text(strings.btnEndSession) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DoneCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    val picker = rememberFilePicker(actions::sendFile)
    val context = LocalContext.current
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val result = state.result
        Text(strings.doneTitle, style = MaterialTheme.typography.titleMedium)
        if (result == null) {
            Text(state.error ?: strings.resultError, style = MaterialTheme.typography.bodyMedium)
        } else {
            Text(
                text = if (result.savedPath != null) strings.doneSaved else strings.doneSent,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.primary,
            )
            Text(
                text = result.name,
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "${formatSize(result.size)} · ${strings.speedLabel}: ${formatSpeed(result.speedBytesPerSec)}",
                style = MaterialTheme.typography.bodySmall,
            )
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Phiên vẫn mở: gửi/nhận tiếp ngay, không cần kết thúc rồi làm lại từ đầu.
            if (state.isHost) {
                Button(onClick = actions::continueAfterDone) { Text(strings.btnReceiveMore) }
            } else {
                Button(onClick = { picker() }) { Text(strings.btnSendMore) }
            }
            if (result?.savedPath != null) {
                OutlinedButton(onClick = { openDownloads(context) }) { Text(strings.btnOpenFolder) }
            }
            OutlinedButton(onClick = actions::cancel) { Text(strings.btnEndSession) }
        }
    }
}

/** Mở màn Downloads của hệ thống — nơi file nằm trong `Download/ViShare`. */
private fun openDownloads(context: Context) {
    runCatching {
        context.startActivity(
            Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun IconChip(
    selected: Boolean,
    label: String,
    contentDescription: String,
    onClick: () -> Unit,
) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        // Chip chỉ có emoji → không có tên cho trình đọc màn hình nếu thiếu mô tả này.
        modifier = Modifier.semantics { this.contentDescription = contentDescription },
        label = { Text(label, fontSize = 18.sp) },
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SettingsCard(settings: UiSettings, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(strings.settingsTitle, style = MaterialTheme.typography.titleMedium)
        Text(strings.themeLabel, style = MaterialTheme.typography.bodySmall)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            IconChip(selected = settings.themeMode == ThemeMode.SYSTEM,
                label = "📱", contentDescription = strings.themeSystem,
                onClick = { actions.setThemeMode(ThemeMode.SYSTEM) })
            IconChip(selected = settings.themeMode == ThemeMode.LIGHT,
                label = "☀", contentDescription = strings.themeLight,
                onClick = { actions.setThemeMode(ThemeMode.LIGHT) })
            IconChip(selected = settings.themeMode == ThemeMode.DARK,
                label = "☾", contentDescription = strings.themeDark,
                onClick = { actions.setThemeMode(ThemeMode.DARK) })
        }
        Text(strings.langLabel, style = MaterialTheme.typography.bodySmall)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(
                selected = settings.language == Language.VI,
                onClick = { actions.setLanguage(Language.VI) },
                label = { Text("Tiếng Việt") },
            )
            FilterChip(
                selected = settings.language == Language.EN,
                onClick = { actions.setLanguage(Language.EN) },
                label = { Text("English") },
            )
        }
    }
}

@Composable
private fun LogCard(state: TransferUiState, strings: Strings) {
    val open = remember { mutableStateOf(false) }
    OutlinedCard(
        modifier = Modifier
            .fillMaxWidth()
            .clickable { open.value = !open.value },
    ) {
        Column(Modifier.padding(12.dp)) {
            Text(
                text = if (open.value) "${strings.logTitle}  ▲" else "${strings.logTitle}  ▼",
                style = MaterialTheme.typography.titleSmall,
            )
            if (open.value) {
                SelectionContainer {
                    Text(
                        text = state.logs.joinToString("\n"),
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

/** QR của mã mời — máy B quét bằng camera (zxing) thay dán tay. */
@Composable
private fun QrImage(payload: String) {
    val bitmap = remember(payload) { qrBitmap(payload, 512) }
    Image(
        bitmap = bitmap.asImageBitmap(),
        contentDescription = "QR",
        // QR vuông, co theo bề rộng màn hình nhưng không vượt trần để vẫn quét tốt.
        modifier = Modifier
            .fillMaxWidth()
            .widthIn(max = 320.dp)
            .aspectRatio(1f),
    )
}

private fun qrBitmap(data: String, size: Int): Bitmap {
    val matrix = QRCodeWriter().encode(data, BarcodeFormat.QR_CODE, size, size)
    val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
    for (x in 0 until size) {
        for (y in 0 until size) {
            bitmap.setPixel(x, y, if (matrix[x, y]) AndroidColor.BLACK else AndroidColor.WHITE)
        }
    }
    return bitmap
}

/** SAF picker trả Uri — UI không mở file, việc đó là logic ([TransferActions.sendFile]). */
@Composable
private fun rememberFilePicker(onPicked: (Uri) -> Unit): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri?.let(onPicked)
    }
    return { launcher.launch(arrayOf("*/*")) }
}
