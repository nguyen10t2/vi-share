package dev.vishare.app.ui

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import android.net.Uri
import android.app.DownloadManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.DarkMode
import androidx.compose.material.icons.outlined.Error
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.LightMode
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.graphics.createBitmap
import androidx.core.graphics.set
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import dev.vishare.app.transfer.Phase
import dev.vishare.app.transfer.Problem
import dev.vishare.app.transfer.ProblemKind
import dev.vishare.app.transfer.ReceivedFile
import dev.vishare.app.transfer.TransferActions
import dev.vishare.app.transfer.TransferItem
import dev.vishare.app.transfer.TransferStatus
import dev.vishare.app.transfer.TransferUiState

/** Chiều rộng tối đa cột nội dung — tablet không kéo bẹt. */
private val CONTENT_MAX = 620.dp

/**
 * Màn transfer — thuần Compose: chỉ render [TransferUiState], thao tác qua [TransferActions].
 *
 * Hết vai trò Nhận/Gửi: ghép nối bằng QR rồi ai truyền cho ai cũng được. Giao diện
 * hiện đại với **đảo nổi** dưới đáy (quét QR + đổi giao diện + đổi ngôn ngữ).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TransferScreen(
    state: TransferUiState,
    strings: Strings,
    settings: UiSettings,
    actions: TransferActions,
) {
    val scanLauncher = rememberLauncherForActivityResult(ScanContract()) { result ->
        result.contents?.let(actions::onQrScanned)
    }
    val filePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri?.let(actions::sendFile)
    }
    val sheetOpen = remember { mutableStateOf(false) }
    val scan = {
        scanLauncher.launch(
            ScanOptions()
                .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                .setOrientationLocked(false)
                .setPrompt(strings.cdScanQr),
        )
    }

    Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Box(Modifier.fillMaxSize()) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .navigationBarsPadding()
                    .padding(horizontal = 20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Column(
                    modifier = Modifier.widthIn(max = CONTENT_MAX).fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Spacer(Modifier.height(28.dp))
                    BrandHeader()
                    state.problem?.let { problem ->
                        Spacer(Modifier.height(16.dp))
                        ProblemCard(problem, strings, actions::dismissProblem)
                    }
                    Spacer(Modifier.height(24.dp))
                    when (state.phase) {
                        Phase.Idle -> Hero(
                            strings,
                            onScan = scan,
                            onShowQr = { sheetOpen.value = false; actions.showMyQr() })

                        Phase.Hosting -> HostingCard(state, strings, actions)
                        Phase.Connecting -> ConnectingCard(state, strings, actions)
                        Phase.Connected -> ConnectedCard(
                            state,
                            strings,
                            actions,
                            onSend = { filePicker.launch(arrayOf("*/*")) })
                    }
                    if (state.phase == Phase.Connected) {
                        Spacer(Modifier.height(20.dp))
                        ChatSection(state.chatMessages, state.peerName, strings)
                    }
                    Spacer(Modifier.height(24.dp))
                    FeedSection(state, strings)
                    if (state.phase == Phase.Connected && state.receivedFiles.isNotEmpty()) {
                        Spacer(Modifier.height(20.dp))
                        ReceivedSection(state.receivedFiles, strings)
                    }
                    Spacer(Modifier.height(120.dp)) // chừa chỗ cho đảo nổi
                }
            }

            Island(
                settings = settings,
                strings = strings,
                onQr = { sheetOpen.value = true },
                onToggleTheme = actions::toggleTheme,
                onToggleLanguage = actions::toggleLanguage,
                modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 18.dp),
            )
        }
    }

    if (sheetOpen.value) {
        ModalBottomSheet(onDismissRequest = { sheetOpen.value = false }) {
            PairingSheet(
                strings = strings,
                onScan = { sheetOpen.value = false; scan() },
                onShowQr = { sheetOpen.value = false; actions.showMyQr() },
            )
        }
    }

}

