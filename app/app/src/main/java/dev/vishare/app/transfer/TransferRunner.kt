package dev.vishare.app.transfer

import android.content.Context
import android.os.ParcelFileDescriptor
import android.util.Log
import dev.vishare.app.TestConfig
import dev.vishare.app.p2p.P2pController
import dev.vishare.app.smoke.FdHandover
import uniffi.vishare_ffi.IncomingInfo
import uniffi.vishare_ffi.Session
import java.io.File
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Headless file transfer between 2 devices, driven by adb broadcasts — no UI.
 * Role A: create P2P group, host Session, save the incoming file.
 * Role B: join group, connect to the QR invitation, send a file.
 *
 * shortcut: QR/SAS confirmation is done via adb (`HOST`, `CLIENT <payload>`,
 * `CONFIRM`) because the UI lives in a different MVP. Upgrade when that UI lands.
 */
class TransferRunner(private val context: Context) {
    init {
        // JNA không tự load .so từ jniLibs trên Android — giống QuicSmoke.init().
        System.loadLibrary("vishare_ffi")
    }

    private val log: (String) -> Unit = { Log.i(TAG, it) }
    private val executor = Executors.newCachedThreadPool()
    private val p2p = P2pController(context.applicationContext, log).also {
        it.onGroupFormed = { if (started.compareAndSet(false, true)) executor.execute { hostSession() } }
        it.onConnected = { if (started.compareAndSet(false, true)) executor.execute { clientSession() } }
    }
    private val started = AtomicBoolean(false)

    @Volatile private var session: Session? = null
    @Volatile private var pendingPayload: String? = null
    @Volatile private var role: String? = null
    @Volatile private var forcedAddress: String? = null

    fun start() = p2p.register()

    /** Dọn group P2P cũ (createGroup trả failed=2 nếu group vẫn còn). */
    fun reset() {
        session?.closeSession()
        session = null
        started.set(false)
        forcedAddress = null
        p2p.removeGroup()
    }

    fun stop() {
        session?.closeSession()
        session = null
        started.set(false)
        p2p.unregister()
    }

    /** A: create Wi-Fi Direct group, then host Session on the p2p interface. */
    fun host() {
        session?.closeSession()
        session = null
        started.set(false)
        role = ROLE_HOST
        p2p.createGroup()
    }

    /** A over the existing Wi-Fi LAN — fallback when this OEM blocks P2P discovery. */
    fun hostLan() = executor.execute {
        val address = NetworkInterface.getByName("wlan0")?.inetAddresses?.toList()
            ?.filterIsInstance<Inet4Address>()?.firstOrNull()?.hostAddress
        if (address.isNullOrEmpty()) return@execute log("LAN HOST: no wlan0 address")
        if (!started.compareAndSet(false, true)) return@execute
        role = ROLE_HOST
        forcedAddress = address
        log("LAN HOST: using $address")
        hostSession()
    }

    /** B: remember the QR payload from adb, then discover/connect to the GO. */
    fun client(payload: String) {
        session?.closeSession()
        session = null
        started.set(false)
        role = ROLE_CLIENT
        pendingPayload = payload
        p2p.discoverPeers()
    }

    /** B over Wi-Fi LAN — connect directly with the QR payload, skip P2P discovery. */
    fun clientLan(payload: String) {
        session?.closeSession()
        started.set(false)
        role = ROLE_CLIENT
        pendingPayload = payload
        if (started.compareAndSet(false, true)) executor.execute { clientSession() }
    }

    /** Both sides: finish SAS confirmation, then send/receive the file. */
    fun confirm() = executor.execute {
        val active = session
        if (active == null) {
            log("CONFIRM: no active session")
            return@execute
        }
        try {
            log("SAS=${active.sas()} state=${active.state()}")
            active.confirm(CONFIRM_TIMEOUT_SEC.toUInt())
            log("Paired: state=${active.state()}")
            if (role == ROLE_HOST) receiveFile(active) else sendFile(active)
        } catch (error: Exception) {
            log("CONFIRM failed: ${error.javaClass.simpleName}:${error.message}")
        }
    }

