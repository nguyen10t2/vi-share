package dev.vishare.app.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.DialogProperties
import dev.vishare.app.transfer.IncomingFile
import dev.vishare.app.transfer.Phase
import dev.vishare.app.transfer.TransferActions
import dev.vishare.app.transfer.TransferUiState

/**
 * Màn transfer — thuần Compose: chỉ render [TransferUiState], không giữ logic
 * (mọi thao tác đi qua [TransferActions]).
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
            Text(
                text = statusLabel(state, strings),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
            when (state.phase) {
                Phase.Idle -> RoleCard(strings, actions)
                Phase.Hosting -> HostingCard(state, strings, actions)
                Phase.Joining -> JoiningCard(state, strings, actions)
                Phase.Connecting -> ConnectingCard(strings, actions)
                Phase.Sas -> SasCard(state, strings, actions)
                Phase.Ready -> ReadyCard(state, strings, actions)
                Phase.Done -> DoneCard(state, strings, actions)
            }
            SettingsCard(settings, strings, actions)
            LogCard(state, strings)
        }
    }
    state.incoming?.let { request -> IncomingDialog(request, strings, actions) }
}

private fun statusLabel(state: TransferUiState, strings: Strings): String = when (state.phase) {
    Phase.Idle -> strings.statusReady
    Phase.Hosting -> if (state.invite == null) strings.statusCreating else strings.statusWaitingPeer
    Phase.Joining -> strings.statusJoining
    Phase.Connecting -> strings.statusConnecting
    Phase.Sas -> strings.statusSas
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
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val payload = state.invite
        if (payload == null) {
            LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            Text(strings.inviteWaiting, style = MaterialTheme.typography.bodyMedium)
            OutlinedButton(onClick = actions::receiveOverLan) { Text(strings.btnUseLan) }
            OutlinedButton(onClick = actions::cancel) { Text(strings.btnCancel) }
        } else {
            Text(strings.invitePrompt, style = MaterialTheme.typography.bodyMedium)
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
                Button(onClick = { clipboard.setText(AnnotatedString(payload)) }) { Text(strings.btnCopy) }
                OutlinedButton(onClick = actions::cancel) { Text(strings.btnCancel) }
            }
            // shortcut: credential P2P cho máy kia join-by-credentials — gỡ cùng màn PoC ở v0.1.0
            OutlinedButton(onClick = actions::showCredentials) { Text("P2P info") }
            state.credentials?.let { Text(it, fontFamily = FontFamily.Monospace, fontSize = 12.sp) }
        }
    }
}

@Composable
private fun JoiningCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(strings.joinTitle, style = MaterialTheme.typography.titleMedium)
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
private fun ConnectingCard(strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
        Text(strings.connectingText, style = MaterialTheme.typography.bodyMedium)
        OutlinedButton(onClick = actions::cancel) { Text(strings.btnCancel) }
    }
}

@Composable
private fun SasCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    Column(
        Modifier.padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(strings.sasTitle, style = MaterialTheme.typography.titleMedium)
        Text(
            text = state.sas,
            fontFamily = FontFamily.Monospace,
            style = MaterialTheme.typography.displaySmall,
            letterSpacing = 4.sp,
        )
        Text(strings.sasHint, style = MaterialTheme.typography.bodySmall)
        if (state.busy) {
            CircularProgressIndicator(modifier = Modifier.size(24.dp))
            Text(strings.sasWaiting, style = MaterialTheme.typography.bodySmall)
        } else {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = actions::confirmPairing) { Text(strings.btnMatch) }
                OutlinedButton(
                    onClick = actions::rejectPairing,
                    colors = ButtonDefaults.outlinedButtonColors(
                        contentColor = MaterialTheme.colorScheme.error,
                    ),
                ) { Text(strings.btnMismatch) }
            }
        }
    }
}

@Composable
private fun ReadyCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    val picker = rememberFilePicker(actions::sendFile)
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val progress = state.progress
        when {
            progress != null && progress.total > 0 -> {
                Text("${progress.filename} — ${progress.percent}%", style = MaterialTheme.typography.titleSmall)
                LinearProgressIndicator(
                    progress = { progress.percent / 100f },
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    "${strings.sentLabel} ${progress.sent}/${progress.total} B",
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            state.isHost -> {
                Text(strings.hostWaiting, style = MaterialTheme.typography.bodyMedium)
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
            state.busy -> {
                Text(strings.sendingText, style = MaterialTheme.typography.bodyMedium)
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
            else -> Button(onClick = { picker() }) { Text(strings.btnPickFile) }
        }
        OutlinedButton(onClick = actions::cancel) { Text(strings.btnEndSession) }
    }
}

@Composable
private fun DoneCard(state: TransferUiState, strings: Strings, actions: TransferActions) = Card(modifier = Modifier.fillMaxWidth()) {
    val picker = rememberFilePicker(actions::sendFile)
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(strings.doneTitle, style = MaterialTheme.typography.titleMedium)
        Text(
            text = if (state.resultOk) state.result.orEmpty() else strings.resultError,
            fontFamily = FontFamily.Monospace,
            fontSize = 12.sp,
            modifier = Modifier.fillMaxWidth(),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (state.isHost) {
                Button(onClick = actions::continueAfterDone) { Text(strings.btnReceiveMore) }
            } else {
                Button(onClick = { picker() }) { Text(strings.btnSendMore) }
            }
            OutlinedButton(onClick = actions::cancel) { Text(strings.btnEndSession) }
        }
    }
}

@Composable
private fun IncomingDialog(request: IncomingFile, strings: Strings, actions: TransferActions) {
    AlertDialog(
        onDismissRequest = {}, // không có nút bỏ qua — security.md §6
        properties = DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false),
        title = { Text(strings.dialogTitle) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(request.name, style = MaterialTheme.typography.titleSmall)
                Text("${request.size} B", style = MaterialTheme.typography.bodySmall)
                Text(
                    "blake3 ${request.blake3.take(16)}…",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                )
            }
        },
        confirmButton = { Button(onClick = actions::acceptIncoming) { Text(strings.btnAccept) } },
        dismissButton = {
            OutlinedButton(
                onClick = actions::declineIncoming,
                colors = ButtonDefaults.outlinedButtonColors(
                    contentColor = MaterialTheme.colorScheme.error,
                ),
            ) { Text(strings.btnDecline) }
        },
    )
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
        label = { Text(label, fontSize = 18.sp) },
        modifier = Modifier.padding(end = 0.dp),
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

/** SAF picker trả Uri — UI không mở file, việc đó là logic ([TransferActions.sendFile]). */
@Composable
private fun rememberFilePicker(onPicked: (Uri) -> Unit): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri?.let(onPicked)
    }
    return { launcher.launch(arrayOf("*/*")) }
}