@Composable
private fun BrandHeader() {
    Text("ViShare", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
}

// ── Hero / các trạng thái ──────────────────────────────────────────────────

/** Băng lỗi luôn hiện trên màn chính. */
@Composable
private fun ProblemCard(problem: Problem, strings: Strings, onDismiss: () -> Unit) {
    val message = when (problem.kind) {
        ProblemKind.QrExpired -> strings.problemQrExpired
        ProblemKind.QrInvalid -> strings.problemQrInvalid
        ProblemKind.HostQrExpired -> strings.problemHostQrExpired
        ProblemKind.HostUnavailable -> strings.problemHostUnavailable
        ProblemKind.WifiDisabled -> strings.problemWifiDisabled
        ProblemKind.WifiPermissionMissing -> strings.problemWifiPermissionMissing
        ProblemKind.PeerUnreachable -> strings.problemPeerUnreachable
        ProblemKind.PeerDisconnected -> strings.problemPeerDisconnected
        ProblemKind.TransferFailed -> strings.problemTransferFailed
        ProblemKind.SendBusy -> strings.problemSendBusy
    }
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(18.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    Icons.Outlined.Error,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onErrorContainer,
                    modifier = Modifier.size(22.dp),
                )
                Spacer(Modifier.width(10.dp))
                Text(
                    message,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onErrorContainer,
                )
            }
            problem.detail?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                    color = MaterialTheme.colorScheme.onErrorContainer.copy(alpha = 0.8f),
                )
            }
            TextButton(
                onClick = onDismiss,
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onErrorContainer),
            ) { Text(strings.btnDismiss) }
        }
    }
}

@Composable
private fun Hero(strings: Strings, onScan: () -> Unit, onShowQr: () -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Surface(shape = CircleShape, color = MaterialTheme.colorScheme.primaryContainer) {
            Icon(
                Icons.Outlined.QrCodeScanner,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onPrimaryContainer,
                modifier = Modifier.padding(28.dp).size(88.dp),
            )
        }
        Text(strings.heroTitle, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold)
        Text(
            strings.heroBody,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Button(onClick = onScan, modifier = Modifier.fillMaxWidth().height(52.dp)) {
            Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
            Text(strings.btnScan, style = MaterialTheme.typography.titleMedium)
        }
        FilledTonalButton(onClick = onShowQr, modifier = Modifier.fillMaxWidth().height(52.dp)) {
            Text(strings.btnShowQr, style = MaterialTheme.typography.titleMedium)
        }
    }
}

@Composable
private fun HostingCard(state: TransferUiState, strings: Strings, actions: TransferActions) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(strings.hostingTitle, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        val payload = state.invite
        if (payload == null) {
            // Chưa có mã (đang dựng phiên/nhóm Wi-Fi) — hiện chờ rõ ràng + luôn có nút Huỷ.
            CircularProgressIndicator(modifier = Modifier.size(48.dp))
            Text(
                strings.hostingBody,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        } else if (state.inviteExpired) {
            // Mã cũ đã chết — không hiện QR để máy kia quét nhầm.
            Icon(
                Icons.Outlined.Error,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.error,
                modifier = Modifier.size(48.dp),
            )
            Text(
                strings.hostingExpired,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(onClick = actions::showMyQr) { Text(strings.btnNewQr) }
                OutlinedButton(onClick = actions::endSession) { Text(strings.btnCancel) }
            }
        } else {
            Text(
                strings.hostingBody,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            QrImage(payload)
            val context = LocalContext.current
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                FilledTonalButton(onClick = { copyToClipboard(context, payload) }) { Text(strings.btnCopy) }
                OutlinedButton(onClick = actions::endSession) { Text(strings.btnCancel) }
            }
        }
    }
}

@Composable
private fun ConnectingCard(state: TransferUiState, strings: Strings, actions: TransferActions) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
        LinearProgressIndicator(modifier = Modifier.fillMaxWidth().height(4.dp))
        Text(strings.connectingTitle, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        if (state.sas.isNotEmpty()) {
            SasChip(state.sas, strings)
        }
        OutlinedButton(onClick = actions::endSession) { Text(strings.btnCancel) }
    }
}

@Composable
private fun ConnectedCard(state: TransferUiState, strings: Strings, actions: TransferActions, onSend: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Card(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(24.dp),
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer),
        ) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        Icons.Outlined.CheckCircle,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(26.dp),
                    )
                    Spacer(Modifier.width(10.dp))
                    Text(
                        "${strings.connectedWith} ${state.peerName ?: "…"}",
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                if (state.sas.isNotEmpty()) {
                    Text(
                        "${strings.sasTitle}: ${state.sas}",
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                    Text(
                        strings.sasHint,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f),
                    )
                }
                Button(onClick = onSend, modifier = Modifier.fillMaxWidth().height(50.dp)) {
                    Icon(Icons.AutoMirrored.Outlined.Send, contentDescription = null, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(strings.btnSendFile, style = MaterialTheme.typography.titleMedium)
                }
                TextButton(onClick = actions::endSession) { Text(strings.btnEndSession) }
            }
        }
    }
}