    private fun hostSession() {
        val address = forcedAddress ?: p2p.localP2pAddress?.hostAddress
        if (address.isNullOrEmpty()) return log("HOST: no p2p address yet")
        val socket = try {
            FdHandover.serverSocket(address, TestConfig.UDP_PORT)
        } catch (error: Exception) {
            return log("HOST: bind failed: ${error.javaClass.simpleName}:${error.message}")
        }
        log("HOST: socket bound $address:${TestConfig.UDP_PORT}")
        log("HOST: ${FdHandover.tryBindP2pNetwork(p2p.findP2pNetwork(), socket)}")
        val fd = FdHandover.detach(socket).fd
        try {
            val active = Session.hostFromFd(fd, address, DEVICE_NAME)
            session = active
            val payload = active.invitationPayload()
            log("INVITATION=$payload")
            executor.execute {
                try {
                    log("accept: waiting")
                    active.accept(TestConfig.ACCEPT_TIMEOUT_SEC.toUInt())
                    log("accept: ok SAS=${active.sas()} state=${active.state()}")
                } catch (error: Exception) {
                    log("accept failed: ${error.javaClass.simpleName}:${error.message}")
                }
            }
        } catch (error: Exception) {
            log("HOST failed: ${error.javaClass.simpleName}:${error.message}")
        }
    }

    private fun clientSession() {
        val payload = pendingPayload ?: return log("CLIENT: missing invitation payload")
        val active = try {
            Session.client(payload, DEVICE_NAME)
        } catch (error: Exception) {
            return log("CLIENT failed: ${error.javaClass.simpleName}:${error.message}")
        }
        session = active
        executor.execute {
            try {
                active.connect(CONFIRM_TIMEOUT_SEC.toUInt())
                log("connect: ok SAS=${active.sas()} state=${active.state()}")
            } catch (error: Exception) {
                log("connect failed: ${error.javaClass.simpleName}:${error.message}")
            }
        }
    }

    /** A: wait for B's transfer, open destination FD with a sanitized basename. */
    private fun receiveFile(active: Session) {
        val request: IncomingInfo = try {
            active.nextRequest(REQUEST_TIMEOUT_SEC.toUInt())
                ?: return log("receive: no request within ${REQUEST_TIMEOUT_SEC}s")
        } catch (error: Exception) {
            return log("receive failed: ${error.javaClass.simpleName}:${error.message}")
        }
        log("receive: filename=${request.filename} size=${request.size} blake3=${request.blake3}")
        val name = safeName(request.filename)
        val dir = File(context.getExternalFilesDir(null), "received").also { it.mkdirs() }
        val target = File(dir, name)
        val fd = ParcelFileDescriptor.open(
            target,
            ParcelFileDescriptor.MODE_CREATE or ParcelFileDescriptor.MODE_WRITE_ONLY or
                ParcelFileDescriptor.MODE_TRUNCATE,
        ).detachFd()
        try {
            active.acceptTransfer(request.fileId, fd)
            val result = active.waitResult(RESULT_TIMEOUT_SEC.toUInt())
            log("receive done: $result path=${target.absolutePath} bytes=${target.length()}")
        } catch (error: Exception) {
            log("receive failed: ${error.javaClass.simpleName}:${error.message}")
        }
    }

    /** B: send a deterministic 1 MB test file. */
    private fun sendFile(active: Session) {
        val source = File(context.getExternalFilesDir(null), "sample.bin")
        if (!source.exists()) {
            val bytes = ByteArray(SAMPLE_SIZE) { (it % 251).toByte() }
            source.writeBytes(bytes)
            log("sample created: ${source.absolutePath} size=${source.length()}")
        }
        val fd = ParcelFileDescriptor.open(source, ParcelFileDescriptor.MODE_READ_ONLY).detachFd()
        try {
            log("send result: ${active.requestTransfer(fd, source.name)}")
        } catch (error: Exception) {
            log("send failed: ${error.javaClass.simpleName}:${error.message}")
        }
    }

    /** Strip any path component and control characters — never trust peer metadata. */
    private fun safeName(raw: String): String {
        val base = raw.substringAfterLast('/').substringAfterLast('\\')
            .filterNot { it.isISOControl() }
            .trim()
        return if (base.isEmpty() || base == "." || base == "..") "received.bin" else base
    }

    private companion object {
        const val TAG = "ViShareTransfer"
        const val DEVICE_NAME = "ViShare PoC"
        const val ROLE_HOST = "host"
        const val ROLE_CLIENT = "client"
        const val SAMPLE_SIZE = 1_048_576
        const val CONFIRM_TIMEOUT_SEC = 120u
        const val REQUEST_TIMEOUT_SEC = 120u
        const val RESULT_TIMEOUT_SEC = 300u
    }
}