@Composable
private fun SasChip(sas: String, strings: Strings) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(
            strings.sasTitle,
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Text(
            sas,
            fontFamily = FontFamily.Monospace,
            fontSize = 32.sp,
            letterSpacing = 4.sp,
            fontWeight = FontWeight.Medium
        )
        Text(
            strings.sasHint,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
}

// ── Chat nhận được trong phiên ─────────────────────────────────────────────

@Composable
private fun ChatSection(messages: List<String>, peerName: String?, strings: Strings) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
        Text(strings.chatTitle, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        if (messages.isEmpty()) {
            Text(strings.chatEmpty, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        } else {
            messages.forEach { message ->
                Card(modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(16.dp)) {
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(peerName ?: "ViShare", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(message, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        }
    }
}

// ── Feed 2 chiều ───────────────────────────────────────────────────────────

@Composable
private fun FeedSection(state: TransferUiState, strings: Strings) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(
            strings.feedTitle,
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.fillMaxWidth(),
        )
        if (state.transfers.isEmpty()) {
            Text(
                strings.feedEmpty,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            state.transfers.asReversed().forEach { item -> TransferRow(item, strings) }
        }
    }
}

@Composable
private fun TransferRow(item: TransferItem, strings: Strings) {
    val statusText = when (item.status) {
        TransferStatus.Queued -> strings.statusQueued
        TransferStatus.Sending -> strings.statusSending
        TransferStatus.Receiving -> strings.statusReceiving
        TransferStatus.Done -> if (item.outgoing) strings.statusSent else strings.statusReceived
        TransferStatus.Failed -> strings.statusFailed
    }
    Card(modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(18.dp)) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    imageVector = when {
                        item.status == TransferStatus.Failed -> Icons.Outlined.Error
                        item.outgoing -> Icons.AutoMirrored.Outlined.Send
                        else -> Icons.Outlined.FileDownload
                    },
                    contentDescription = null,
                    tint = when (item.status) {
                        TransferStatus.Failed -> MaterialTheme.colorScheme.error
                        TransferStatus.Done -> MaterialTheme.colorScheme.primary
                        else -> MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    modifier = Modifier.size(22.dp),
                )
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        item.name,
                        style = MaterialTheme.typography.titleSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        "$statusText · ${formatSize(item.size)}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (item.status == TransferStatus.Sending || item.status == TransferStatus.Receiving) {
                LinearProgressIndicator(
                    progress = { item.progress / 100f },
                    modifier = Modifier.fillMaxWidth().height(4.dp),
                )
                Text(
                    "${formatSize(item.sent)} / ${formatSize(item.size)}" +
                            if (item.speedBytesPerSec > 0) " · ${formatSpeed(item.speedBytesPerSec)}" else "",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (item.status == TransferStatus.Done && item.speedBytesPerSec > 0) {
                Text(
                    "${strings.speedLabel}: ${formatSpeed(item.speedBytesPerSec)}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (item.status == TransferStatus.Failed && item.error != null) {
                Text(
                    item.error,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
    }
}

// ── File đã nhận trong phiên ───────────────────────────────────────────────

@Composable
private fun ReceivedSection(files: List<ReceivedFile>, strings: Strings) {
    val context = LocalContext.current
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(
            strings.receivedTitle,
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.fillMaxWidth(),
        )
        files.asReversed().forEach { file ->
            Card(modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(18.dp)) {
                Row(
                    modifier = Modifier.padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            file.name,
                            style = MaterialTheme.typography.titleSmall,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            "${formatSize(file.size)} · ${formatDuration(file.durationMs)}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    IconButton(onClick = { openDownloads(context) }) {
                        Icon(
                            Icons.Outlined.FolderOpen,
                            contentDescription = strings.btnOpenFolder,
                            tint = MaterialTheme.colorScheme.primary,
                        )
                    }
                }
            }
        }
    }
}

// ── Đảo nổi (sidebar ngang) ────────────────────────────────────────────────

@Composable
private fun Island(
    settings: UiSettings,
    strings: Strings,
    onQr: () -> Unit,
    onToggleTheme: () -> Unit,
    onToggleLanguage: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(32.dp),
        color = MaterialTheme.colorScheme.surfaceVariant,
        shadowElevation = 12.dp,
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            // Nút quét QR — icon lớn nhất, kiểu app ngân hàng.
            Surface(shape = CircleShape, color = MaterialTheme.colorScheme.primary) {
                IconButton(onClick = onQr, modifier = Modifier.size(52.dp)) {
                    Icon(
                        Icons.Outlined.QrCodeScanner,
                        contentDescription = strings.cdScanQr,
                        tint = MaterialTheme.colorScheme.onPrimary,
                        modifier = Modifier.size(28.dp),
                    )
                }
            }
            Spacer(Modifier.width(6.dp))
            IconButton(onClick = onToggleTheme, modifier = Modifier.size(44.dp)) {
                Icon(
                    imageVector = if (settings.themeMode == ThemeMode.DARK) Icons.Outlined.LightMode else Icons.Outlined.DarkMode,
                    contentDescription = strings.cdTheme,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(24.dp),
                )
            }
            LangPill(settings.language, strings, onToggleLanguage)
        }
    }
}

/** Ngôn ngữ dạng viên thuốc "vi | en" — viền bo tròn, không icon. */
@Composable
private fun LangPill(language: Language, strings: Strings, onToggle: () -> Unit) {
    val shape = RoundedCornerShape(50)
    Row(
        modifier = Modifier
            .clip(shape)
            .background(MaterialTheme.colorScheme.surface)
            .clickable(onClick = onToggle)
            .padding(horizontal = 4.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LangSeg(label = strings.langVi, selected = language == Language.VI, shape = shape)
        LangSeg(label = strings.langEn, selected = language == Language.EN, shape = shape)
    }
}

@Composable
private fun LangSeg(label: String, selected: Boolean, shape: androidx.compose.ui.graphics.Shape) {
    Box(
        modifier = Modifier
            .clip(shape)
            .background(if (selected) MaterialTheme.colorScheme.primary else Color.Transparent)
            .padding(horizontal = 12.dp, vertical = 5.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            style = MaterialTheme.typography.labelLarge,
            fontWeight = FontWeight.SemiBold,
            color = if (selected) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

// ── Sheet chọn cách ghép nối ───────────────────────────────────────────────

@Composable
private fun PairingSheet(strings: Strings, onScan: () -> Unit, onShowQr: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text(strings.sheetTitle, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        SheetRow(Icons.Outlined.QrCodeScanner, strings.btnScan, strings.sheetScanDesc, onScan)
        SheetRow(Icons.AutoMirrored.Outlined.Send, strings.btnShowQr, strings.sheetShowQrDesc, onShowQr)
    }
}

@Composable
private fun SheetRow(icon: ImageVector, title: String, desc: String, onClick: () -> Unit) {
    Card(modifier = Modifier.fillMaxWidth().clickable(onClick = onClick), shape = RoundedCornerShape(18.dp)) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(
                icon,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(26.dp)
            )
            Spacer(Modifier.width(14.dp))
            Column {
                Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                Text(
                    desc,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }
    }
}

// ── QR + tiện ích ──────────────────────────────────────────────────────────

@Composable
private fun QrImage(payload: String) {
    val bitmap = remember(payload) { qrBitmap(payload, 512) }
    Image(
        bitmap = bitmap.asImageBitmap(),
        contentDescription = "QR",
        modifier = Modifier
            .fillMaxWidth()
            .widthIn(max = 300.dp)
            .aspectRatio(1f)
            .clip(RoundedCornerShape(20.dp)),
    )
}

private fun qrBitmap(data: String, size: Int): Bitmap {
    val matrix = QRCodeWriter().encode(data, BarcodeFormat.QR_CODE, size, size)
    val bitmap = createBitmap(size, size, Bitmap.Config.ARGB_8888)
    for (x in 0 until size) {
        for (y in 0 until size) {
            bitmap[x, y] = if (matrix[x, y]) AndroidColor.BLACK else AndroidColor.WHITE
        }
    }
    return bitmap
}

/** Dán mã mời vào clipboard (API hệ thống, không dùng API deprecated). */
private fun copyToClipboard(context: Context, text: String) {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
    clipboard.setPrimaryClip(android.content.ClipData.newPlainText("vishare-invite", text))
}

/** Mở màn Downloads của hệ thống — nơi file nằm trong `Download/ViShare`. */
private fun openDownloads(context: Context) {
    runCatching {
        context.startActivity(
            Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}
