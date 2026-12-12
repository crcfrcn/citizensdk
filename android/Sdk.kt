package org.citizen.sdk

import android.content.Context
import java.nio.ByteBuffer
import java.nio.CharBuffer
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.util.concurrent.CompletableFuture
import java.util.concurrent.atomic.AtomicBoolean
import android.database.Cursor
import android.database.sqlite.SQLiteCursor
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteDatabaseLockedException
import android.os.SystemClock
import android.util.Log
import android.database.sqlite.SQLiteProgram
import java.io.File
import java.io.RandomAccessFile
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.attribute.BasicFileAttributes
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import androidx.fragment.app.FragmentActivity
import java.math.BigInteger
import android.Manifest
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.view.Surface
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.core.content.ContextCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import java.nio.ByteOrder
import java.util.concurrent.CompletionException
import java.util.concurrent.ExecutionException
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.lifecycle.Lifecycle
import java.lang.ref.WeakReference
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.spec.MGF1ParameterSpec
import java.security.spec.X509EncodedKeySpec
import java.util.IdentityHashMap
import java.util.LinkedHashMap
import java.util.concurrent.atomic.AtomicLong
import javax.crypto.Cipher
import javax.crypto.spec.OAEPParameterSpec
import javax.crypto.spec.PSource

private const val TX_LOG_TAG = "CitizenSdkTx"
private val transferTraceId = Regex("0x[0-9a-f]{32}")

private inline fun txTrace(stage: String, fields: () -> String) {
    if (Log.isLoggable(TX_LOG_TAG, Log.DEBUG)) {
        Log.d(TX_LOG_TAG, "CITIZENSDK_ANDROID_TX_DIAG stage=$stage mono_ns=${SystemClock.elapsedRealtimeNanos()} ${fields()}")
    }
}

private inline fun <T> txMeasure(stage: String, fields: () -> String, block: () -> T): T {
    if (!Log.isLoggable(TX_LOG_TAG, Log.DEBUG)) return block()
    val correlation = fields()
    val start = SystemClock.elapsedRealtimeNanos()
    txTrace(stage) { "phase=start $correlation" }
    var success = false
    try {
        return block().also { success = true }
    } finally {
        txTrace(stage) {
            "phase=end elapsed_us=${(SystemClock.elapsedRealtimeNanos() - start) / 1_000} success=$success $correlation"
        }
    }
}

// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.




// 声明并协调JNI绑定调用，保持原生方法签名和回调生命周期。 / Declare and coordinate JNI binding calls, maintain native method signatures and callback lifecycle.

/** 唯一JNI声明；业务直接由CitizenSdk调用Core，不携带业务转发方法。 / The only JNI declaration; the business is directly called by CitizenSdk to Core, and does not carry the business forwarding method. */
internal object Bindings {

        init { System.loadLibrary("citizensdk_jni") }

        @JvmStatic external fun defaultAccountDerivation(): Int



        // 中文注释：类本身仍是SDK内部实现；这些@JvmStatic JNI成员必须使用JVM public名称， / Chinese annotation: The class itself is still an internal implementation of SDK; these @JvmStatic JNI members must use the JVM public name,
        // 否则Kotlin会给internal成员追加模块后缀，破坏C++ RegisterNatives唯一准确表。 / Otherwise, Kotlin will add module suffixes to internal members and destroy the unique and accurate table of C++ RegisterNatives.
        @JvmStatic
        external fun validateModules(modules: Int)

        @JvmStatic
        external fun verifySignature(accountId: ByteArray, signature: ByteArray, message: ByteArray): Boolean

        @JvmStatic
        external fun storeGeneration(host: Host, action: Int, index: Int, generation: ByteArray, operation: ByteArray): Boolean

        @JvmStatic
        external fun storeGenerations(host: Host): ByteArray

        @JvmStatic
        external fun encodeSigningPayload(kind: Int, fields: ByteArray, payload: ByteArray): ByteArray

        @JvmStatic
        external fun completeVaultStatus(nativeBridge: Long, hostOperationId: Long, errorCode: Int)

    @JvmStatic external fun nativeCreate(
        context: Context,
        hostServices: Host,
        countryCode: String,
        networkConfig: ByteArray,
        scope: String,
        modules: Int,
    ): Long
    @JvmStatic external fun nativeNetworkInfo(countryCode: String, networkConfig: ByteArray, modules: Int): ByteArray
    @JvmStatic external fun nativeStorageOpen(countryCode: String, networkConfig: ByteArray, root: ByteArray, isolated: Boolean, modules: Int): Long
    @JvmStatic external fun nativeStorageInfo(handle: Long): ByteArray
    @JvmStatic external fun nativeStorageClose(handle: Long)
    @JvmStatic external fun nativeBind(bridge: Long, owner: CitizenSdk)
    @JvmStatic external fun nativeLifecycle(bridge: Long): Int
    @JvmStatic external fun nativeCapabilities(bridge: Long): CitizenSdkCapabilities
    @JvmStatic external fun nativeRefreshCapabilities(bridge: Long): Long
    @JvmStatic external fun nativeStart(bridge: Long): Long
    @JvmStatic external fun nativeStop(bridge: Long): Long
    @JvmStatic external fun nativeCancel(bridge: Long, coreRequestId: Long): Boolean
    @JvmStatic external fun nativeGetFinalizedHead(bridge: Long): Long
    @JvmStatic external fun nativeGetSyncStatus(bridge: Long): Long
    @JvmStatic external fun nativeGetBestHead(bridge: Long): Long
    @JvmStatic external fun nativeGetFinalizedBlockAt(bridge: Long, number: Long): Long
    @JvmStatic external fun nativeResolveFinalizedBlock(bridge: Long, hash: ByteArray, number: Long): Long
    @JvmStatic external fun nativeGetBlockHeader(bridge: Long, hash: ByteArray, number: Long, finality: Int): Long
    @JvmStatic external fun nativeGetBlockBody(bridge: Long, hash: ByteArray, number: Long, finality: Int): Long
    @JvmStatic external fun nativeGetRuntimeContext(bridge: Long, hash: ByteArray, number: Long, finality: Int): Long
    @JvmStatic external fun nativeGetStorage(bridge: Long, hash: ByteArray, number: Long, finality: Int, key: ByteArray): Long
    @JvmStatic external fun nativeGetStorageBatch(bridge: Long, hash: ByteArray, number: Long, finality: Int, keys: Array<ByteArray>): Long
    @JvmStatic external fun nativeGetStorageKeysPaged(bridge: Long, hash: ByteArray, number: Long, finality: Int, prefix: ByteArray, startKey: ByteArray?, limit: Int): Long
    @JvmStatic external fun nativeCallRuntimeApi(bridge: Long, hash: ByteArray, number: Long, finality: Int, method: ByteArray, arguments: ByteArray): Long
    @JvmStatic external fun nativeGetSystemEvents(bridge: Long, hash: ByteArray, number: Long, finality: Int): Long
    @JvmStatic external fun nativeExportState(bridge: Long): Long
    @JvmStatic external fun nativeImportState(bridge: Long, formatVersion: Int, hash: ByteArray, number: Long, finality: Int, database: ByteArray): Long
    @JvmStatic external fun nativeGetGenesisHash(bridge: Long): ByteArray
    @JvmStatic external fun nativeGetAccountBalance(bridge: Long, accountId: ByteArray): Long
    @JvmStatic external fun nativeGetAccountBalances(bridge: Long, accountIds: ByteArray, count: Int): Long
    @JvmStatic external fun nativeGetAccountNonce(bridge: Long, accountId: ByteArray): Long
    @JvmStatic external fun nativeGetFeeSnapshot(bridge: Long): Long
    @JvmStatic external fun nativeGetWalletProfile(bridge: Long): Long
    @JvmStatic external fun nativeGetWalletState(bridge: Long): Long
    @JvmStatic external fun nativeInspectWallets(bridge: Long): Long
    @JvmStatic external fun nativeChangeDiagnostic(bridge: Long, token: Long, index: Long, action: Int, name: ByteArray?): Long
    @JvmStatic external fun nativeReleaseWalletInspection(bridge: Long, token: Long)
    @JvmStatic external fun nativeImportColdAccountId(bridge: Long, accountId: ByteArray, name: ByteArray): Long
    @JvmStatic external fun nativeImportColdAccountCc58(bridge: Long, address: ByteArray, name: ByteArray): Long
    @JvmStatic external fun nativeReorderWalletAccounts(bridge: Long, expectedRevision: Long, accountIds: ByteArray, count: Int): Long
    @JvmStatic external fun nativeSetActiveWallet(bridge: Long, revision: Long, walletIndex: Long): Long
    @JvmStatic external fun nativeRenameWallet(bridge: Long, revision: Long, walletIndex: Long, name: ByteArray): Long
    @JvmStatic external fun nativeRenameAccount(bridge: Long, accountId: ByteArray, name: ByteArray): Long
    @JvmStatic external fun nativeDeleteAccount(bridge: Long, accountId: ByteArray): Long
    @JvmStatic external fun nativeOpenPrivateKeyView(bridge: Long, accountId: ByteArray, buffer: PrivateKeyReceiver): LongArray
    @JvmStatic external fun nativeRevealPrivateKeyView(bridge: Long, viewId: Long)
    @JvmStatic external fun nativeCancelPrivateKeyView(bridge: Long, viewId: Long)
    @JvmStatic external fun nativeFinishPrivateKeyView(bridge: Long, viewId: Long)
    @JvmStatic external fun nativeReleasePrivateKeyViewContext(context: Long)
    @JvmStatic external fun nativeSetActiveWalletAccount(bridge: Long, accountId: ByteArray): Long
    @JvmStatic external fun nativeRenameWalletAccount(bridge: Long, accountId: ByteArray, name: ByteArray): Long
    @JvmStatic external fun nativeDeleteWalletAccount(bridge: Long, accountId: ByteArray): Long
    @JvmStatic external fun nativeDeleteWallet(bridge: Long): Long
    @JvmStatic external fun nativeSignAndDeleteWallet(bridge: Long): Long
    @JvmStatic external fun nativeReconcileWalletCleanup(bridge: Long): Long
    @JvmStatic external fun nativeSignWalletPayload(bridge: Long, accountId: ByteArray, message: ByteArray): Long
    @JvmStatic external fun nativeBeginSigning(
        bridge: Long,
        accountId: ByteArray,
        payload: ByteArray,
        transform: Int,
        domain: ByteArray,
        externalSignerTransport: Int,
        opaqueAction: Int,
        ttlSeconds: Long,
    ): Long
    @JvmStatic external fun nativeConsumeExternalSignature(
        bridge: Long,
        sessionId: ByteArray,
        response: ByteArray,
    ): Long
    @JvmStatic external fun nativeCancelSigningSession(bridge: Long, sessionId: ByteArray): Boolean
    @JvmStatic external fun nativeBeginDefaultAccountChange(
        bridge: Long,
        expectedRevision: Long,
        accountIds: ByteArray,
        count: Int,
        ttlSeconds: Long,
    ): Long
    @JvmStatic external fun nativeConsumeDefaultAccountChange(
        bridge: Long,
        sessionId: ByteArray,
        response: ByteArray,
    ): Long
    @JvmStatic external fun nativeQrTransportOpen(mode: Int, text: ByteArray): Long
    @JvmStatic external fun nativeQrTransportStep(handle: Long, text: ByteArray): ByteArray
    @JvmStatic external fun nativeQrTransportClose(handle: Long)
    @JvmStatic external fun nativeQrResetScan(bridge: Long)
    @JvmStatic external fun nativeQrParse(bridge: Long, text: ByteArray): ByteArray
    @JvmStatic external fun nativeQrEncodeDocument(bridge: Long, input: ByteArray): ByteArray
    @JvmStatic external fun nativeQrPrepareAccountAuthorization(bridge: Long, action: Int, payload: ByteArray, accountId: ByteArray): ByteArray
    @JvmStatic external fun nativeQrCreateSignRequest(bridge: Long, action: Int, accountId: ByteArray, payload: ByteArray, ttl: Long): ByteArray
    @JvmStatic external fun nativeReviewQrSignRequest(bridge: Long, text: ByteArray): Long
    @JvmStatic external fun nativeSignQrRequest(bridge: Long, token: Long): Long
    @JvmStatic external fun nativeReleaseQrReview(bridge: Long, token: Long)
    @JvmStatic external fun nativeQrValidateSignResponse(bridge: Long, sessionId: ByteArray, response: ByteArray)
    @JvmStatic external fun nativeQrConsumeSignResponse(bridge: Long, text: ByteArray): ByteArray
    @JvmStatic external fun nativeQrCancelSignRequest(bridge: Long, requestId: ByteArray): Boolean
    @JvmStatic external fun nativeQrEncodeAccountId(bridge: Long, accountId: ByteArray): ByteArray
    @JvmStatic external fun nativeQrDecodeLuminance(bridge: Long, data: ByteArray, width: Int, height: Int, rowStride: Int, all: Boolean): ByteArray
    @JvmStatic external fun nativeQrEncode(bridge: Long, text: ByteArray, scale: Int): ByteArray
    @JvmStatic external fun nativeOnchainTransfer(bridge: Long, request: ByteArray): Long
    @JvmStatic external fun nativeCitizenPay(bridge: Long, request: ByteArray): Long
    @JvmStatic external fun nativePrepareTransaction(
        bridge: Long,
        source: ByteArray,
        callData: ByteArray,
    ): Long
    @JvmStatic external fun nativeReleasePreparedTransaction(bridge: Long, token: Long)
    @JvmStatic external fun nativeExecutePreparedTransaction(bridge: Long, token: Long): Long
    @JvmStatic external fun nativeConsumePreparedTransactionQrResponse(
        bridge: Long, executionId: ByteArray, response: ByteArray,
    ): Long
    @JvmStatic external fun nativeCancelPreparedTransactionExecution(bridge: Long, executionId: ByteArray)
    @JvmStatic external fun nativeGetTransactionHistory(bridge: Long, beforeExecutionId: ByteArray?, limit: Int): Long
    @JvmStatic external fun nativeSyncTransactionHistory(bridge: Long): Long
    @JvmStatic external fun nativePrepareWalletCreation(bridge: Long, wordCount: Int, password: ByteArray): Long
    @JvmStatic external fun nativeValidateWalletInput(kind: Int, input: ByteArray, wordCount: Int): IntArray
    @JvmStatic external fun nativeWalletWordSuggestions(prefix: ByteArray): ByteArray
    @JvmStatic external fun nativeImportWallet(bridge: Long, mnemonic: ByteArray, password: ByteArray): Long
    @JvmStatic external fun nativeAddWalletAccounts(
        bridge: Long,
        mnemonic: ByteArray,
        password: ByteArray,
        indices: IntArray,
        algorithm: Int,
    ): Long
    @JvmStatic external fun nativeCopyPreparedMnemonic(bridge: Long, token: Long): ByteArray
    @JvmStatic external fun nativeAddNextWalletAccount(bridge: Long, mnemonic: ByteArray, password: ByteArray, algorithm: Int): Long
    @JvmStatic external fun nativeCommitPreparedWallet(bridge: Long, token: Long): Long
    @JvmStatic external fun nativeReleasePreparedWallet(bridge: Long, token: Long)
    @JvmStatic external fun nativeDestroy(bridge: Long)
    @JvmStatic external fun nativeEstimateFee(bridge:Long,result:Long,low:Long,high:Long):Array<CitizenU128>
    @JvmStatic external fun nativeReadResult(bridge:Long,result:Long):Any?
    @JvmStatic external fun nativeReleaseCompletion(bridge:Long,result:Long,keep:Boolean)

}


/** 唯一 native 调用/销毁准入状态。失败后保持 closing，只允许精确重试销毁。 / The only native call/destroy access status. Keep closing after failure, and only allow precise retry and destruction. */
internal class Calls {
    private val gate = Any()
    private var active = 0
    private var closing = false
    private var destroying = false
    private var closed = false

    fun isClosed(): Boolean = synchronized(gate) { closed }

    fun <T> call(body: () -> T): T {
        synchronized(gate) {
            check(!closing && !closed) { "CitizenSDK native bridge is closing or closed" }
            active += 1
        }
        try { return body() }
        finally { synchronized(gate) { active -= 1 } }
    }

    // 回调持有准入直到其结果释放完成。关闭期间由 JNI 归还未接收的结果。
    fun callback(body: () -> Unit): Boolean {
        synchronized(gate) {
            if (closing || closed) return false
            active += 1
        }
        try {
            body()
            return true
        } finally {
            synchronized(gate) { active -= 1 }
        }
    }

    fun close(destroy: () -> Unit) {
        synchronized(gate) {
            if (closed) return
            if (destroying || active != 0) throw CitizenSdkException(
                CitizenSdkErrorCode.BUSY, "CitizenSDK native call or close is active",
            )
            closing = true
            destroying = true
        }
        try {
            // 禁止在 gate 内等待 callback-clear：回调可能同步重入 call/close。 / It is forbidden to wait for callback-clear in the gate: the callback may re-enter call/close synchronously.
            destroy()
            synchronized(gate) { closed = true }
        } finally {
            synchronized(gate) { destroying = false }
        }
    }
}

// 持有Core结果及原生引用，按消费结果释放所有权。 / Hold Core results and native references, and release ownership according to consumption results.

internal class CoreResult(val handle:Long,val value:Any?,private val release:(Boolean)->Unit):AutoCloseable {
    private val closed=AtomicBoolean(false)
    private var kept=false
    fun keep(){check(!closed.get());kept=true}
    override fun close(){if(closed.compareAndSet(false,true))release(kept)}
}

// 保存可清零的敏感字节，限制复制和关闭后的访问。 / Save sensitive bytes that can be cleared to zero, and restrict access after copying and closing.




/** 有界敏感输入的短时JVM字节缓冲，使用后按原所有权清零。 / The short-time JVM byte buffer of bounded sensitive input is cleared according to the original ownership after use. */
internal class SensitiveBytes private constructor(
    private val value: ByteArray,
) : AutoCloseable {
    private val closed = AtomicBoolean(false)

    fun <T> use(block: (ByteArray) -> T): T {
        check(!closed.get()) { "sensitive bytes are closed" }
        return try {
            block(value)
        } finally {
            close()
        }
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) value.fill(0)
    }

    companion object {
        fun utf8(text: CharSequence): SensitiveBytes {
            // 仅使用一个固定大小的暂存缓冲区；粘贴的超长秘密输入必须在按输入长度分配 UTF-8 内存或复制到 JNI 之前被拒绝。
            // Use one fixed-size staging buffer. A pasted oversized secret is
            // rejected before any proportional UTF-8 allocation or JNI copy.
            val encoded = ByteBuffer.allocate(InputLimits.MAX_WALLET_SECRET_BYTES)
            return try {
                val encoder = StandardCharsets.UTF_8.newEncoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                val input = CharBuffer.wrap(text)
                val encodedResult = encoder.encode(input, encoded, true)
                if (encodedResult.isOverflow) throw tooLarge()
                if (encodedResult.isError) encodedResult.throwException()
                val flushResult = encoder.flush(encoded)
                if (flushResult.isOverflow) throw tooLarge()
                if (flushResult.isError) flushResult.throwException()
                encoded.flip()
                val bytes = ByteArray(encoded.remaining())
                encoded.get(bytes)
                SensitiveBytes(bytes)
            } catch (error: CitizenSdkException) {
                throw error
            } catch (error: Throwable) {
                throw CitizenSdkException(
                    CitizenSdkErrorCode.INVALID_ARGUMENT,
                    "wallet secret is not valid UTF-8 text",
                    error,
                )
            } finally {
                encoded.clear()
                while (encoded.hasRemaining()) encoded.put(0)
            }
        }

        fun empty(): SensitiveBytes = SensitiveBytes(ByteArray(0))

        private fun tooLarge() = CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "wallet secret exceeds ${InputLimits.MAX_WALLET_SECRET_BYTES} UTF-8 bytes",
        )
    }
}

// 关联Core异步请求与完成事件，协调取消、结果释放和排空。 / Correlate asynchronous Core requests with completion events, coordinating cancellation, result release, and draining.




/** 按准确请求 ID 进行受理关联；禁止根据回调先后顺序建立请求关联。 / Exact request-ID admission bridge; no callback is associated by ordering. */
internal class RequestRouter(
    private val cancelNative: (Long) -> Boolean,
) : AutoCloseable {
    private val releaseResult:(CoreResult)->Unit={it.close()}
    private class Pending<T>(
        val future: CompletableFuture<T>,
        val decode: (CoreResult) -> T,
    ) {
        val deliveryGate = Any()
        val deliveries = ArrayDeque<Delivery>()
        var draining = false
    }

    private sealed class Delivery {
        class Completion(val decoded: Result<CoreResult>) : Delivery()
    }

    private val gate = Any()
    private val closed = AtomicBoolean(false)
    private val pending = HashMap<Long, Pending<*>>()
    private val earlyCompletions = HashMap<Long, Result<CoreResult>>()
    private var admissionInProgress = false
    private var queuedDeliveries = 0

    fun <T> submit(begin: () -> Long, decode: (CoreResult) -> T): CompletableFuture<T> =
        submitOperation(begin, decode).future

    fun <T> submitOperation(
        begin: () -> Long,
        decode: (CoreResult) -> T,
    ): CitizenSdkOperation<T> {
        check(!closed.get()) { "CitizenSdk request router is closed" }
        var coreRequestId=0L
        val future = CompletableFuture<T>()
        val entry = Pending(future, decode)
        var drainEntry: Pending<*>? = null
        synchronized(gate) {
            check(!closed.get()) { "CitizenSdk request router is closed" }
            // 隔着C电话保持入场门是故意的。 罗马字母的第一个字母 在返回块之前进行回调；同一线程 重新进入测试回调保留在确切的早期映射中。
            // Holding the admission gate across the C call is intentional. A
            // callback that races before return blocks here; a same-thread
            // reentrant test callback is retained in the exact early map.
            admissionInProgress = true
            coreRequestId = try {
                begin()
            } catch (error: Throwable) {
                // 同一时间只有一个受理操作拥有准入门；这些映射中的任何重入回调均属于受理失败的操作，因未向调用方返回操作，不能对外暴露。
                // Only one admission owns the gate. Any reentrant callback in
                // these maps belongs to the failed admission and cannot be
                // exposed because no operation was returned to the caller.
                earlyCompletions.values.forEach { it.getOrNull()?.let(releaseResult) }
                earlyCompletions.clear()
                throw error
            } finally {
                admissionInProgress = false
            }
            check(coreRequestId != 0L) { "Core returned reserved request ID 0" }
            check(pending.put(coreRequestId, entry) == null) { "Core request ID was reused" }

            earlyCompletions.remove(coreRequestId)?.let { decoded ->
                pending.remove(coreRequestId)

                if (enqueue(entry, Delivery.Completion(decoded))) drainEntry = entry
            }
        }
        drainEntry?.let(::drain)
        val operationId=java.lang.Long.toUnsignedString(coreRequestId)
        return CitizenSdkOperation(operationId, future) { cancel(operationId) }
    }

    fun onCompletion(coreRequestId: Long, decoded: Result<CoreResult>) {
        val drainEntry = synchronized(gate) {
            if (!pending.containsKey(coreRequestId)) {
                if (admissionInProgress) {
                    check(earlyCompletions.put(coreRequestId, decoded) == null) {
                        "Core delivered duplicate completion"
                    }
                } else { decoded.getOrNull()?.let(releaseResult) }
                null
            } else {
                val entry = checkNotNull(pending.remove(coreRequestId))

                if (enqueue(entry, Delivery.Completion(decoded))) entry else null
            }
        }
        drainEntry?.let(::drain)
    }

    fun requireIdle() = synchronized(gate) {
        if (pending.isNotEmpty() || earlyCompletions.isNotEmpty() || queuedDeliveries != 0
        ) {
            throw CitizenSdkException(CitizenSdkErrorCode.BUSY, "CitizenSDK still owns asynchronous requests")
        }
    }

    fun cancel(operationId:String):Boolean {
        if(!operationId.matches(Regex("^[1-9][0-9]{0,19}$")))return false
        val request=try{java.lang.Long.parseUnsignedLong(operationId)}catch(_:NumberFormatException){return false}
        return synchronized(gate){if(!pending.containsKey(request))false else cancelNative(request)}
    }


    override fun close() {
        synchronized(gate) {
            requireIdle()
            closed.set(true)
        }
    }

    @Suppress("UNCHECKED_CAST")
    private fun deliverCompletion(entryValue: Pending<*>, decoded: Result<CoreResult>) {
        val entry = entryValue as Pending<Any?>
        if (decoded.exceptionOrNull() != null) {
            entry.future.completeExceptionally(checkNotNull(decoded.exceptionOrNull()))
            return
        }
        var projected: Any? = null
        var cleanupAttempted = false
        fun releaseOwned() {
            if (cleanupAttempted) return
            cleanupAttempted = true
            val owned = projected
            // 已构造公开资源时从其唯一close路径归还，避免Core已释放而门面登记仍存活。 / When the public resource has been constructed, it is returned from its unique close path to avoid that the Core has been released and the facade registration is still alive.
            if (owned is AutoCloseable) owned.close() else decoded.getOrNull()?.let(releaseResult)
        }
        try {
            if (entry.future.isDone) { releaseOwned(); return }
            projected = entry.decode(checkNotNull(decoded.getOrNull()))
            if (!entry.future.complete(projected)) releaseOwned()
        } catch (error: Throwable) {
            try { releaseOwned() } catch (cleanup: Throwable) {
                if (cleanup !== error) error.addSuppressed(cleanup)
            }
            entry.future.completeExceptionally(
                if (error is CitizenSdkException) error else CitizenSdkException(
                    CitizenSdkErrorCode.INTEGRITY,
                    "CitizenSDK result did not match the accepted operation",
                    error,
                ),
            )
        } finally {decoded.getOrNull()?.close()}
    }

    /** 按受理顺序排队，至多选出一个不持锁执行的排空者。 / Queues under admission order and elects at most one lock-free drainer. */
    private fun enqueue(entry: Pending<*>, delivery: Delivery): Boolean =
        synchronized(entry.deliveryGate) {
            // 每个呼叫者都拥有这里的路由器入口。 / Every caller owns the router admission gate here.
            queuedDeliveries += 1
            entry.deliveries.addLast(delivery)
            if (entry.draining) false else {
                entry.draining = true
                true
            }
        }

    private fun drain(entry: Pending<*>) {
        while (true) {
            val delivery = synchronized(entry.deliveryGate) {
                if (entry.deliveries.isEmpty()) {
                    entry.draining = false
                    return
                }
                entry.deliveries.removeFirst()
            }
            when (delivery) {
                is Delivery.Completion -> {
                    // 运行 CompletableFuture 回调之前，Core 已到达终态，因此续体可以关闭此时已经空闲的 SDK。
                    // Core is terminal before CompletableFuture callbacks run;
                    // a continuation may therefore close the now-idle SDK.
                    synchronized(gate) { queuedDeliveries -= 1 }
                    deliverCompletion(entry, delivery.decoded)
                }
            }
        }
    }


}
// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.



// 以Android数据库实现Core宿主存储，管理事务、连接锁和失效连接。 / Implement Core host storage with the Android database, managing transactions, connection locks, and invalidated connections.



/** SQLite连接与文件锁资源；schema、记录和CAS由Rust唯一实现。 / SQLite connection and file lock resources; schema, record and CAS are uniquely implemented by Rust. */
internal class Database(private val directory: File, secure: Boolean = false) : AutoCloseable {
    private val lock = ReentrantLock(true)
    private val database: SQLiteDatabase
    init {
        check(directory.exists() || directory.mkdirs()) { "unable to create CitizenSDK storage directory" }
        database = SQLiteDatabase.openDatabase(
            File(directory, if (secure) "secure-state.sqlite3" else "public-state.sqlite3").absolutePath,
            null, SQLiteDatabase.CREATE_IF_NECESSARY or SQLiteDatabase.NO_LOCALIZED_COLLATORS,
        )
    }
    private var failed = false
    fun acquire() {
        lock.lock()
        if (failed) { lock.unlock(); throw CitizenSdkException(CitizenSdkErrorCode.STORAGE, "SQLite resource is retired") }
    }
    fun release() {
        try {
            if (database.inTransaction()) {
                // 未排空的事务不能成为下一请求的可见状态；退休连接，禁止重开或降级。 / An undrained transaction must not become visible state for the next request; retire the connection without reopening or downgrading it.
                failed = true
                database.close()
                throw CitizenSdkException(CitizenSdkErrorCode.STORAGE, "SQLite transaction did not end")
            }
        } finally { lock.unlock() }
    }
    fun begin() { database.beginTransactionNonExclusive() }
    fun end(commit: Boolean) {
        if (commit) database.setTransactionSuccessful()
        database.endTransaction()
    }
    fun wal() {
        val budget = database.rawQuery("PRAGMA busy_timeout", null).use { cursor ->
            check(cursor.moveToFirst()) { "SQLite busy timeout is missing" }
            cursor.getLong(0).also { check(it in 0..Int.MAX_VALUE.toLong()) }
        }
        val deadline = SystemClock.elapsedRealtime() + budget
        var failure: Throwable? = null
        try {
            while (true) {
                val remaining = (deadline - SystemClock.elapsedRealtime()).coerceAtLeast(0)
                database.rawQuery("PRAGMA busy_timeout=$remaining", null).use { check(it.moveToFirst()) }
                try {
                    check(database.enableWriteAheadLogging()) { "SQLite WAL is unavailable" }
                    database.rawQuery("PRAGMA journal_mode", null).use {
                        check(it.moveToFirst() && it.getString(0) == "wal") { "SQLite WAL mode differs" }
                    }
                    return
                } catch (locked: SQLiteDatabaseLockedException) {
                    if (database.inTransaction() || SystemClock.elapsedRealtime() >= deadline) throw locked
                }
                Thread.sleep(1)
            }
        } catch (error: Throwable) {
            failure = error
            throw error
        } finally {
            try { database.rawQuery("PRAGMA busy_timeout=$budget", null).use { check(it.moveToFirst()) } }
            catch (restore: Throwable) { if (failure != null) failure.addSuppressed(restore) else throw restore }
        }
    }
    private fun bind(program: SQLiteProgram, values: Array<Any?>) {
        values.forEachIndexed { i, value -> when (value) {
            null -> program.bindNull(i + 1)
            is Long -> program.bindLong(i + 1, value)
            is String -> program.bindString(i + 1, value)
            is ByteArray -> program.bindBlob(i + 1, value)
            else -> throw CitizenSdkException(CitizenSdkErrorCode.INVALID_ARGUMENT, "SQLite parameter type differs")
        } }
    }
    fun cursor(sql: String, values: Array<Any?>): Cursor {
        require(sql.length in 1..65536 && values.size <= 16)
        return database.rawQueryWithFactory(
        { _, driver, table, query -> bind(query, values); SQLiteCursor(driver, table, query) },
        sql, emptyArray(), "",
    )
    }
    fun execute(sql: String, values: Array<Any?>): Long {
        require(sql.length in 1..65536 && values.size <= 16)
        if (sql.equals("PRAGMA foreign_keys=ON", ignoreCase = true)) {
            database.setForeignKeyConstraintsEnabled(true)
            return 0
        }
        if (sql.trimStart().startsWith("PRAGMA", ignoreCase = true)) {
            cursor(sql, values).use { while (it.moveToNext()) Unit }
            return 0
        }
        return database.compileStatement(sql).use { bind(it, values); it.executeUpdateDelete().toLong() }
    }
    /** 同进程统一 owner 加操作系统文件锁，覆盖数据库状态与物理 Keystore 的跨进程副作用。 / Unify the owner and the operating system file lock with the same process to cover the cross-process side effects of the database status and physical Keystore. */
    fun <T> withVaultLock(body: () -> T): T {
        val file = File(directory, "vault.lock")
        val path = file.toPath()
        val processLock = vaultLocks.computeIfAbsent(file.absolutePath) { ReentrantLock() }
        return processLock.withLock {
            if (Files.isSymbolicLink(path)) throw IllegalStateException("CitizenSDK vault lock is a link")
            RandomAccessFile(file, "rw").use { owner ->
                file.setReadable(false, false); file.setWritable(false, false)
                file.setReadable(true, true); file.setWritable(true, true)
                val attributes = Files.readAttributes(
                    path,
                    BasicFileAttributes::class.java,
                    LinkOption.NOFOLLOW_LINKS,
                )
                check(attributes.isRegularFile && !attributes.isSymbolicLink) {
                    "CitizenSDK vault lock is not a regular file"
                }
                owner.channel.lock().use { body() }
            }
        }
    }


    override fun close() = lock.withLock { database.close() }
    companion object { private val vaultLocks = ConcurrentHashMap<String, ReentrantLock>() }
}
// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.




// 定位Android安装包内的链资产和正式SDK资源。 / Locate the chain assets and official SDK resources in the Android installation package.



internal object Assets {
    fun load(context: Context, countryCode: String): ByteArray {
        require(Regex("[A-Z]{2}").matches(countryCode)) { "invalid country code" }
        val name = "citizenchain-" + countryCode.lowercase(java.util.Locale.ROOT) + ".json"
        return context.assets.open("chains/$name").use { input ->
            input.readBytes().also {
                require(it.isNotEmpty() && it.size <= 16 * 1024 * 1024) { "invalid country file size" }
            }
        }
    }
}

// 向Core提供Android存储和金库宿主服务，并维持请求线程边界。 / Provide Android storage and vault host services to Core while preserving request thread boundaries.




/** JNI 私有宿主：按模块延迟创建类型化存储和 KEK/DEK 金库，关闭只释放已创建资源。 / Private JNI host: lazily create typed storage and the KEK/DEK vault by module; closure releases only resources that were created. */
internal class Host(context: Context, private val modules: Int = CitizenSdkModules.FULL, private val storageRoot: File? = null, network: org.citizen.sdk.CitizenNetwork? = null) : AutoCloseable {
    private var publicStoreClosed = false
    private var secureStoreClosed = false
    private var storageReleased = false
    // 回调首次使用时才创建资源，核心拒绝非法组合前不得产生数据库或金库副作用。 / Create resources only when a callback first uses them; rejecting an invalid combination in Core must not first cause database or vault side effects.
    private val usesSecrets = modules and (CitizenSdkModules.WALLET or CitizenSdkModules.SIGNING) != 0
    private val needsNetwork = modules and (CitizenSdkModules.CHAIN or CitizenSdkModules.WALLET or CitizenSdkModules.SIGNING) != 0
    private val storageLease: Long = if (needsNetwork) {
        val selected = requireNotNull(network) { "network snapshot is required" }
        val base = (storageRoot ?: File(context.noBackupFilesDir, "citizensdk")).canonicalFile
        Bindings.nativeStorageOpen(selected.countryCode, selected.bytes(), base.path.toByteArray(Charsets.UTF_8), storageRoot != null, modules)
    } else 0L
    private val storageInfo by lazy { org.json.JSONObject(String(Bindings.nativeStorageInfo(storageLease), Charsets.UTF_8)) }
    val scope: String get() = if (storageLease == 0L) "" else storageInfo.getString("scope")
    val keyNamespace: String get() = if (storageLease == 0L || storageInfo.getBoolean("legacy")) "" else scope.replace('/', '_')
    private val root by lazy { if (storageLease == 0L) storageRoot ?: File(context.noBackupFilesDir,"citizensdk") else File(storageInfo.getString("path")) }
    private val databaseDelegate = lazy {
        check(modules and (CitizenSdkModules.CHAIN or CitizenSdkModules.HISTORY) != 0) {
            "public store is not selected"
        }
        Database(File(root, "public"))
    }
    private val secureDatabaseDelegate = lazy {
        check(usesSecrets) { "secure store is not selected" }
        Database(File(root, "secure"), secure = true)
    }
    @Volatile var walletPrompt = Vault.Prompt(
        "Verify your identity", "Verify your identity to add these accounts.",
        "Verify your identity to authorize this wallet operation.", context.getString(android.R.string.cancel),
    )
    private val vaultDelegate = lazy { Vault(context, this) }
    private val database by databaseDelegate
    private val secureDatabase by secureDatabaseDelegate
    private val vault by vaultDelegate
    private val authenticationGate = Any()
    private data class PrivateKeyAuthentication(val host: java.lang.ref.WeakReference<FragmentActivity>, var cancelled: Boolean = false)
    private val privateKeyAuthentications = HashMap<Long, PrivateKeyAuthentication>()

    fun registerPrivateKeyAuthentication(operationId: Long, activity: FragmentActivity): Int = synchronized(authenticationGate) {
        if (operationId == 0L || privateKeyAuthentications.containsKey(operationId)) {
            return@synchronized CitizenSdkErrorCode.INTEGRITY.value
        }
        privateKeyAuthentications[operationId] = PrivateKeyAuthentication(java.lang.ref.WeakReference(activity))
        CitizenSdkErrorCode.OK.value
    }
    fun isPrivateKeyAuthenticationActive(operationId: Long, activity: FragmentActivity): Boolean {
        val allowed = synchronized(authenticationGate) {
            privateKeyAuthentications[operationId]?.let { !it.cancelled && it.host.get() === activity } == true
        }
        return allowed && vaultDelegate.isInitialized() && vault.isAuthenticationActive(operationId, activity)
    }
    fun cancelPrivateKeyAuthentication(operationId: Long) {
        synchronized(authenticationGate) {
            if (!privateKeyAuthentications.containsKey(operationId)) return
            privateKeyAuthentications[operationId]?.cancelled = true
            if (vaultDelegate.isInitialized()) vault.cancelAuthentication(operationId)
        }
    }
    fun releasePrivateKeyAuthentication(operationId: Long) {
        synchronized(authenticationGate) { privateKeyAuthentications.remove(operationId) }
        if (vaultDelegate.isInitialized()) vault.releasePrivateKeyAuthentication(operationId)
    }

    fun attachActivity(activity: FragmentActivity) { if (usesSecrets) vault.attachActivity(activity) }
    fun privateKeyActivity(): FragmentActivity? = if (usesSecrets) vault.currentActivity() else null
    fun detachActivity(activity: FragmentActivity) { if (vaultDelegate.isInitialized()) vault.detachActivity(activity) }
    fun whenActivityReady(callback: () -> Unit): AutoCloseable =
        if (usesSecrets) vault.whenActivityReady(callback) else AutoCloseable {}
    fun setActivityReadinessListener(listener: (() -> Unit)?) {
        if (usesSecrets && (listener != null || vaultDelegate.isInitialized())) vault.setReadinessListener(listener)
    }

    // JNI在已有Rust请求线程附着JVM并持有此锁，整次job不切换线程。 / JNI Attaches JVM To The Existing Rust Request Thread And Holds This Lock, And The Whole Job Does Not Switch Threads.
    private fun resource(secure: Boolean) = if (secure) secureDatabase else database
    fun databaseLock(secure: Boolean): Int = status { resource(secure).acquire() }
    fun databaseUnlock(secure: Boolean): Int = status { resource(secure).release() }
    fun databaseBegin(secure: Boolean): Int = status { resource(secure).begin() }
    fun databaseEnd(secure: Boolean, commit: Boolean): Int = status { resource(secure).end(commit) }
    fun databaseWal(secure: Boolean): Int = status { resource(secure).wal() }
    fun databaseExecute(secure: Boolean, sql: String, values: Array<Any?>): Long = resource(secure).execute(sql, values)
    fun databaseCursor(secure: Boolean, sql: String, values: Array<Any?>): android.database.Cursor = resource(secure).cursor(sql, values)

    fun hasAnyWalletKey(walletIndex: Int): Boolean = vault.hasAnyWalletKey(walletIndex)
    fun ensureGeneration(index: Int, generation: ByteArray, operation: ByteArray): Boolean =
        Bindings.storeGeneration(this, 1, index, generation, operation)
    fun isGenerationActive(index: Int, generation: ByteArray): Boolean =
        Bindings.storeGeneration(this, 2, index, generation, ByteArray(16))
    fun retireGeneration(index: Int, generation: ByteArray, operation: ByteArray) {
        Bindings.storeGeneration(this, 4, index, generation, operation)
    }
    fun vaultGenerations(): List<Pair<Int, ByteArray>> {
        val bytes = Bindings.storeGenerations(this)
        check(bytes.size % 20 == 0 && bytes.size / 20 <= 65536)
        val buffer = ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        return List(bytes.size / 20) { val index = buffer.int; val generation = ByteArray(16); buffer.get(generation); index to generation }
    }
    fun <T> withVaultLock(body: () -> T): T = secureDatabase.withVaultLock(body)

    @Suppress("unused")
    fun vaultAvailability(): Int = vault.availability()

    @Suppress("unused")
    fun ensureWalletKek(
        walletIndex: Int,
        generation: ByteArray,
        provisioningOperationId: ByteArray,
    ): Int = status { vault.ensureWalletKek(walletIndex, generation, provisioningOperationId) }

    @Suppress("unused")
    fun hasWalletKek(walletIndex: Int, generation: ByteArray): Boolean =
        vault.hasWalletKek(walletIndex, generation)

    @Suppress("unused")
    fun wrapDek(
        walletIndex: Int,
        generation: ByteArray,
        provisioningOperationId: ByteArray,
        plaintextDek: ByteBuffer,
    ): ByteArray = vault.wrapDek(walletIndex, generation, provisioningOperationId, plaintextDek)

    @Suppress("unused")
    fun authorizeAddAccounts(nativeBridge: Long, hostOperationId: Long, walletIndex: Int,
        generation: ByteArray, provisioningOperationId: ByteArray): Int = try {
        vault.authorizeAddAccounts(hostOperationId, walletIndex, generation, provisioningOperationId) { code ->
            Bindings.completeVaultStatus(nativeBridge, hostOperationId, code)
        }
        CitizenSdkErrorCode.OK.value
    } catch (error: Vault.VaultFailure) { error.code.value }
      catch (_: Throwable) { CitizenSdkErrorCode.INTERNAL.value }

    @Suppress("unused")
    fun unwrapDek(
        nativeBridge: Long,
        hostOperationId: Long,
        walletIndex: Int,
        generation: ByteArray,
        wrappedDek: ByteArray,
        plaintextDekOut: ByteBuffer,
    ): Int = try {
        synchronized(authenticationGate) {
            val privateRequest = privateKeyAuthentications[hostOperationId]
            if (privateRequest?.cancelled == true || privateRequest != null && privateRequest.host.get() == null) throw Vault.VaultFailure(
                CitizenSdkErrorCode.AUTHENTICATION_CANCELLED, "private key authentication was cancelled",
            )
            vault.unwrapDek(hostOperationId, privateRequest != null, privateRequest?.host?.get(),
                walletIndex, generation, wrappedDek, plaintextDekOut) { errorCode ->
                Bindings.completeVaultStatus(nativeBridge, hostOperationId, errorCode)
            }
        }
        CitizenSdkErrorCode.OK.value
    } catch (error: Vault.VaultFailure) {
        error.code.value
    } catch (_: Throwable) {
        CitizenSdkErrorCode.INTERNAL.value
    }

    @Suppress("unused")
    fun retireWalletKek(
        walletIndex: Int,
        generation: ByteArray,
        cleanupOperationId: ByteArray,
    ): Int = status { vault.retireWalletKek(walletIndex, generation, cleanupOperationId) }

    @Synchronized override fun close() {
        if (storageReleased) return
        if (vaultDelegate.isInitialized()) vault.setReadinessListener(null)
        if (!publicStoreClosed) {
            if (databaseDelegate.isInitialized()) database.close()
            publicStoreClosed = true
        }
        if (!secureStoreClosed) {
            if (secureDatabaseDelegate.isInitialized()) secureDatabase.close()
            secureStoreClosed = true
        }
        if (storageLease != 0L) Bindings.nativeStorageClose(storageLease)
        storageReleased = true
    }

    private inline fun status(block: () -> Unit): Int = try {
        block()
        CitizenSdkErrorCode.OK.value
    } catch (error: Vault.VaultFailure) {
        error.code.value
    } catch (_: Throwable) {
        CitizenSdkErrorCode.STORAGE.value
    }
}
// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.



// 定义Android公开SDK数据模型及钱包输入校验结果。 / Define the Android public SDK data model and wallet input verification results.



enum class CitizenSdkLifecycle { CREATED, IMPORTING_STATE, STARTING, RUNNING, START_FAILED, STOPPED, DISPOSED }
enum class CitizenFinality { BEST, FINALIZED }
enum class CitizenWalletOrigin { CREATED, IMPORTED }
enum class CitizenWalletSignMode { HOT, COLD }
/** 与Core闭集数值一一对应；文字展示由宿主决定。 / Map one to one to the closed set of Core numeric values; the host determines their displayed text. */
enum class CitizenWalletInputReason {
    VALID, INPUT_TOO_LONG, WORD_COUNT, UNKNOWN_WORD, CHECKSUM,
    PASSWORD_FORMAT, MNEMONIC_FORMAT, PASSWORD_LENGTH, PASSWORD_NORMALIZATION,
}
data class CitizenWalletInputValidation(val reason: CitizenWalletInputReason, val position: Int?) {
    val isValid: Boolean get() = reason == CitizenWalletInputReason.VALID
}
enum class CitizenSigningTransform { RAW, SUBSTRATE_SIGNING_PAYLOAD, BLAKE2_DOMAIN }
enum class CitizenExternalSignerTransport { QR_V1 }
enum class CitizenTransactionResolution { FINALIZED_SUCCESS, FINALIZED_FAILED, POOL_REJECTED }
enum class CitizenTransactionHistoryStatus { PENDING, IN_BLOCK, POOL_REJECTED, FINALIZED_SUCCESS, FINALIZED_FAILED }
enum class CitizenExecutionStatus { SUCCESS, FAILED, UNVERIFIED }

enum class CitizenCapabilityName {
    CHAIN_READ,
    TRANSACTION_BUILD,
    TRANSACTION_SUBMIT,
    TRANSACTION_VERIFY,
    WALLET_PROFILE,
    LOCAL_SIGNING,
    HARDWARE_VAULT,
    USER_AUTHENTICATION,
    HISTORY,
    BACKGROUND_SYNC,
}

enum class CitizenCapabilityReason {
    NONE,
    BUILD_UNSUPPORTED,
    DEVICE_UNAVAILABLE,
    HOST_DISABLED,
    ENGINE_NOT_RUNNING,
    DEPENDENCY_NOT_READY,
    USER_AUTHENTICATION_REQUIRED,
    VAULT_LOCKED,
    CHAIN_STARTING,
    CHAIN_UNSYNCED,
    STORAGE_UNAVAILABLE,
}

/** 具有Java安全十进制表示的精确无符号128位值。 / Exact unsigned 128-bit value with a Java-safe decimal representation. */
class CitizenU128(decimal: String) {
    val decimal: String
    @get:JvmSynthetic
    internal val low: Long
    @get:JvmSynthetic
    internal val high: Long

    init {
        // 规范的u128最多有39十进制数字。 拒绝O（1） 正则表达式或BigInteger执行比例工作之前的字符串长度。
        // A canonical u128 has at most 39 decimal digits. Reject by O(1)
        // String length before regex or BigInteger performs proportional work.
        require(decimal.length in 1..MAX_DECIMAL_DIGITS) { "u128 is out of range" }
        require(decimal.matches(Regex("0|[1-9][0-9]*"))) { "u128 must be canonical unsigned decimal" }
        val value = BigInteger(decimal)
        require(value.bitLength() <= 128) { "u128 is out of range" }
        this.decimal = value.toString()
        low = value.and(MASK_64).toLong()
        high = value.shiftRight(64).toLong()
    }

    internal constructor(low: Long, high: Long) : this(
        unsignedLong(high).shiftLeft(64).or(unsignedLong(low)).toString(),
    )

    override fun equals(other: Any?): Boolean = other is CitizenU128 && decimal == other.decimal
    override fun hashCode(): Int = decimal.hashCode()
    override fun toString(): String = decimal

    companion object {
        private const val MAX_DECIMAL_DIGITS = 39
        private val MASK_64 = BigInteger.ONE.shiftLeft(64).subtract(BigInteger.ONE)
        private fun unsignedLong(value: Long): BigInteger =
            BigInteger.valueOf(value and Long.MAX_VALUE).let {
                if (value < 0) it.setBit(63) else it
            }
    }
}

class CitizenBlockRef(
    hash: ByteArray,
    val number: String,
    val finality: CitizenFinality,
) {
    private val hashValue = hash.requireSize(32, "block hash")
    fun hash(): ByteArray = hashValue.clone()
}

class CitizenChainSyncStatus(
    val peerCount: String,
    val isSyncing: Boolean,
    val isUsable: Boolean,
    val best: CitizenBlockRef,
    val finalized: CitizenBlockRef,
)

class CitizenBlockHeader(
    val block: CitizenBlockRef,
    parentHash: ByteArray,
    stateRoot: ByteArray,
    extrinsicsRoot: ByteArray,
    digest: ByteArray,
) {
    private val parentValue = parentHash.requireSize(32, "parentHash")
    private val stateValue = stateRoot.requireSize(32, "stateRoot")
    private val extrinsicsValue = extrinsicsRoot.requireSize(32, "extrinsicsRoot")
    private val digestValue = digest.clone()
    fun parentHash(): ByteArray = parentValue.clone()
    fun stateRoot(): ByteArray = stateValue.clone()
    fun extrinsicsRoot(): ByteArray = extrinsicsValue.clone()
    fun digest(): ByteArray = digestValue.clone()
}

class CitizenBlockBody(
    val block: CitizenBlockRef,
    extrinsics: List<ByteArray>,
) {
    private val values = extrinsics.map(ByteArray::clone)
    fun extrinsics(): List<ByteArray> = values.map(ByteArray::clone)
}

class CitizenRuntimeContext(
    val block: CitizenBlockRef,
    val specVersion: Long,
    val transactionVersion: Long,
    metadata: ByteArray,
) {
    private val metadataValue = metadata.clone()
    fun metadata(): ByteArray = metadataValue.clone()
}

/** 仅明确的smoldot状态传输；这不是遗留应用程序迁移信封。 / Explicit smoldot state transport only; this is not a legacy-app migration envelope. */
class CitizenChainState(
    val formatVersion: Long,
    val finalized: CitizenBlockRef,
    database: ByteArray,
) {
    init {
        require(formatVersion in 1..0xffff_ffffL) { "chain state format version must be nonzero uint32" }
        require(finalized.finality == CitizenFinality.FINALIZED) { "chain state anchor must be finalized" }
        require(database.isNotEmpty() && database.size <= 256 * 1024) { "chain state database is invalid" }
    }
    private val databaseValue = database.clone()
    fun database(): ByteArray = databaseValue.clone()
}

class CitizenCapabilityStatus(
    val name: CitizenCapabilityName,
    val reason: CitizenCapabilityReason,
    val supported: Boolean,
    val available: Boolean,
    val enabled: Boolean,
    val ready: Boolean,
)

class CitizenSdkCapabilities(
    val revision: String,
    statuses: List<CitizenCapabilityStatus>,
) {
    val statuses: List<CitizenCapabilityStatus> = statuses.toList()
}

class CitizenAccountBalance(
    val block: CitizenBlockRef,
    accountId: ByteArray,
    val freeFen: CitizenU128,
    val reservedFen: CitizenU128,
    val totalFen: CitizenU128,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

class CitizenAccountNonce(
    val bestBlock: CitizenBlockRef,
    accountId: ByteArray,
    val nonce: String,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

class CitizenFeeSnapshot(
    val bestBlock: CitizenBlockRef,
    val feeRateParts: Long,
    val minimumFeeFen: CitizenU128,
    val existentialDepositFen: CitizenU128,
    val FLAT_FEE: CitizenU128,
)

/** 同一次Core费用快照的估算投影；舍入和最低自付金额由Core计算。 */
class CitizenFeeEstimate(
    val snapshot: CitizenFeeSnapshot,
    val feeFen: CitizenU128,
    val minimumSelfPayFen: CitizenU128,
)

class CitizenWalletAccount(
    val index: Long,
    accountId: ByteArray,
    val cc58Address: String,
    val name: String?,
    val createdAtMillis: String,
    val active: Boolean,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

class CitizenWalletProfile(
    val origin: CitizenWalletOrigin,
    val walletIndex: Long,
    val createdAtMillis: String,
    masterAccountId: ByteArray,
    activeAccountId: ByteArray,
    accounts: List<CitizenWalletAccount>,
    /** 钱包级标签独立于账户0的name。 / The wallet-level label is independent of the name of account 0. */
    val walletName: String,
) {
    private val masterValue = masterAccountId.requireSize(32, "masterAccountId")
    private val activeValue = activeAccountId.requireSize(32, "activeAccountId")
    val accounts: List<CitizenWalletAccount> = accounts.toList()
    fun masterAccountId(): ByteArray = masterValue.clone()
    fun activeAccountId(): ByteArray = activeValue.clone()
}

class CitizenWalletStateAccount(
    val signMode: CitizenWalletSignMode,
    val walletIndex: Long,
    val accountIndex: Long?,
    accountId: ByteArray,
    val cc58Address: String,
    val name: String,
    val createdAtMillis: String,
    val isDefault: Boolean,
) {
    private val accountIdValue = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = accountIdValue.clone()
}

/** Core精确校验的公开关联；不能作为绕过原删除校验的权限。 / The public association of Core accurate verification; cannot be used as the permission to bypass the original deletion verification. */
class CitizenWalletCleanupTargets(accountIds: List<ByteArray>, val deleteWalletWideKey: Boolean) {
    private val identities = accountIds.map { it.requireSize(32, "accountId") }
    fun accountIds(): List<ByteArray> = identities.map { it.clone() }
}

/** 同次快照的异常事实，不参与普通签名；字节身份对外只返回副本。 / The abnormal fact of the same snapshot does not participate in ordinary signatures; the byte identity only returns a copy to the outside world. */
class CitizenWalletDiagnostic(
    val walletIndex: Long,
    val walletName: String,
    accountId: ByteArray,
    val cc58Address: String?,
    val diagnosticReason: Int,
    val signMode: CitizenWalletSignMode?,
    val cleanupTargets: CitizenWalletCleanupTargets?,
) {
    private val identity = accountId.requireSize(32, "accountId")
    fun accountId(): ByteArray = identity.clone()
}

class CitizenWalletState(
    val revision: String,
    val hotProfile: CitizenWalletProfile?,
    accounts: List<CitizenWalletStateAccount>,
    val initializationState: Int,
    val cleanupPending: Boolean,
    /** 独立付款选择，不代表默认账户或热钱包activeAccountId。 / Independent payment options do not represent the default account or hot wallet activeAccountId. */
    val activeWalletIndex: Long?,
    diagnostics: List<CitizenWalletDiagnostic> = emptyList(),
    removedAccountIds: List<ByteArray> = emptyList(),
) {
    private val removed = removedAccountIds.map { it.requireSize(32, "accountId").clone() }
    fun removedAccountIds(): List<ByteArray> = removed.map { it.clone() }
    val diagnostics: List<CitizenWalletDiagnostic> = diagnostics.toList()
    val accounts: List<CitizenWalletStateAccount> = accounts.toList()
    val defaultAccount: CitizenWalletStateAccount? get() = accounts.firstOrNull()
}

class CitizenSignature(signature: ByteArray) {
    private val value = signature.copyOf().also { require(it.size == 64 || it.size == 5261) { "invalid account signature" } }
    fun bytes(): ByteArray = value.clone()
}

class CitizenSigningIntent(
    accountId: ByteArray,
    payload: ByteArray,
    val transform: CitizenSigningTransform,
    domain: ByteArray = byteArrayOf(),
    val externalSignerTransport: CitizenExternalSignerTransport? = null,
    val opaqueAction: Int = 0,
    val ttlSeconds: Long = 120,
) {
    private val accountValue = accountId.requireSize(32, "accountId")
    private val payloadValue = payload.clone()
    private val domainValue = domain.clone()

    init {
        require(payloadValue.isNotEmpty() && payloadValue.size <= 16 * 1024 * 1024)
        require(opaqueAction in 0..0xffff && ttlSeconds in 1..300)
        require(
            (transform == CitizenSigningTransform.BLAKE2_DOMAIN && domainValue.size in 1..32) ||
                (transform != CitizenSigningTransform.BLAKE2_DOMAIN && domainValue.isEmpty()),
        )
    }

    fun accountId(): ByteArray = accountValue.clone()
    fun payload(): ByteArray = payloadValue.clone()
    fun domain(): ByteArray = domainValue.clone()
}

sealed class CitizenSigningOutcome(
    accountId: ByteArray,
    payloadHash: ByteArray,
) {
    private val accountValue = accountId.requireSize(32, "accountId")
    private val hashValue = payloadHash.requireSize(32, "payloadHash")
    fun accountId(): ByteArray = accountValue.clone()
    fun payloadHash(): ByteArray = hashValue.clone()

    class Completed(
        accountId: ByteArray,
        payloadHash: ByteArray,
        val signature: CitizenSignature,
    ) : CitizenSigningOutcome(accountId, payloadHash)

    class ExternalPending(
        accountId: ByteArray,
        payloadHash: ByteArray,
        val transport: CitizenExternalSignerTransport,
        val expiresAt: String,
        val sessionId: String,
        val transportRequest: String,
    ) : CitizenSigningOutcome(accountId, payloadHash)
}

sealed class CitizenDefaultAccountChangeOutcome(
    currentDefaultAccountId: ByteArray,
    payloadHash: ByteArray,
) {
    private val currentValue = currentDefaultAccountId.requireSize(32, "currentDefaultAccountId")
    private val hashValue = payloadHash.requireSize(32, "payloadHash")
    fun currentDefaultAccountId(): ByteArray = currentValue.clone()
    fun payloadHash(): ByteArray = hashValue.clone()

    class Completed(
        currentDefaultAccountId: ByteArray,
        payloadHash: ByteArray,
        val committedRevision: String,
    ) : CitizenDefaultAccountChangeOutcome(currentDefaultAccountId, payloadHash)

    class ExternalPending(
        currentDefaultAccountId: ByteArray,
        payloadHash: ByteArray,
        val transport: CitizenExternalSignerTransport,
        val expiresAt: String,
        val sessionId: String,
        val transportRequest: String,
    ) : CitizenDefaultAccountChangeOutcome(currentDefaultAccountId, payloadHash)
}

class CitizenExecution(
    val status: CitizenExecutionStatus,
    val reasonOrDispatchVariant: Long,
    val block: CitizenBlockRef?,
    val extrinsicIndex: Long?,
    val palletIndex: Long?,
    val errorIndex: Long?,
)

/** SDK拥有的不透明交易准备的安全投影。 / Safe projection of an SDK-owned opaque transaction preparation. */
class CitizenPreparedTransaction internal constructor(
    val preparationId: String,
    sourceAccountId: ByteArray,
    callDataHash: ByteArray,
    val bestBlock: CitizenBlockRef,
    val runtimeSpecNumber: Long,
    val transactionFormatNumber: Long,
    val nonce: String,
    @get:JvmSynthetic internal val nativeHandle:Long,
) : AutoCloseable {
    private val sourceValue = sourceAccountId.requireSize(32, "sourceAccountId")
    private val callHashValue = callDataHash.requireSize(32, "callDataHash")
    fun sourceAccountId(): ByteArray = sourceValue.clone()
    fun callDataHash(): ByteArray = callHashValue.clone()
    @JvmSynthetic internal var release:(()->Unit)?=null
    override fun close(){val action=synchronized(this){val current=release;release=null;current};action?.invoke()}
}

sealed class CitizenTransactionExecution(
    val executionId: String,
    sourceAccountId: ByteArray,
    callDataHash: ByteArray,
) {
    private val sourceValue = sourceAccountId.requireSize(32, "sourceAccountId")
    private val callHashValue = callDataHash.requireSize(32, "callDataHash")
    fun sourceAccountId(): ByteArray = sourceValue.clone()
    fun callDataHash(): ByteArray = callHashValue.clone()

    class ExternalSigningPending internal constructor(
        executionId: String,
        sourceAccountId: ByteArray,
        callDataHash: ByteArray,
        val expiresAt: String,
        val qrRequest: String,
    ) : CitizenTransactionExecution(executionId, sourceAccountId, callDataHash)

    class Completed internal constructor(
        executionId: String,
        sourceAccountId: ByteArray,
        callDataHash: ByteArray,
        transactionHash: ByteArray,
        val resolution: CitizenTransactionResolution,
        val execution: CitizenExecution?,
        val poolRejectionReason: String?,
        replacementHash: ByteArray?,
    ) : CitizenTransactionExecution(executionId, sourceAccountId, callDataHash) {
        private val transactionHashValue = transactionHash.requireSize(32, "transactionHash")
        private val replacementHashValue = replacementHash?.requireSize(32, "replacementHash")
        fun transactionHash(): ByteArray = transactionHashValue.clone()
        fun replacementHash(): ByteArray? = replacementHashValue?.clone()
    }
}

/** 一个SDK提交的交易的独立于产品的公开投影。 / Product-independent public projection of one SDK-submitted transaction. */
class CitizenTransactionHistoryRecord(
    executionId: ByteArray,
    sourceAccountId: ByteArray,
    callDataHash: ByteArray,
    transactionHash: ByteArray,
    val status: CitizenTransactionHistoryStatus,
    val block: CitizenBlockRef?,
    val execution: CitizenExecution?,
    replacementHash: ByteArray?,
    val createdAtMillis: String,
    val updatedAtMillis: String,
    val poolRejectionReason: String?,
) {
    private val executionIdValue = executionId.requireSize(16, "executionId")
    private val sourceValue = sourceAccountId.requireSize(32, "sourceAccountId")
    private val callHashValue = callDataHash.requireSize(32, "callDataHash")
    private val transactionHashValue = transactionHash.requireSize(32, "transactionHash")
    private val replacementHashValue = replacementHash?.requireSize(32, "replacementHash")
    fun executionId(): ByteArray = executionIdValue.clone()
    fun sourceAccountId(): ByteArray = sourceValue.clone()
    fun callDataHash(): ByteArray = callHashValue.clone()
    fun transactionHash(): ByteArray = transactionHashValue.clone()
    fun replacementHash(): ByteArray? = replacementHashValue?.clone()
}

/** 来自SDK的仅执行存储的最新优先确定性页面。 / Newest-first deterministic page from the SDK's execution-only store. */
class CitizenTransactionHistoryPage(
    val revision: String,
    records: List<CitizenTransactionHistoryRecord>,
    nextBeforeExecutionId: ByteArray?,
) {
    val records: List<CitizenTransactionHistoryRecord> = records.toList()
    private val nextValue = nextBeforeExecutionId?.requireSize(16, "nextBeforeExecutionId")
    fun nextBeforeExecutionId(): ByteArray? = nextValue?.clone()
}

internal fun ByteArray.requireSize(expected: Int, label: String): ByteArray {
    require(size == expected) { "$label must contain exactly $expected bytes" }
    return clone()
}

internal fun requireU64(value: String, label: String): ULong {
    require(value.length in 1..20 && value.matches(Regex("0|[1-9][0-9]*"))) {
        "$label must be canonical unsigned decimal"
    }
    return value.toULong()
}

/** 仅投影 Rust 模块位集合；依赖与非法组合由核心统一判定。 / Only project the Rust module bit set; dependency and illegal combination are uniformly determined by the core. */
object CitizenSdkModules {
    const val WALLET = 1
    const val SIGNING = 2
    const val CHAIN = 4
    const val TRANSACTIONS = 8
    const val HISTORY = 16
    const val QR = 32
    const val FULL = 63
}

enum class CitizenAccountDerivation(val value: Int) { AUTOMATIC(0), SR25519(1), MLDSA65(2) }

// 定义Android公开错误码及SDK异常。 / Define Android public error code and SDK anomalies.


/** 与`citizensdk_error_code_t`共享的稳定错误词汇。 / Stable error vocabulary shared with `citizensdk_error_code_t`. */
enum class CitizenSdkErrorCode(val value: Int) {
    OK(0),
    INVALID_ARGUMENT(1),
    INVALID_HANDLE(2),
    INVALID_STATE(3),
    UNSUPPORTED(4),
    UNAVAILABLE(5),
    NOT_READY(6),
    NOT_FOUND(7),
    CONFLICT(8),
    INTEGRITY(9),
    AUTHENTICATION_CANCELLED(10),
    AUTHENTICATION_REQUIRED(11),
    KEY_INVALIDATED(12),
    PERMISSION_DENIED(13),
    STORAGE(14),
    NETWORK(15),
    DECODE(16),
    TIMEOUT(17),
    BUSY(18),
    QUEUE_FULL(19),
    INTERNAL(20),
    PANIC(21),
    CANCELLED(22);

    companion object {
        @JvmStatic
        fun fromValue(value: Int): CitizenSdkErrorCode =
            entries.firstOrNull { it.value == value } ?: INTEGRITY
    }
}

/** 与`citizensdk_failure_stage_t`共享稳定的独立于产品的故障阶段。 / Stable product-independent failure phase shared with `citizensdk_failure_stage_t`. */
enum class CitizenSdkFailureStage(val value: Int) {
    ADMISSION(1),
    VALIDATION(2),
    AUTHENTICATION(3),
    PERSISTENCE(4),
    PROVIDER(5),
    VERIFICATION(6),
    CANCELLATION(7),
    TEARDOWN(8);

    companion object {
        @JvmStatic
        fun fromValue(value: Int): CitizenSdkFailureStage? = entries.firstOrNull { it.value == value }

        @JvmStatic
        fun fromErrorCode(code: CitizenSdkErrorCode): CitizenSdkFailureStage = when (code) {
            CitizenSdkErrorCode.INVALID_ARGUMENT, CitizenSdkErrorCode.DECODE -> VALIDATION
            CitizenSdkErrorCode.AUTHENTICATION_CANCELLED,
            CitizenSdkErrorCode.AUTHENTICATION_REQUIRED,
            CitizenSdkErrorCode.KEY_INVALIDATED,
            CitizenSdkErrorCode.PERMISSION_DENIED -> AUTHENTICATION
            CitizenSdkErrorCode.STORAGE -> PERSISTENCE
            CitizenSdkErrorCode.UNAVAILABLE,
            CitizenSdkErrorCode.NETWORK,
            CitizenSdkErrorCode.TIMEOUT -> PROVIDER
            CitizenSdkErrorCode.INTEGRITY -> VERIFICATION
            CitizenSdkErrorCode.CANCELLED -> CANCELLATION
            CitizenSdkErrorCode.INTERNAL, CitizenSdkErrorCode.PANIC -> TEARDOWN
            else -> ADMISSION
        }
    }
}

/** 公开失败信息绝不包含秘密或原生实例、结果的身份标识。 / Public failures never contain secrets or native/result identities. */
class CitizenSdkException(
    val code: CitizenSdkErrorCode,
    message: String,
    cause: Throwable? = null,
    val stage: CitizenSdkFailureStage,
) : RuntimeException(message, cause) {
    /** 保留JNI异常桥使用的确切构造函数描述符。 / Keeps the exact constructor descriptor used by the JNI exception bridge. */
    constructor(
        code: CitizenSdkErrorCode,
        message: String,
        cause: Throwable? = null,
    ) : this(code, message, cause, CitizenSdkFailureStage.fromErrorCode(code))
}

// 转换并分发Android SDK生命周期和请求事件。 / Convert and distribute Android SDK lifecycle and request events.


/** Android 桥接层在同一有序执行器发布无秘密的历史失效、最终区块、生命周期和能力快照事件。 / The Android bridge layer publishes non-secret historical failure, final block, lifecycle and capability snapshot events in the same ordered actuator. */
object CitizenSdkEvents {
    sealed class Event(open val sequence: String) {
        /** 仅无效；查询现有历史记录API以获取当前状态。 / Invalidation only; query the existing history API for the current state. */
        class HistoryChanged(override val sequence: String) : Event(sequence)
        /** 钱包失效通知；只按后续真实目录修订更新UI，不推断提交成功。 / Wallet invalidation notice; only revise and update the UI according to the subsequent real directory, and do not infer the successful submission. */
        class WalletChanged(override val sequence: String) : Event(sequence)
        class FinalizedBlockChanged(
            override val sequence: String,
            val finalized: CitizenBlockRef,
        ) : Event(sequence)
        class LifecycleChanged(
            override val sequence: String,
            val lifecycle: CitizenSdkLifecycle,
        ) : Event(sequence)

        /** 提供完整的快照；消费者永远不会竞相后续查询。 / Carries the complete snapshot; consumers never race a follow-up query. */
        class CapabilitiesChanged(
            override val sequence: String,
            val capabilities: CitizenSdkCapabilities,
        ) : Event(sequence)

    }

    fun interface Listener {
        fun onEvent(event: Event)
    }

}

/** 经Core核验的不可变单文件快照；公开信息不构成另一份国家配置。 / Immutable single-file snapshot verified by Core; public information does not create a second country configuration. */
class CitizenNetwork internal constructor(val countryCode: String, data: ByteArray, metadata: ByteArray) {
    private val encoded = data.copyOf()
    private val info = org.json.JSONObject(String(metadata, Charsets.UTF_8))
    /** 同一国家文件的六字段名称，只读交付。 / Read-only six-field names from the same country file. */
    val countryName: Map<String, String> get() {
        val names = info.getJSONObject("countryName")
        return java.util.Collections.unmodifiableMap(listOf("full_name", "short_name", "full_name_zh", "short_name_zh", "full_name_en", "short_name_en").associateWith(names::getString))
    }
    val chainId: String get() = info.getString("chainId")
    val protocolId: String get() = info.getString("protocolId")
    val genesisHash: String get() = info.getString("genesisHash")
    val cc58Prefix: Int get() = info.getInt("cc58Format")
    val tokenSymbol: String get() = info.getString("tokenSymbol")
    val tokenDecimals: Int get() = info.getInt("tokenDecimals")
    internal fun bytes(): ByteArray = encoded.copyOf()
}
// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.




// 表示二维码内容、审阅、授权和签名载荷的受控公开资源。 / Controlled public resources indicating QR code content, review, authorization and signature payload.




/** 仅保存规范输入字段；短键、Base64、随机编号和协议校验只由Core处理。 / Only save the specification input fields; short keys, Base64, random numbers and protocol verification are only processed by Core. */
class CitizenQrContent internal constructor(internal val inputJson: String) {
    companion object {
        private fun content(vararg fields: Pair<String, Any?>) =
            CitizenQrContent(JSONObject(fields.associate { it.first to (it.second ?: JSONObject.NULL) }).toString())
        private fun hex(bytes: ByteArray) = "0x" + bytes.joinToString("") { (it.toInt() and 255).toString(16).padStart(2, '0') }
        fun signRequest(action: Int, signerAccountId: String?, reviewPayload: ByteArray, expiresAt: ULong,
                        requestId: String? = null, requestIdPrefix: String = "") =
            content("kind" to 1, "request_id" to requestId, "request_id_prefix" to requestIdPrefix,
                "expires_at" to expiresAt.toString(), "action" to action, "signer_account_id" to signerAccountId,
                "review_payload" to hex(reviewPayload))
        fun signResponse(requestId: String, expiresAt: ULong, signerAccountId: String, signature: ByteArray,
                         currentAccountId: String? = null, currentAccountSignature: ByteArray? = null) =
            content("kind" to 2, "request_id" to requestId, "expires_at" to expiresAt.toString(),
                "signer_account_id" to signerAccountId, "signature" to hex(signature),
                "current_account_id" to currentAccountId, "current_account_signature" to currentAccountSignature?.let(::hex))
        fun userContact(cidNumber: String, chainId: String, genesisHash: String) =
            content("kind" to 3, "cid_number" to cidNumber, "chain_id" to chainId, "genesis_hash" to genesisHash)
        fun userTransfer(requestId: String, expiresAt: ULong, accountId: String, amount: String,
                         symbol: String, memo: String, bankCidNumber: String) =
            content("kind" to 4, "request_id" to requestId, "expires_at" to expiresAt.toString(),
                "account_id" to accountId, "amount" to amount, "symbol" to symbol, "memo" to memo, "bank_cid_number" to bankCidNumber)
    }
}

enum class CitizenQrAuthorizationReason { VALID, INVALID_TEMPLATE, INVALID_ACCOUNT_ID, SAME_ACCOUNT }

/** Core返回的纯准备事实；不是设备授权或链上资格证明。 / The pure preparation fact returned by Core; not the device authorization or on-chain qualification certificate. */
class CitizenQrAuthorization private constructor(
    val reason: CitizenQrAuthorizationReason, val genesisHash: String?, val cidNumber: String?,
    val slot: Int?, val walletAccounts: List<String?>?, val newAccountId: String?, val expiresAt: ULong?,
    private val materialized: ByteArray?,
) {
    val currentAccountId: String? get() = slot?.let { walletAccounts?.get(it) }
    val materializedPayload: ByteArray? get() = materialized?.clone()

    internal companion object {
        private val accountId = Regex("^0x[0-9a-f]{64}$")

        fun parse(json: String): CitizenQrAuthorization = CitizenQrDocument.projection {
            with(CitizenQrDocument) {
                val value = objectValue(json)
                val keys = setOf("reason", "genesis_hash", "cid_number", "slot", "wallet_accounts",
                    "new_account_id", "expires_at", "materialized_payload")
                check(value.keys().asSequence().toSet() == keys)
                val reason = CitizenQrAuthorizationReason.entries[value.getInt("reason")]
                if (reason != CitizenQrAuthorizationReason.VALID) {
                    check(keys.filter { it != "reason" }.all { value.isNull(it) })
                    CitizenQrAuthorization(reason, null, null, null, null, null, null, null)
                } else {
                    val rows = value.getJSONArray("wallet_accounts")
                    check(rows.length() == 3)
                    val accounts = List(3) { index ->
                        if (rows.isNull(index)) null else (rows.get(index) as String).also { check(accountId.matches(it)) }
                    }
                    val bound = accounts.filterNotNull()
                    check(accounts[0] != null && (accounts[1] == null) == (accounts[2] == null) && bound.distinct() == bound)
                    val slot = if (value.isNull("slot")) null else value.get("slot") as Int
                    val target = if (value.isNull("new_account_id")) null else value.hex("new_account_id", 32)
                    if (slot == null) {
                        check(bound.size == 3 && target == null)
                    } else {
                        check(slot in accounts.indices && accounts[slot] != null && target != null && target !in bound)
                    }
                    val expiryText = value.text("expires_at")
                    val expiry = expiryText.toULong()
                    check(expiry > 0u && expiry.toString() == expiryText)
                    val hex = value.hex("materialized_payload").drop(2)
                    check(hex.isNotEmpty() && hex.length <= 3840)
                    val bytes = ByteArray(hex.length / 2) { hex.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
                    val cid = value.text("cid_number").also { check(it.isNotEmpty()) }
                    CitizenQrAuthorization(reason, value.hex("genesis_hash", 32), cid, slot, accounts, target, expiry, bytes)
                }
            }
        }
    }
}

/** 不在绑定层实现哈希或SCALE；只把六种原输入投影给Rust。 / Hash or SCALE is not implemented in the binding layer; only six original inputs are projected to Rust. */
class CitizenSigningPayload internal constructor(internal val kind: Int, internal val fieldsJson: String, bytes: ByteArray) {
    private val bytes = bytes.clone()
    internal fun payloadBytes() = bytes.clone()
    companion object {
        private fun hex(bytes: ByteArray) = "0x" + bytes.joinToString("") { (it.toInt() and 255).toString(16).padStart(2, '0') }
        fun message(opTag: Int, scalePayload: ByteArray) = CitizenSigningPayload(1, JSONObject(mapOf("op_tag" to opTag)).toString(), scalePayload)
        fun binaryPrefix(opTag: Int) = CitizenSigningPayload(2, JSONObject(mapOf("op_tag" to opTag)).toString(), byteArrayOf())
        fun roleAccess(cidNumber: String, institutionCode: ByteArray, kind: Int, signerPublicKey: ByteArray, timestamp: ULong, nonce: ByteArray) =
            CitizenSigningPayload(3, JSONObject(mapOf("cid_number" to cidNumber, "institution_code" to hex(institutionCode),
                "kind" to kind, "signer_public_key" to hex(signerPublicKey), "timestamp" to timestamp.toString(), "nonce" to hex(nonce))).toString(), byteArrayOf())
        fun clearingDecrypt(cidNumber: String, signerPublicKey: ByteArray, timestamp: ULong, nonce: ByteArray) =
            CitizenSigningPayload(4, JSONObject(mapOf("cid_number" to cidNumber, "signer_public_key" to hex(signerPublicKey),
                "timestamp" to timestamp.toString(), "nonce" to hex(nonce))).toString(), byteArrayOf())
        fun scaleString(value: String) = CitizenSigningPayload(5, "{}", value.toByteArray(Charsets.UTF_8))
        fun u64Le(value: ULong) = CitizenSigningPayload(6, JSONObject(mapOf("value" to value.toString())).toString(), byteArrayOf())
    }
}
enum class CitizenQrScanPurpose(val value: Int) {
    COLD_ACCOUNT_IMPORT(1), TRANSFER_RECIPIENT(2), CONTACT(3), EXTERNAL_SIGNATURE(4),
    SIGNING_REQUEST(5), GENERAL_SCAN(7), ACCOUNT_TARGET(8),
}

class CitizenQrScanResult private constructor(val purpose: CitizenQrScanPurpose, val document: CitizenQrDocument) {
    val canonicalText: String get() = document.canonicalText
    internal companion object {
        fun forPurpose(document: CitizenQrDocument, purpose: CitizenQrScanPurpose): CitizenQrScanResult {
            // 允许集来自Core投影；绑定不维护自己的kind表，宿主也不能放宽冷导入。 / Allow the set to come from Core projection; the binding does not maintain its own kind table, and the host cannot relax the cold import.
            if (document.scanPurposeMask and (1 shl (purpose.value - 1)) == 0) {
                throw CitizenSdkException(CitizenSdkErrorCode.INVALID_ARGUMENT, "QR code does not match scan purpose")
            }
            return CitizenQrScanResult(purpose, document)
        }
    }
}

/** Rust 唯一解析结果；公开结构不暴露可注入签名或内部审阅凭证。 / Rust unique analysis results; the public structure does not reveal signatures that can be injected or internal review credentials. */
class CitizenQrDocument internal constructor(
    val kind: Int,
    val canonicalText: String,
    val content: Content,
    val signRequest: String?,
    @get:JvmSynthetic internal val scanPurposeMask: Int,
) {

    sealed class Content {
        data class SignRequest(val requestId: String, val expiresAt: Long, val action: Int,
            val signerAccountId: String?, val reviewPayload: String, val algorithmHint: Int = 0) : Content()
        data class SignResponse(val requestId: String, val expiresAt: Long,
            val signerAccountId: String, val signature: String,
            val currentAccountId: String? = null, val currentAccountSignature: String? = null) : Content()
        data class AccountId(val accountId: String) : Content()
        data class UserContact(val cidNumber: String, val chainId: String, val genesisHash: String) : Content()
        data class UserTransfer(val requestId: String, val expiresAt: Long, val accountId: String,
            val amount: String, val symbol: String, val memo: String, val bankCidNumber: String) : Content()
    }
    val algorithmHint: Int? get() = (content as? Content.SignRequest)?.algorithmHint

    internal companion object {
        fun parse(json: String): CitizenQrDocument = projection {
            val value = objectValue(json)
            val kind = value.getInt("kind")
            val canonical = value.text("canonical_text").also { check(it.toByteArray(Charsets.UTF_8).size in 1..(2 * 1024 * 1024)) }
            val content = when (kind) {
                1 -> Content.SignRequest(value.text("request_id"), value.expiration(),
                    value.getInt("action").also { check(it in 0..65535) },
                    if (value.isNull("signer_account_id")) null else value.hex("signer_account_id", 32), value.hex("review_payload"),
                    value.getInt("algorithm_hint").also { check(it in 0..2) })
                2 -> Content.SignResponse(value.text("request_id"), value.expiration(),
                    value.hex("signer_account_id", 32), value.hex("signature").also { check(it.length == 130 || it.length == 10524) },
                    if (value.isNull("current_account_id")) null else value.hex("current_account_id", 32),
                    if (value.isNull("current_account_signature")) null else value.hex("current_account_signature", 64)).also {
                        check(value.has("current_account_id") && value.has("current_account_signature"))
                        check((it.currentAccountId == null) == (it.currentAccountSignature == null))
                    }
                3 -> Content.UserContact(value.text("cid_number"), value.text("chain_id"), value.hex("genesis_hash", 32))
                4 -> Content.UserTransfer(value.text("request_id"), value.expiration(), value.hex("account_id", 32),
                    value.text("amount"), value.text("symbol"), value.text("memo"), value.text("bank_cid_number"))
                5 -> Content.AccountId(value.hex("account_id", 32))
                else -> error("unsupported Core QR kind")
            }
            val mask = value.getInt("scan_purpose_mask").also { check(it in 1..255) }
            CitizenQrDocument(kind, canonical, content, if (value.has("sign_request")) value.text("sign_request") else null, mask)
        }
        fun objectValue(json: String): JSONObject {
            check(json.toByteArray(Charsets.UTF_8).size in 1..(6 * 1024 * 1024))
            return JSONObject(json)
        }
        fun JSONObject.text(key: String): String = get(key).let { check(it is String); it }
        fun JSONObject.unsigned(key: String): String = get(key).let {
            check(it is Number); it.toString().also { number -> check(number.toULongOrNull() != null) }
        }
        fun JSONObject.expiration(): Long = get("expires_at").let {
            // Core 统一为正 i64，拒绝 Double 和字符串，禁止平台自行舍入时间。 / Core is unified to positive i64, rejects Double and strings, and prohibits the platform from rounding the time by itself.
            check(it is Long || it is Int)
            (it as Number).toLong().also { expiration -> check(expiration > 0) }
        }
        fun JSONObject.hex(key: String, count: Int? = null): String = text(key).also {
            check(it.startsWith("0x") && it.length % 2 == 0 && it.drop(2).all { char -> char in '0'..'9' || char in 'a'..'f' })
            if (count != null) check(it.length == 2 + 2 * count)
        }
        fun <T> projection(body: () -> T): T = try { body() } catch (error: Throwable) {
            throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "Core QR 文档不完整", error)
        }
    }
}

/** 不可变审阅事实及同实例凭证；不含标题、按钮或排版字符串。 / Immutable review facts and certificates of the same instance; without titles, buttons or typesetting strings. */
class CitizenQrReview internal constructor(
    private val native: CitizenSdk,
    result: Long,
    coreJson: String,
    private val released: (CitizenQrReview) -> Unit,
) : AutoCloseable {
    private val gate = Any()
    private var handle = result
    val document = CitizenQrDocument.parse(coreJson)
    private val facts = CitizenQrDocument.projection {
        with(CitizenQrDocument) {
            objectValue(coreJson).also {
                check(document.kind == 1)
                check(it.unsigned("spec_version").toULong() <= UInt.MAX_VALUE.toULong())
                check(it.unsigned("transaction_version").toULong() <= UInt.MAX_VALUE.toULong())
            }
        }
    }
    val requestId = (document.content as CitizenQrDocument.Content.SignRequest).requestId
    val signerAccountId = requireNotNull((document.content as CitizenQrDocument.Content.SignRequest).signerAccountId)
    val expiresAt = (document.content as CitizenQrDocument.Content.SignRequest).expiresAt
    val palletName: String = with(CitizenQrDocument) { facts.text("pallet_name") }
    val callName: String = with(CitizenQrDocument) { facts.text("call_name") }
    val callArguments: String = with(CitizenQrDocument) { facts.text("call_arguments") }

    @JvmSynthetic
    internal fun <T> withHandle(owner: CitizenSdk, body: (Long) -> T): T = synchronized(gate) {
        check(owner === native && handle != 0L) { "QR review is closed or belongs to another SDK" }
        body(handle)
    }
    override fun close() = synchronized(gate) {
        if (handle != 0L) {
            native.releaseQrReview(handle)
            handle = 0L
            released(this)
        }
    }
}

/** 公开文本的独立UR会话；配置和喷泉码只来自同一Rust核心。 / Independent UR session of public text; configuration and fountain code only come from the same Rust core. */
class CitizenQrTransport internal constructor(text: String? = null, private val released: (CitizenQrTransport) -> Unit = {}) : AutoCloseable {
    data class Profile(val fragmentBytes: Int, val intervalMs: Long, val foreground: String, val background: String, val quietZone: Int, val maxVersion: Int)
    data class Frame(val text: String, val progress: Int, val animated: Boolean, val complete: Boolean)
    private var handle: Long = 0
    val profile: Profile
    init {
        val value = packet(0, "")
        val data = JSONObject(value.copyOfRange(2, value.size).toString(Charsets.UTF_8))
        profile = Profile(data.getInt("fragment_bytes"),data.getLong("interval_ms"),data.getString("foreground"),data.getString("background"),data.getInt("quiet_zone"),data.getInt("max_version"))
        val input=(text ?: "").toByteArray(Charsets.UTF_8)
        try { handle=Bindings.nativeQrTransportOpen(if(text == null) 2 else 1,input) } finally {input.fill(0)}
        if(handle == 0L) throw CitizenSdkException(CitizenSdkErrorCode.INVALID_ARGUMENT,"QR transport creation failed")
    }
    private fun packet(id: Long, raw: String): ByteArray {
        val input=raw.toByteArray(Charsets.UTF_8)
        val result=try {Bindings.nativeQrTransportStep(id,input)} finally {input.fill(0)}
        if(result.size<2)throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY,"QR transport packet is truncated")
        if(result[0].toInt() and 255 == 255)throw CitizenSdkException(CitizenSdkErrorCode.DECODE,result.copyOfRange(2,result.size).toString(Charsets.UTF_8))
        return result
    }
    @Synchronized fun next(raw: String = ""): Frame {
        if(handle == 0L)throw CitizenSdkException(CitizenSdkErrorCode.CANCELLED,"QR transport is closed")
        val value=packet(handle,raw);val status=value[0].toInt() and 255;val progress=value[1].toInt() and 255
        return Frame(value.copyOfRange(2,value.size).toString(Charsets.UTF_8),progress,status==1 && progress!=0,status==2)
    }
    @Synchronized override fun close() {val current=handle;handle=0;if(current!=0L){Bindings.nativeQrTransportClose(current);released(this)}}
}

/** ZXing-C++ 生成的 8 位灰度 QR Code Model 2 图像。 / 8-bit grayscale QR Code Model 2 image generated by ZXing-C++. */
data class CitizenQrSigned(val document: CitizenQrDocument)

/** ZXing-C++ 生成的 8 位灰度 QR Code Model 2 图像。 / 8-bit grayscale QR Code Model 2 image generated by ZXing-C++. */
data class CitizenQrImage(val width: Int, val height: Int, val luminance: ByteArray) {
    fun luminance(): ByteArray = luminance.clone()
}

// 通过CameraX采集二维码，转换亮度和预览方向并管理捕获资源。 / Capture QR codes through CameraX, convert brightness and preview direction, and manage captured resources.



/** 纹理已应用的相机变换只计算一次；尺寸表示宿主追加旋转之前的真实纵横比。 / The camera transformation applied by the texture is only calculated once; the size indicates the real astitudinal ratio before the host's additional rotation. */
internal data class CitizenQrPreview(val width: Int, val height: Int, val rotationDegrees: Int) {
    companion object {
        fun fromSurfaceTexture(width: Int, height: Int, rotationDegrees: Int,
                               targetRotation: Int, hasCameraTransform: Boolean): CitizenQrPreview {
            if (width <= 0 || height <= 0 || rotationDegrees !in listOf(0, 90, 180, 270) ||
                targetRotation !in 0..3) {
                throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "相机预览方向无效")
            }
            // CameraX PreviewTransformation：Surface已携带camera transform时，仅逆转目标显示方向。 / CameraX PreviewTransformation: When Surface has a camera transform, it only reverses the direction of the target display.
            // SurfaceTexture已应用变换矩阵，不能再让App旋转完整传感器角度。 / SurfaceTexture has applied its transform, and the App can no longer rotate the full sensor angle.
            val remaining = if (hasCameraTransform) (360 - targetRotation * 90) % 360 else rotationDegrees
            val applied = (rotationDegrees - remaining + 360) % 360
            return if (applied % 180 == 90) CitizenQrPreview(height, width, remaining)
                else CitizenQrPreview(width, height, remaining)
        }
    }
}

/** CameraX亮度平面只复制有界像素；长整型预检避免恶意行/像素跨度溢出。 / CameraX brightness plane only copies bounded pixels; long integer pre-check to avoid malicious line/pixel span overflow. */
internal object QrLuminance {
    fun copy(source: java.nio.ByteBuffer, width: Int, height: Int, rowStride: Int, pixelStride: Int): ByteArray {
        if (width !in 1..4096 || height !in 1..4096 || rowStride <= 0 || pixelStride <= 0 ||
            rowStride.toLong() < (width - 1L) * pixelStride + 1 ||
            (height - 1L) * rowStride + (width - 1L) * pixelStride + 1 > source.remaining().toLong()) {
            throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "相机亮度平面边界无效")
        }
        val input = source.duplicate()
        val base = input.position()
        return ByteArray(width * height).also { luminance ->
            for (y in 0 until height) for (x in 0 until width) {
                luminance[y * width + x] = input.get(base + y * rowStride + x * pixelStride)
            }
        }
    }
}

/** 相机只提供采集和Surface租约，不创建Activity、View、文字或确认按钮。 / The camera only provides capture and Surface leases, and does not create Activity, View, text or confirmation buttons. */
class CitizenSdkQrCapture internal constructor(
    private val sdk: CitizenSdk,
    private val activity: FragmentActivity,
    private val texture: SurfaceTexture,
    val purpose: CitizenQrScanPurpose,
    private val listener: Listener,
) : DefaultLifecycleObserver {
    interface Listener {
        fun onResult(result: CitizenQrScanResult)
        fun onError(error: CitizenSdkException)
        fun onPreview(width: Int, height: Int, rotationDegrees: Int)
        fun onProgress(progress: Int) = Unit
        fun onClosed() = Unit
    }

    private var transport:CitizenQrTransport? = null
    private val main = Handler(Looper.getMainLooper())
    private val executor = Executors.newSingleThreadExecutor { task -> Thread(task, "citizensdk-qr-frame") }
    private val revoked = AtomicBoolean(false)
    private val paused = AtomicBoolean(false)
    private val generation = java.util.concurrent.atomic.AtomicLong(0)
    private val opened = CompletableFuture<CitizenSdkQrCapture>()
    private val ended = CompletableFuture<Void>()
    val closed: CompletableFuture<Void> get() = ended
    private var provider: ProcessCameraProvider? = null
    private var preview: Preview? = null
    private var analysis: ImageAnalysis? = null
    private var camera: Camera? = null
    private var cameraObserver: androidx.lifecycle.Observer<androidx.camera.core.CameraState>? = null
    private var starting = false
    private var framesReturned = false
    private var surfaces = 0
    private var lastFrame = 0L
    private val displays = activity.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) = Unit
        override fun onDisplayRemoved(displayId: Int) = Unit
        override fun onDisplayChanged(displayId: Int) {
            if (revoked.get() || paused.get()) return
            val display = activity.window.decorView.display ?: return
            if (display.displayId == displayId) preview?.targetRotation = display.rotation
        }
    }
    var previewWidth: Int = 0
        private set
    var previewHeight: Int = 0
        private set
    var rotationDegrees: Int = 0
        private set
    private var permission = activity.activityResultRegistry.register(
        "citizensdk-camera-${UUID.randomUUID()}", ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (!revoked.get()) {
            if (granted) startCamera()
            else fail(CitizenSdkException(CitizenSdkErrorCode.PERMISSION_DENIED, "camera permission was denied"))
        }
    }

    internal fun open(): CompletableFuture<CitizenSdkQrCapture> {
        checkMain()
        activity.lifecycle.addObserver(this)
        displays.registerDisplayListener(displayListener, main)
        if (ContextCompat.checkSelfPermission(activity, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) startCamera()
        else permission.launch(Manifest.permission.CAMERA)
        return opened
    }

    fun pause(): CompletableFuture<Void> = onMain {
        generation.incrementAndGet()
        paused.set(true)
        analysis?.clearAnalyzer()
        val owned = listOfNotNull(preview, analysis)
        if (owned.isNotEmpty()) provider?.unbind(*owned.toTypedArray())
        clearCameraObserver()
        camera = null
    }
    fun resume(): CompletableFuture<Void> = onMain {
        generation.incrementAndGet()
        paused.set(false)
        startCamera()
    }
    fun setTorch(enabled: Boolean): CompletableFuture<Void> {
        val result = CompletableFuture<Void>()
        main.post {
            if (revoked.get()) { result.completeExceptionally(closedError()); return@post }
            val current = camera
            if (current == null || !current.cameraInfo.hasFlashUnit()) {
                result.completeExceptionally(CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera torch is unavailable"))
                return@post
            }
            val operation = current.cameraControl.enableTorch(enabled)
            operation.addListener({
                try { operation.get(); result.complete(null) }
                catch (_: Throwable) { result.completeExceptionally(CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera torch operation failed")) }
            }, ContextCompat.getMainExecutor(activity))
        }
        return result
    }

    /** 关闭等待本资源的帧和Surface归还，不关闭共享CameraProvider或其它消费者的用例。 / Turn off the frame and Surface waiting for the return of this resource, and do not turn off the use case of sharing CameraProvider or other consumers. */
    fun close(): CompletableFuture<Void> {
        if (revoked.compareAndSet(false, true)) {
            main.post {
                permission.unregister()
                displays.unregisterDisplayListener(displayListener)
                activity.lifecycle.removeObserver(this)
                opened.completeExceptionally(closedError())
                analysis?.clearAnalyzer()
                preview?.setSurfaceProvider(null)
                val owned = listOfNotNull(preview, analysis)
                if (owned.isNotEmpty()) provider?.unbind(*owned.toTypedArray())
                clearCameraObserver()
                camera = null; preview = null; analysis = null
                executor.shutdown()
                Thread({
                    while (!executor.awaitTermination(1, TimeUnit.SECONDS)) { /* 等待有界ZXing帧调用真实归还。 / Waiting for the real return of the bounded ZXing frame call. */ }
                    main.post { framesReturned = true; settle() }
                }, "citizensdk-qr-drain").start()
                settle()
            }
        }
        return ended
    }

    override fun onStop(owner: LifecycleOwner) {
        if (!opened.isDone) close() else pause()
    }
    override fun onDestroy(owner: LifecycleOwner) { close() }

    private fun startCamera() {
        checkMain()
        if (revoked.get() || paused.get() || starting || camera != null) return
        starting = true
        val pending = try { ProcessCameraProvider.getInstance(activity) }
        catch (error: Throwable) { starting = false; fail(cameraError(error)); return }
        pending.addListener({
            starting = false
            if (revoked.get()) { settle(); return@addListener }
            if (paused.get()) return@addListener
            try {
                val current = pending.get()
                val selector = when {
                    current.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA) -> CameraSelector.DEFAULT_BACK_CAMERA
                    current.hasCamera(CameraSelector.DEFAULT_FRONT_CAMERA) -> CameraSelector.DEFAULT_FRONT_CAMERA
                    else -> throw CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera is unavailable")
                }
                val frameGeneration = generation.get()
                val display = activity.window.decorView.display
                    ?: throw CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera display is unavailable")
                val output = Preview.Builder().setTargetRotation(display.rotation).build()
                output.setSurfaceProvider(ContextCompat.getMainExecutor(activity)) { request ->
                    if (revoked.get() || paused.get() || generation.get() != frameGeneration || preview !== output) request.willNotProvideSurface()
                    else {
                        val size = request.resolution
                        texture.setDefaultBufferSize(size.width, size.height)
                        request.setTransformationInfoListener(ContextCompat.getMainExecutor(activity)) { info ->
                            if (!revoked.get() && !paused.get() && generation.get() == frameGeneration && preview === output) {
                                try {
                                    val value = CitizenQrPreview.fromSurfaceTexture(size.width, size.height,
                                        info.rotationDegrees, output.targetRotation, info.hasCameraTransform())
                                    previewWidth = value.width; previewHeight = value.height; rotationDegrees = value.rotationDegrees
                                    listener.onPreview(previewWidth, previewHeight, rotationDegrees)
                                    opened.complete(this)
                                } catch (error: Throwable) { fail(cameraError(error)) }
                            }
                        }
                        val surface = Surface(texture)
                        surfaces += 1
                        request.provideSurface(surface, ContextCompat.getMainExecutor(activity)) {
                            surface.release()
                            surfaces -= 1
                            settle()
                        }
                    }
                }
                val input = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_YUV_420_888).build()
                provider = current; preview = output; analysis = input
                input.setAnalyzer(executor) { image -> analyze(image, frameGeneration) }
                val bound = current.bindToLifecycle(activity, selector, output, input)
                camera = bound
                val observer = androidx.lifecycle.Observer<androidx.camera.core.CameraState> { state ->
                    if (state.error != null && !revoked.get() && generation.get() == frameGeneration && camera === bound)
                        fail(CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera was disconnected"))
                }
                cameraObserver = observer
                bound.cameraInfo.cameraState.observe(activity, observer)
            } catch (error: Throwable) { fail(cameraError(error)) }
        }, ContextCompat.getMainExecutor(activity))
    }

    private fun clearCameraObserver() {
        cameraObserver?.let { camera?.cameraInfo?.cameraState?.removeObserver(it) }
        cameraObserver = null
    }

    private fun analyze(image: ImageProxy, capturedGeneration: Long) {
        try {
            if (revoked.get() || paused.get() || generation.get() != capturedGeneration) return
            val now = System.nanoTime()
            if (now >= lastFrame && now - lastFrame < 100_000_000) return
            lastFrame = now
            check(image.format == ImageFormat.YUV_420_888)
            val width = image.width; val height = image.height
            val plane = image.planes[0]
            val luminance = QrLuminance.copy(plane.buffer, width, height, plane.rowStride, plane.pixelStride)
            try {
                val decoder = transport ?: sdk.qrDecoder().also { transport = it }
                val document = sdk.qrDecodeLuminanceAll(luminance, width, height, width, firstOnly = true, transport = decoder, progress = { value -> main.post { if (!revoked.get()) listener.onProgress(value) } }).first()
                transport?.close();transport=null
                val result = CitizenQrScanResult.forPurpose(document, purpose)
                main.post {
                    if (!revoked.get() && !paused.get() && generation.get() == capturedGeneration) listener.onResult(result)
                }
            } finally { luminance.fill(0) }
        } catch (error: CitizenSdkException) {
            // 未识别到码不是错误；码型不符或无效内容报告后继续采集，不能提前结束资源。 / It is not an error if the code is not identified; the collection will continue after the code type does not match or the invalid content is reported, and the resource cannot be terminated in advance.
            if (error.code != CitizenSdkErrorCode.NOT_FOUND && error.code != CitizenSdkErrorCode.BUSY) main.post { if (!revoked.get() && !paused.get() && generation.get() == capturedGeneration) listener.onError(error) }
        } catch (error: Throwable) {
            main.post { if (!revoked.get() && !paused.get() && generation.get() == capturedGeneration) listener.onError(cameraError(error)) }
        } finally { image.close() }
    }

    private fun onMain(action: () -> Unit): CompletableFuture<Void> {
        val result = CompletableFuture<Void>()
        main.post {
            try {
                if (revoked.get()) throw closedError()
                action(); result.complete(null)
            } catch (error: Throwable) { result.completeExceptionally(error) }
        }
        return result
    }
    private fun fail(error: CitizenSdkException) {
        opened.completeExceptionally(error)
        if (!revoked.get()) listener.onError(error)
        close()
    }
    private fun settle() {
        checkMain()
        if (revoked.get() && !starting && framesReturned && surfaces == 0 && ended.complete(null)) { transport?.close();transport=null; listener.onClosed() }
    }
    private fun checkMain() = check(Looper.myLooper() == Looper.getMainLooper())
    private fun closedError() = CitizenSdkException(CitizenSdkErrorCode.CANCELLED, "camera capture is closed")
    private fun cameraError(error: Throwable) = error as? CitizenSdkException
        ?: CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera capture failed")
}
// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.



// 表示可关联和取消的异步SDK操作及其真实完成结果。 / Indicates the asynchronous SDK operation that can be associated and canceled and its real completion result.



/** 公共关联身份加上完成接受的立面呼叫。 十进制`operationId`是在JNI入场前分配的，并且永远不会等于 或显示 Core 请求 ID。 它允许调用方登记相关性 在发送早期本地回调之前。
 * Public correlation identity plus completion for an accepted facade call.
 *
 * The decimal `operationId` is allocated before JNI admission and never equals
 * or reveals the Core request ID. It lets the caller register correlation
 * before an early native callback is delivered.
 */
class CitizenSdkOperation<T> internal constructor(
    val operationId: String,
    val future: CompletableFuture<T>,
    private val cancelAction: () -> Boolean,
) {
    /** 请求取消这项准确且已受理的 Core 操作。取消绝不销毁 SDK，也不在本地完成 [future]；future 保持未完成，直到 Core 发出唯一的 `CANCELLED` 终态完成通知，以保留自有结果和持久历史。
     * Requests cancellation of this exact accepted Core operation.
     *
     * Cancellation never destroys the SDK and never completes [future]
     * locally. The future stays outstanding until Core emits its one terminal
     * `CANCELLED` completion, preserving owned results and durable history.
     */
    fun cancel(): Boolean = cancelAction()
}

// 管理一次性钱包准备资源及接纳后消费和释放的所有权。 / Manage the preparation resources of disposable wallets and the ownership of consumption and release after acceptance.



/**
 * 无窗口的一次性准备资源；Core句柄只留在JNI，宿主只能取得受控显示副本或提交。 / One-time preparation resources without windows; the Core handle only remains in JNI, and the host can only obtain a controlled display copy or submit.
 * 接纳前失败可重试；Core接纳后即消费准备资源，与提交最终成功或失败无关。 / Failure before acceptance can be retryed; after Core acceptance, the preparation resources will be consumed, which has nothing to do with the final success or failure of the submission.
 */
class CitizenSdkPreparedWallet private constructor(
    private val native: CitizenSdk,
    private val token: Long,
    private val commitAction: (CitizenSdkPreparedWallet) -> CitizenSdkOperation<CitizenWalletProfile>,
    private val released: (CitizenSdkPreparedWallet) -> Unit,
) : AutoCloseable {
    private val ownership = PreparedOwnership()
    private val phrases = java.util.concurrent.ConcurrentHashMap.newKeySet<CitizenSdkRecoveryPhrase>()

    fun openRecoveryPhrase(): CitizenSdkRecoveryPhrase {
        check(!ownership.isConsumed()) { "prepared wallet is already consumed" }
        return CitizenSdkRecoveryPhrase.create(native.copyPreparedMnemonic(token)).also { phrases.add(it) }
    }

    fun commit(): CitizenSdkOperation<CitizenWalletProfile> = commitAction(this)

    @JvmSynthetic
    internal fun commitRequest(): Long = ownership.consume {
        native.commitPreparedWallet(token)
    }

    @JvmSynthetic
    internal fun releaseForCleanup(): PreparedReleaseStatus = ownership.release {
        native.releasePreparedWallet(token)
    }

    override fun close() {
        if (releaseForCleanup() == PreparedReleaseStatus.IN_PROGRESS) {
            throw CitizenSdkException(CitizenSdkErrorCode.BUSY, "prepared wallet admission is in progress")
        }
        phrases.forEach { it.close() }
        phrases.clear()
        released(this)
    }

    override fun toString(): String = "CitizenSdkPreparedWallet(<redacted>)"

    companion object {
        internal fun create(
            native: CitizenSdk,
            token: Long,
            commit: (CitizenSdkPreparedWallet) -> CitizenSdkOperation<CitizenWalletProfile>,
            released: (CitizenSdkPreparedWallet) -> Unit,
        ): CitizenSdkPreparedWallet = CitizenSdkPreparedWallet(native, token, commit, released)
    }
}

/** commit 与 release 共用的可重试单次状态。原生拒绝不会消耗 Core 的准备句柄，因此每次异常都要回退此状态，让同一所有者能够重试，避免丢失助记词内存的最后引用。
 * Retryable one-shot state shared by commit and release.
 *
 * Native rejects do not consume the Core prepared handle. The state therefore
 * rolls back on every exception so the same owner can retry instead of losing
 * the last reference to mnemonic memory.
 */
internal class PreparedOwnership {
    private val gate = Any()
    private var state = State.OPEN

    fun isConsumed(): Boolean = synchronized(gate) { state != State.OPEN }

    fun <T> consume(action: () -> T): T {
        synchronized(gate) {
            check(state == State.OPEN) { "prepared wallet is already consumed" }
            state = State.COMMITTING
        }
        return try {
            action().also { synchronized(gate) { state = State.COMMITTED } }
        } catch (error: Throwable) {
            synchronized(gate) { state = State.OPEN }
            throw error
        }
    }

    fun release(action: () -> Unit): PreparedReleaseStatus {
        synchronized(gate) {
            when (state) {
                State.OPEN -> state = State.RELEASING
                State.COMMITTING,
                State.RELEASING -> return PreparedReleaseStatus.IN_PROGRESS
                State.COMMITTED,
                State.RELEASED -> return PreparedReleaseStatus.TERMINAL
            }
        }
        try {
            action()
            synchronized(gate) { state = State.RELEASED }
            return PreparedReleaseStatus.TERMINAL
        } catch (error: Throwable) {
            synchronized(gate) { state = State.OPEN }
            throw error
        }
    }

    private enum class State { OPEN, COMMITTING, COMMITTED, RELEASING, RELEASED }
}

internal enum class PreparedReleaseStatus { IN_PROGRESS, TERMINAL }

// 管理恢复词与私钥的受控显示副本和一次性交付。 / Manage controlled display copies and one-time delivery of recovery words and private keys.



/** SDK拥有的短时显示副本；调用方自建的String或其它副本不在清零保证内。 / SDK-owned short-lived display copy; caller-created String values or other copies are outside the zeroization guarantee. */
class CitizenSdkRecoveryPhrase private constructor(bytes: ByteArray) : AutoCloseable {
    private val gate = Any()
    private val closed = AtomicBoolean(false)
    private val value = bytes.clone().also { bytes.fill(0) }

    /** 字符仅在回调中借用，回调返回后立即清零。 / Characters are only borrowed in the callback, and they are cleared immediately after the callback is returned. */
    fun <T> useCharacters(block: (CharBuffer) -> T): T = synchronized(gate) {
        check(!closed.get()) { "recovery phrase is closed" }
        val decoder = StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
        val chars = decoder.decode(ByteBuffer.wrap(value))
        try {
            block(chars.asReadOnlyBuffer())
        } finally {
            for (index in 0 until chars.limit()) chars.put(index, '\u0000')
        }
    }

    @JvmSynthetic
    internal fun copyBytes(): ByteArray = synchronized(gate) {
        check(!closed.get()) { "recovery phrase is closed" }
        value.clone()
    }

    override fun close() = synchronized(gate) {
        if (closed.compareAndSet(false, true)) value.fill(0)
    }

    override fun toString(): String = "CitizenSdkRecoveryPhrase(<redacted>)"

    companion object {
        internal fun create(bytes: ByteArray): CitizenSdkRecoveryPhrase = CitizenSdkRecoveryPhrase(bytes)
    }
}

/** 无窗口私钥资源。阶段完成不等于资源结束；close等待Core请求和认证真正排空。 / Windowless private-key resource. Phase completion does not end the resource; close waits for Core requests and authentication to drain completely. */
class CitizenSdkPrivateKey internal constructor(
    private val sdk: CitizenSdk,
    accountId: ByteArray,
    private val host: androidx.fragment.app.FragmentActivity,
) {
    private val gate = Any()
    private val receiver = PrivateKeyReceiver()
    private val ready = CompletableFuture<CitizenSdkPrivateKey>()
    private val revealed = CompletableFuture<ByteArray>()
    private val ended = CompletableFuture<Void>()
    private var stage = 0
    private var closing = false
    private var delivered: ByteArray? = null
    private val admission = sdk.openPrivateKeyResource(accountId, receiver, host)
    private val lifecycle = object : androidx.lifecycle.DefaultLifecycleObserver {
        override fun onStop(owner: androidx.lifecycle.LifecycleOwner) { runCatching { close() } }
        override fun onDestroy(owner: androidx.lifecycle.LifecycleOwner) { runCatching { close() } }
    }

    val closed: CompletableFuture<Void> get() = ended
    internal val opened: CompletableFuture<CitizenSdkPrivateKey> get() = ready

    init {
        receiver.bind(admission.first)
        androidx.core.content.ContextCompat.getMainExecutor(host).execute {
            host.lifecycle.addObserver(lifecycle)
            if (!host.lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.STARTED)) close()
        }
        // 不在JNI借用回调内执行宿主续体或反调Core。 / Do not execute the host continuation or reverse Core in the JNI loan callback.
        receiver.listen { code -> CompletableFuture.runAsync { stageSettled(code) } }
        admission.second.future.whenComplete { _, error ->
            receiver.clear()
            synchronized(gate) { delivered?.fill(0); delivered = null }
            androidx.core.content.ContextCompat.getMainExecutor(host).execute { host.lifecycle.removeObserver(lifecycle) }
            val failure = error ?: CitizenSdkException(CitizenSdkErrorCode.CANCELLED, "private key resource is closed")
            ready.completeExceptionally(failure)
            revealed.completeExceptionally(failure)
            // 业务错误由opened/revealed交付；Core请求已结束即表示真实排空，不能把 / Business errors are delivered through opened/revealed; Core-request completion confirms actual draining and must not turn
            // 一次认证取消变成close永远失败、资源永远无法退役。 / one authentication cancellation into permanent close failure that prevents resources from ever being retired.
            ended.complete(null)
        }
    }

    fun reveal(): CompletableFuture<ByteArray> = synchronized(gate) {
        check(!closing && stage == 1) { "private key is not ready or reveal was already requested" }
        stage = 2
        try { sdk.revealPrivateKeyResource(admission.first) }
        catch (error: Throwable) { revealed.completeExceptionally(error); close() }
        revealed
    }

    fun close(): CompletableFuture<Void> = synchronized(gate) {
        if (!closing) {
            closing = true
            receiver.clear()
            delivered?.fill(0); delivered = null
        }
        if (!admission.second.future.isDone) {
            // 先撤销交付，再取消精确认证；失败仍允许再次close，不丢弃真实排空所有权。 / Revoke delivery before cancelling the exact authentication request; allow close to be retried on failure and retain ownership of actual draining.
            try {
                sdk.cancelPrivateKeyResource(admission.first)
                receiver.authenticationId()?.let(sdk::cancelPrivateKeyAuthentication)
                sdk.finishPrivateKeyResource(admission.first)
            } catch (error: Throwable) {
                if (!admission.second.future.isDone) throw error
            }
        }
        ended
    }

    private fun stageSettled(code: Int) = synchronized(gate) {
        if (closing) return@synchronized
        if (code != CitizenSdkErrorCode.OK.value) {
            val error = CitizenSdkException(CitizenSdkErrorCode.fromValue(code), "private key authorization failed")
            ready.completeExceptionally(error)
            revealed.completeExceptionally(error)
            close()
        } else if (stage == 0) {
            stage = 1
            ready.complete(this)
        } else if (stage == 2) {
            val bytes = receiver.copyBytes()
            delivered = bytes
            stage = 3
            if (!revealed.complete(bytes)) bytes.fill(0)
        }
    }

    override fun toString(): String = "CitizenSdkPrivateKey(<redacted>)"
}

/** JNI只同步借用32字节；此接收者只保存受控副本，不渲染、不等待UI、不反调Core。 / JNI only borrows 32 bytes synchronously; this receiver only saves controlled copies, does not render, does not wait for UI, and does not reverse Core. */
internal class PrivateKeyReceiver {
    private val gate = Any()
    private val value = ByteArray(32)
    private var closed = false
    private var populated = false
    private var secretId = 0L
    private var hostOperationId: Long? = null
    private var registerAuthentication: ((Long) -> Int)? = null
    private var lastCode: Int? = null
    private var listener: ((Int) -> Unit)? = null

    fun bind(id: Long) = synchronized(gate) { check(!closed && id != 0L && (secretId == 0L || secretId == id)); secretId = id }
    fun listen(callback: (Int) -> Unit) {
        val code = synchronized(gate) { listener = callback; lastCode }
        if (code != null) callback(code)
    }
    fun bindAuthenticationRegistry(register: (Long) -> Int) = synchronized(gate) { registerAuthentication = register }
    fun authenticationId(): Long? = synchronized(gate) { hostOperationId }
    @Suppress("unused") // JNI回调名称固定，不使用internal方法名后缀。 / The JNI callback name is fixed, and the internal method name suffix is not used.
    fun authorizing(id: Long, operationId: Long): Int = synchronized(gate) {
        if (closed) return@synchronized CitizenSdkErrorCode.CANCELLED.value
        if (id == 0L || id != secretId || operationId == 0L || hostOperationId != null) return@synchronized CitizenSdkErrorCode.INTEGRITY.value
        val code = registerAuthentication?.invoke(operationId) ?: CitizenSdkErrorCode.INTEGRITY.value
        if (code == CitizenSdkErrorCode.OK.value) hostOperationId = operationId
        code
    }
    @Suppress("unused")
    fun receive(id: Long, bytes: ByteBuffer): Int = synchronized(gate) {
        if (!bytes.isDirect || bytes.capacity() != 32 || bytes.position() != 0 || bytes.remaining() != 32) return@synchronized CitizenSdkErrorCode.INTEGRITY.value
        if (closed || populated || id == 0L || id != secretId) return@synchronized CitizenSdkErrorCode.CANCELLED.value
        // JNI借用视图的游标不归接收者所有，复制不能改变调用方position。 / The cursor of the JNI borrowed view is not owned by the recipient, and the copy cannot change the position of the caller.
        bytes.duplicate().get(value)
        populated = true
        CitizenSdkErrorCode.OK.value
    }
    @Suppress("unused")
    fun settled(id: Long, code: Int) {
        val callback = synchronized(gate) {
            if (closed || id == 0L || secretId != 0L && id != secretId) return
            // 早到通知也先绑定真实编号，后续bind不得领取其它资源的通知。 / The early notification will also bind the real number first, and the subsequent bind shall not receive the notification of other resources.
            if (secretId == 0L) secretId = id
            lastCode = code
            listener
        }
        callback?.invoke(code)
    }
    fun copyBytes(): ByteArray = synchronized(gate) { check(!closed && populated); value.clone() }
    fun clear() = synchronized(gate) { closed = true; populated = false; value.fill(0) }
}
// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.



// 提供同一Core实例的Kotlin公开接口和受控资源操作。 / Provide Kotlin public interface and controlled resource operation of the same Core instance.



/** 同实例真实快照的受控资源；方法接纳和释放互斥，句柄不进入公开接口。 / Controlled resources of real snapshots of the same instance; the method accepts and releases mutual exclusion, and the handle does not enter the public interface. */
class CitizenWalletInspection internal constructor(
    private val owner: CitizenSdk,
    result: Long,
    val state: CitizenWalletState,
    private val change: (CitizenWalletInspection, Int, Long, String?) -> CitizenSdkOperation<CitizenWalletState>,
    private val released: (CitizenWalletInspection) -> Unit,
) : AutoCloseable {
    private val gate = Any()
    private var handle = result
    @JvmSynthetic internal fun <T> withHandle(owner: CitizenSdk, body: (Long) -> T): T = synchronized(gate) {
        if (owner !== this.owner || handle == 0L) throw CitizenSdkException(CitizenSdkErrorCode.INVALID_STATE, "钱包检查资源已释放或跨实例")
        body(handle)
    }
    fun repairHot(walletIndex: Long): CitizenSdkOperation<CitizenWalletState> = change(this, 1, walletIndex, null)
    fun rename(walletIndex: Long, name: String): CitizenSdkOperation<CitizenWalletState> = change(this, 2, walletIndex, name)
    fun delete(walletIndex: Long): CitizenSdkOperation<CitizenWalletState> = change(this, 3, walletIndex, null)
    fun release() = close()
    override fun close() = synchronized(gate) {
        if (handle != 0L) {
            owner.releaseWalletInspection(handle)
            handle = 0
            released(this)
        }
    }
}

/**
 * 同一Core实例的Kotlin接口；原生句柄不进入公开API。 / Kotlin interface of the same Core instance; the native handle does not enter the public API.
 * 准备、恢复词和显式取钥由真实受控资源拥有；明确的输入可短时携带秘密并按原规则清零。 / Preparation, recovery words and explicit keys are owned by real controlled resources; clear input can carry secrets in a short time and clear them according to the original rules.
 */
class CitizenSdk private constructor(
    context: Context,
    listener: CitizenSdkEvents.Listener?,
    modules: Int,
    val network: CitizenNetwork?,
    storageRoot: java.io.File?,
) : AutoCloseable {
    private val lifecycleGate = Any()
    private val closed = AtomicBoolean(false)
    private val selectedModules = modules
    private val closing = AtomicBoolean(false)
    private var closeActive = false
    private val hostServices = Host(context.applicationContext, modules, storageRoot, network)
    val storageScope: String get() = hostServices.scope
    // 链实例创建前把应用 Context 交给同一个 JNI 所有者初始化 Android 系统证书验证器。 / Before the chain instance is created, give the application Context to the same JNI owner to initialize the Android system certificate validator.
    private val calls = Calls()
    private val bridge = try {
        Bindings.nativeCreate(context.applicationContext, hostServices,
            network?.countryCode ?: "", network?.bytes() ?: byteArrayOf(), hostServices.scope, modules)
    } catch (error: Throwable) { runCatching { hostServices.close() }; throw error }
    @Volatile private var eventSink: ((CitizenSdkEvents.Event) -> Unit)? = null

    private val requests=RequestRouter { request -> call{Bindings.nativeCancel(it,request)} }

    /** 仅保留此句柄；公共准备身份绝不是核心句柄。 / Only this handles are retained; the public preparation identity is never a Core handle. */
    private val preparedTransactions = ConcurrentHashMap<String, Long>()
    private val privateKeys = ConcurrentHashMap.newKeySet<CitizenSdkPrivateKey>()
    private val preparedWallets = ConcurrentHashMap.newKeySet<CitizenSdkPreparedWallet>()
    private val qrReviews = ConcurrentHashMap.newKeySet<CitizenQrReview>()
    private val qrTransports = ConcurrentHashMap.newKeySet<CitizenQrTransport>()
    private val walletInspections = ConcurrentHashMap.newKeySet<CitizenWalletInspection>()
    private val qrCaptures = ConcurrentHashMap.newKeySet<CitizenSdkQrCapture>()

    @Volatile
    private var eventListener: CitizenSdkEvents.Listener? = listener

    @Volatile
    var lifecycle: CitizenSdkLifecycle = (call { lifecycleFromValue(Bindings.nativeLifecycle(it)) })
        private set

    // 动态 Activity 就绪状态按代次管理，不是未跟踪的即发即忘请求。边沿变化合并处理；BUSY 要等持有 Core 独占准入门的已受理请求到达终态后再重试。
    // Dynamic Activity readiness is a generation, not an untracked fire-and-
    // forget request. Edges coalesce; BUSY retries after the accepted request
    // that owns the exclusive Core gate reaches terminal completion.
    private var readinessDesiredGeneration = 0L
    private var readinessAppliedGeneration = 0L
    private var readinessInFlight = false
    private var readinessRetryPending = false
    private var readinessConvergence = CompletableFuture.completedFuture<Void>(null)

    init {
        try {
            eventSink = { event ->
                if (event is CitizenSdkEvents.Event.LifecycleChanged) {
                    lifecycle = event.lifecycle
                }
                if (event is CitizenSdkEvents.Event.WalletChanged) {
                    privateKeys.toList().forEach { resource ->
                        CompletableFuture.runAsync { resource.close() }
                    }
                }
                eventListener?.onEvent(event)
            }
            call { Bindings.nativeBind(it, this) }
            hostServices.setActivityReadinessListener {
                readinessChanged()
            }
            readinessChanged()
        } catch (error: Throwable) {
            runCatching { run {
        calls.close {
            Bindings.nativeDestroy(bridge)

            eventSink = null
        }
     } }
            runCatching { requests.close() }
            runCatching { hostServices.close() }
            closed.set(true)
            throw error
        }
    }

    fun setEventListener(listener: CitizenSdkEvents.Listener?) {
        synchronized(lifecycleGate) {
            requireOpen()
            eventListener = listener
        }
    }

    fun setWalletPrompt(title: String, addAccounts: String, authorize: String, cancel: String) {
        synchronized(lifecycleGate) {
            requireOpen()
            hostServices.walletPrompt = Vault.Prompt(title, addAccounts, authorize, cancel)
        }
    }

    fun attachActivity(activity: FragmentActivity) {
        synchronized(lifecycleGate) {
            requireOpen()
            hostServices.attachActivity(activity)
        }
    }

    fun detachActivity(activity: FragmentActivity) {
        synchronized(lifecycleGate) {
            if (!closed.get()) {
                closeResources()
                hostServices.detachActivity(activity)
            }
        }
    }

    /** 与其他平台一致，直接提交原生启动；并发准入及失败由Core判断，不等待能力刷新。 / Consistent with other platforms, it is directly submitted to the native startup; concurrent access and failure are judged by Core without waiting for the ability to be refreshed. */
    fun start(): CompletableFuture<Void> = unitRequest({ (call { Bindings.nativeStart(it) }) })

    /** 直接提交原生停止，Future仍等待原生检查点及排空完成，不把提交当作停止成功。 / Submit native stop directly; its Future still awaits native checkpoints and complete draining, rather than treating submission as successful shutdown. */
    fun stop(): CompletableFuture<Void> = unitRequest({ (call { Bindings.nativeStop(it) }) })

    fun getCapabilities(): CitizenSdkCapabilities {
        return synchronized(lifecycleGate) {
            requireOpen()
            (call {
        Bindings.nativeCapabilities(it)
    })
        }
    }

    fun getFinalizedHead(): CompletableFuture<CitizenBlockRef> =
        request({ (call { Bindings.nativeGetFinalizedHead(it) }) }) { (it.value as CitizenBlockRef) }

    fun getSyncStatus(): CompletableFuture<CitizenChainSyncStatus> =
        request({ (call { Bindings.nativeGetSyncStatus(it) }) }) { (it.value as CitizenChainSyncStatus) }

    fun getBestHead(): CompletableFuture<CitizenBlockRef> =
        request({ (call { Bindings.nativeGetBestHead(it) }) }) { (it.value as CitizenBlockRef) }

    fun getFinalizedBlockAt(number: String): CompletableFuture<CitizenBlockRef> {
        requireU64(number, "block number")
        return request({ (call {
        Bindings.nativeGetFinalizedBlockAt(it, number.toULong().toLong())
    }) }) {
            (it.value as CitizenBlockRef)
        }
    }

    fun resolveFinalizedBlock(hash: ByteArray, number: String): CompletableFuture<CitizenBlockRef> {
        requireU64(number, "block number")
        val checkedHash = hash.requireSize(32, "block hash")
        return request({ (call {
        Bindings.nativeResolveFinalizedBlock(it, checkedHash.requireSize(32, "block hash"), number.toULong().toLong())
    }) }) {
            (it.value as CitizenBlockRef)
        }
    }

    fun getBlockHeader(block: CitizenBlockRef): CompletableFuture<CitizenBlockHeader> =
        request({ (call {
        Bindings.nativeGetBlockHeader(it, block.hash(), block.number.toULong().toLong(), block.finality.nativeValue())
    }) }) { (it.value as CitizenBlockHeader) }

    fun getBlockBody(block: CitizenBlockRef): CompletableFuture<CitizenBlockBody> =
        request({ (call {
        Bindings.nativeGetBlockBody(it, block.hash(), block.number.toULong().toLong(), block.finality.nativeValue())
    }) }) { (it.value as CitizenBlockBody) }

    fun getRuntimeContext(block: CitizenBlockRef): CompletableFuture<CitizenRuntimeContext> =
        request({ (call {
        Bindings.nativeGetRuntimeContext(it, block.hash(), block.number.toULong().toLong(), block.finality.nativeValue())
    }) }) { (it.value as CitizenRuntimeContext) }

    fun getStorage(block: CitizenBlockRef, key: ByteArray): CompletableFuture<ByteArray?> {
        InputLimits.requireStorageKey(key)
        val copied = key.clone()
        return request({ (call {
        Bindings.nativeGetStorage(it, block.hash(), block.number.toULong().toLong(), block.finality.nativeValue(), copied)
    }) }) {
            (it.value as ByteArray?)?.clone()
        }
    }

    fun getStorageBatch(block: CitizenBlockRef, keys: List<ByteArray>): CompletableFuture<List<ByteArray?>> {
        InputLimits.requireStorageKeys(keys)
        val copied = keys.map(ByteArray::clone).toTypedArray()
        return request({ (call {
        Bindings.nativeGetStorageBatch(it, block.hash(), block.number.toULong().toLong(), block.finality.nativeValue(), copied)
    }) }) {
            (it.value as List<ByteArray?>).map { value -> value?.clone() }
        }
    }

    fun getStorageKeysPaged(
        finalizedBlock: CitizenBlockRef,
        prefix: ByteArray,
        startKey: ByteArray? = null,
        limit: Int = 1000,
    ): CompletableFuture<List<ByteArray>> {
        require(finalizedBlock.finality == CitizenFinality.FINALIZED) {
            "storage keys page requires finalized block"
        }
        require(prefix.size in 1..4096 && (startKey == null || startKey.size in 1..4096)) {
            "storage keys page prefix/start key is invalid"
        }
        require(limit in 1..1000) { "storage keys page limit must be 1..1000" }
        val prefixCopy = prefix.clone()
        val startCopy = startKey?.clone()
        return request({ (call {
        Bindings.nativeGetStorageKeysPaged(
            it, finalizedBlock.hash(), finalizedBlock.number.toULong().toLong(), finalizedBlock.finality.nativeValue(),
            prefixCopy, startCopy, limit,
        )
    }) }) {
            (it.value as List<ByteArray?>).map { value ->
                requireNotNull(value).clone()
            }
        }
    }

    fun callRuntimeApi(
        block: CitizenBlockRef,
        method: String,
        arguments: ByteArray,
    ): CompletableFuture<ByteArray> {
        require(method.toByteArray(Charsets.UTF_8).size in 1..128 &&
            Regex("^[A-Za-z][A-Za-z0-9_]*_[A-Za-z0-9_]+$").matches(method)) {
            "runtime API method is invalid"
        }
        require(arguments.size <= 1024 * 1024) { "runtime API arguments exceed 1 MiB" }
        val copy = arguments.clone()
        return request({ (call {
        Bindings.nativeCallRuntimeApi(
            it, block.hash(), block.number.toULong().toLong(), block.finality.nativeValue(),
            method.toByteArray(Charsets.UTF_8), copy,
        )
    }) }) {
            requireNotNull((it.value as ByteArray?)).clone()
        }
    }

    fun getSystemEvents(finalizedBlock: CitizenBlockRef): CompletableFuture<ByteArray?> {
        require(finalizedBlock.finality == CitizenFinality.FINALIZED) { "System.Events requires finalized block" }
        return request({ (call {
        Bindings.nativeGetSystemEvents(it, finalizedBlock.hash(), finalizedBlock.number.toULong().toLong(), finalizedBlock.finality.nativeValue())
    }) }) {
            (it.value as ByteArray?)?.clone()
        }
    }




    fun exportState(): CompletableFuture<CitizenChainState> =
        request({ (call { Bindings.nativeExportState(it) }) }) { (it.value as CitizenChainState) }

    fun importState(state: CitizenChainState): CompletableFuture<Void> {
        require(state.formatVersion in 1..0xffff_ffffL) { "chain state formatVersion is invalid" }
        require(state.finalized.finality == CitizenFinality.FINALIZED) { "chain state anchor must be finalized" }
        require(state.database().size in 1..256 * 1024) { "chain state database is invalid" }
        val source = request({ (call {
        Bindings.nativeImportState(
            it, state.formatVersion.toInt(), state.finalized.hash(),
            state.finalized.number.toULong().toLong(), state.finalized.finality.nativeValue(),
            state.database(),
        )
    }) }) {
            val imported = (it.value as? CitizenBlockRef) ?: throw CitizenSdkException(
                CitizenSdkErrorCode.INTEGRITY,
                "Core returned a non-block result for state import",
            )
            if (imported.finality != CitizenFinality.FINALIZED ||
                imported.number != state.finalized.number ||
                !imported.hash().contentEquals(state.finalized.hash())
            ) throw CitizenSdkException(
                CitizenSdkErrorCode.INTEGRITY,
                "Core imported-state receipt does not match its finalized anchor",
            )
            Unit
        }
        val target = CompletableFuture<Void>()
        source.whenComplete { _, error ->
            if (error == null) target.complete(null) else target.completeExceptionally(error)
        }
        return target
    }

    /** 返回 Core 发行包链身份，不要求轻节点启动或同步，也不读取钱包金库。 / Return the chain identity from the Core distribution without requiring light-node startup or synchronization, or reading the wallet vault. */
    fun getGenesisHash(): ByteArray = synchronized(lifecycleGate) {
        requireOpen()
        (call { Bindings.nativeGetGenesisHash(it) }).requireSize(32, "genesisHash")
    }

    fun getAccountBalance(accountId: ByteArray): CompletableFuture<CitizenAccountBalance> =
        request({ run { val nativeArg0 = accountId.requireSize(32, "accountId"); call { Bindings.nativeGetAccountBalance(it, nativeArg0) } } }) {
            (it.value as CitizenAccountBalance)
        }

    /** 同一已验证 finalized 块的批量余额；保留顺序和重复项，空列表仍提交 Core。 / The bulk balance of the same verified finalized block; keep the order and duplicate items, and the empty list is still submitted to Core. */
    fun getAccountBalances(accountIds: List<ByteArray>): CompletableFuture<List<CitizenAccountBalance>> {
        InputLimits.requireBalanceAccountCount(accountIds.size)
        val checked = accountIds.map { it.requireSize(32, "accountId") }.toTypedArray()
        return request({ (call { Bindings.nativeGetAccountBalances(it, flattenAccounts(checked), checked.size) }) }) {
            val values = (it.value as? List<CitizenAccountBalance>)
                ?: throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "Core returned an invalid balance result kind")
            values
        }
    }

    fun getAccountNonce(accountId: ByteArray): CompletableFuture<CitizenAccountNonce> =
        request({ run { val nativeArg0 = accountId.requireSize(32, "accountId"); call { Bindings.nativeGetAccountNonce(it, nativeArg0) } } }) {
            (it.value as CitizenAccountNonce)
        }

    fun getFeeSnapshot(): CompletableFuture<CitizenFeeSnapshot> =
        request({ (call { Bindings.nativeGetFeeSnapshot(it) }) }) { (it.value as CitizenFeeSnapshot) }

    /** 所有目录事实均来自同一次Core快照，冷钱包同样满足初始化门禁。 / All directory facts come from the same Core snapshot; cold wallets satisfy the same initialization checks. */
    /** 在结果仍归当前请求所有时调用Core估算，随后由原路由释放结果。 */
    fun estimateFee(amountFen: CitizenU128): CompletableFuture<CitizenFeeEstimate> =
        request({ call { Bindings.nativeGetFeeSnapshot(it) } }) { result ->
            val values = call { Bindings.nativeEstimateFee(it, result.handle, amountFen.low, amountFen.high) }
            check(values.size == 2) { "Core returned an invalid fee estimate" }
            CitizenFeeEstimate(result.value as CitizenFeeSnapshot, values[0], values[1])
        }

    fun getWalletState(): CitizenSdkOperation<CitizenWalletState> =
        requestOperation({ (call { Bindings.nativeGetWalletState(it) }) }) { (it.value as CitizenWalletState) }

    fun inspectWallets(): CitizenSdkOperation<CitizenWalletInspection> =
        requestOperation({ (call { Bindings.nativeInspectWallets(it) }) }) { result ->
            val value=result.value as CitizenWalletState
            CitizenWalletInspection(this,result.handle,value,::changeDiagnostic){walletInspections.remove(it)}
                .also{walletInspections.add(it);result.keep()}

        }

    private fun changeDiagnostic(inspection: CitizenWalletInspection, action: Int, index: Long, name: String?): CitizenSdkOperation<CitizenWalletState> =
        synchronized(lifecycleGate) {
            requireOpen()
            require(index in 0..0xffffffffL)
            val normalized = name?.let(::checkedAccountName)
            // 锁顺序与close一致：实例生命周期门在前，资源门在后。 / The lock order is the same as close: the instance lifecycle gate is in the front and the resource gate is in the back.
            inspection.withHandle(this) { token ->
                requestOperation({ (call { Bindings.nativeChangeDiagnostic(it, token, index, action, normalized?.toByteArray(Charsets.UTF_8)) }) }) {
                    (it.value as CitizenWalletState)
                }
            }
        }

    fun importColdAccount(accountId: ByteArray, name: String = ""): CitizenSdkOperation<CitizenWalletState> {
        val normalized = if (name.isEmpty()) "" else checkedAccountName(name)
        return requestOperation({ run { val nativeArg0 = accountId.requireSize(32, "accountId"); call { Bindings.nativeImportColdAccountId(it, nativeArg0, normalized.toByteArray(Charsets.UTF_8)) } } }) {
            (it.value as CitizenWalletState)
        }
    }

    fun importColdAccount(cc58Address: String, name: String = ""): CitizenSdkOperation<CitizenWalletState> {
        require(cc58Address.isNotEmpty() && cc58Address.toByteArray(Charsets.UTF_8).size <= 64) {
            "cold account CC58 is invalid"
        }
        val normalized = if (name.isEmpty()) "" else checkedAccountName(name)
        return requestOperation({ (call {
        Bindings.nativeImportColdAccountCc58(it, cc58Address.toByteArray(Charsets.UTF_8), normalized.toByteArray(Charsets.UTF_8))
    }) }) {
            (it.value as CitizenWalletState)
        }
    }

    fun reorderWalletAccountsWithoutDefaultChange(
        expectedRevision: String,
        accountIds: List<ByteArray>,
    ): CitizenSdkOperation<CitizenWalletState> {
        require(accountIds.size in 1..InputLimits.MAX_WALLET_CATALOG_ACCOUNTS) { "wallet catalog exceeds structural count boundary" }
        val revision = java.lang.Long.parseUnsignedLong(expectedRevision)
        val checked = accountIds.map { it.requireSize(32, "accountId") }.toTypedArray()
        return requestOperation({ (call { Bindings.nativeReorderWalletAccounts(it, revision, flattenAccounts(checked), checked.size) }) }) {
            (it.value as CitizenWalletState)
        }
    }

    /** 唯一Core同修订CAS；不触发默认账户授权或金库访问。 / Use the sole Core CAS at the same revision, without triggering default-account authorization or vault access. */
    fun setActiveWallet(expectedRevision: String, walletIndex: Long): CitizenSdkOperation<CitizenWalletState> {
        require(walletIndex in 0..0xffffffffL)
        require(Regex("^(0|[1-9][0-9]*)$").matches(expectedRevision))
        val revision = java.lang.Long.parseUnsignedLong(expectedRevision)
        return requestOperation({ (call { Bindings.nativeSetActiveWallet(it, revision, walletIndex) }) }) { (it.value as CitizenWalletState) }
    }

    fun renameWallet(expectedRevision: String, walletIndex: Long, name: String): CitizenSdkOperation<CitizenWalletState> {
        require(walletIndex in 0..0xffffffffL)
        require(Regex("^(0|[1-9][0-9]*)$").matches(expectedRevision))
        val revision = java.lang.Long.parseUnsignedLong(expectedRevision)
        val normalized = checkedAccountName(name)
        return requestOperation({ (call { Bindings.nativeRenameWallet(it, revision, walletIndex, normalized.toByteArray(Charsets.UTF_8)) }) }) { (it.value as CitizenWalletState) }
    }

    fun renameAccount(accountId: ByteArray, name: String): CitizenSdkOperation<CitizenWalletState> {
        val normalized = checkedAccountName(name)
        return requestOperation({ run { val nativeArg0 = accountId.requireSize(32, "accountId"); call { Bindings.nativeRenameAccount(it, nativeArg0, normalized.toByteArray(Charsets.UTF_8)) } } }) {
            (it.value as CitizenWalletState)
        }
    }

    fun deleteAccount(accountId: ByteArray): CitizenSdkOperation<CitizenWalletState> =
        requestOperation({ run { val nativeArg0 = accountId.requireSize(32, "accountId"); call { Bindings.nativeDeleteAccount(it, nativeArg0) } } }) {
            (it.value as CitizenWalletState)
        }

    fun setActiveWalletAccount(accountId: ByteArray): CitizenSdkOperation<CitizenWalletProfile> =
        requestOperation({ run { val nativeArg0 = accountId.requireSize(32, "accountId"); call { Bindings.nativeSetActiveWalletAccount(it, nativeArg0) } } }) {
            requireWalletProfile(it, "set active wallet account")
        }

    /** 胁迫/PIN清除不追加认证；用户主动“签名并删除”使用独立授权入口。 / Coercion/PIN removal without additional authentication; users take the initiative to "sign and delete" to use the independent authorization entrance. */
    fun deleteWallet(): CitizenSdkOperation<CitizenWalletState> =
        requestOperation({ call { Bindings.nativeDeleteWallet(it) } }) { it.value as CitizenWalletState }
    fun signAndDeleteWallet(): CitizenSdkOperation<CitizenWalletState> =
        requestOperation({ call { Bindings.nativeSignAndDeleteWallet(it) } }) { it.value as CitizenWalletState }

    /** 清理完成后读公开profile；取消只转交当前真实请求，不提前完成结果。 / Read the public profile after cleaning up; cancel only forward the current real request, do not complete the result in advance. */
    fun reconcileWalletCleanup(): CitizenSdkOperation<CitizenWalletProfile?> {
        val cleanup = emptyOperation { (call { Bindings.nativeReconcileWalletCleanup(it) }) }
        val current = java.util.concurrent.atomic.AtomicReference<() -> Boolean>(cleanup::cancel)
        val result = cleanup.future.thenCompose {
            val read = requestOperation({ (call { Bindings.nativeGetWalletProfile(it) }) }) { (it.value as CitizenWalletProfile?) }
            current.set(read::cancel)
            read.future
        }
        return CitizenSdkOperation(cleanup.operationId, result) { current.get().invoke() }
    }

    /** 通用签名只接收不透明载荷；应用业务语义不会进入 SDK。 / Universal signatures only receive opaque loads; application business semantics will not enter SDK. */


    /**
     * SDK 钱包的默认账户变更。完整有序账户集由旧默认账户授权；应用不能指定 / The default account change of SDK wallet. The complete and orderly account set is authorized by the old default account; the application cannot specify
     * 签名者、签名域、QR action 或绕过 CAS 直接设置默认账户。 / Signer, signature domain, QR action or bypass CAS to directly set the default account.
     */
    fun beginDefaultAccountChange(
        expectedRevision: String,
        orderedAccountIds: List<ByteArray>,
        ttlSeconds: Long = 120,
    ): CitizenSdkOperation<CitizenDefaultAccountChangeOutcome> {
        require(orderedAccountIds.size in 1..256) {
            "default-account change must contain 1..256 accounts"
        }
        require(ttlSeconds in 1..300) { "ttlSeconds must be in 1..300" }
        val revision = java.lang.Long.parseUnsignedLong(expectedRevision)
        val checked = orderedAccountIds.map {
            it.requireSize(32, "accountId")
        }.toTypedArray()
        return requestOperation({ (call {
        Bindings.nativeBeginDefaultAccountChange(
            it, revision, flattenAccounts(checked), checked.size, ttlSeconds,
        )
    }) }) {
            (it.value as? CitizenDefaultAccountChangeOutcome)
                ?: throw CitizenSdkException(
                    CitizenSdkErrorCode.INTEGRITY,
                    "Core returned an invalid default-account-change result kind",
                )
        }
    }

    fun consumeDefaultAccountChange(
        sessionId: String,
        response: String,
    ): CitizenSdkOperation<CitizenDefaultAccountChangeOutcome> {
        requireExternalSigningText(sessionId, response)
        return requestOperation({ (call {
        Bindings.nativeConsumeDefaultAccountChange(
            it,
            sessionId.toByteArray(Charsets.UTF_8),
            response.toByteArray(Charsets.UTF_8),
        )
    }) }) {
            (it.value as? CitizenDefaultAccountChangeOutcome)
                ?: throw CitizenSdkException(
                    CitizenSdkErrorCode.INTEGRITY,
                    "Core returned an invalid default-account-change result kind",
                )
        }
    }

    /** QR 协议与会话都由 Rust 处理；图像编解码在五端共同使用 ZXing-C++。 / The QR protocol and the session are processed by Rust; ZXing-C++ is used for image coding and decoding at five ends. */
    fun parseForPurpose(text: String, purpose: CitizenQrScanPurpose): CitizenQrScanResult =
        CitizenQrScanResult.forPurpose(qrParse(text), purpose)

    /** 宿主只提供预览纹理和监听器；权限、CameraX、帧识别及资源释放均由SDK管理。 / The host only provides preview textures and listeners; permissions, CameraX, frame recognition and resource release are all managed by SDK. */
    fun openCapture(
        activity: FragmentActivity,
        texture: android.graphics.SurfaceTexture,
        purpose: CitizenQrScanPurpose,
        listener: CitizenSdkQrCapture.Listener,
    ): CompletableFuture<CitizenSdkQrCapture> = synchronized(lifecycleGate) {
        requireOpen(); requireQrModule()
        check(android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) { "camera admission requires main thread" }
        if (activity.isDestroyed || activity.isFinishing) throw CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera host is unavailable")
        val resource = CitizenSdkQrCapture(this, activity, texture, purpose, listener)
        qrCaptures.add(resource)
        resource.closed.whenComplete { _, _ -> qrCaptures.remove(resource) }
        try { resource.open() } catch (error: Throwable) {
            resource.close().thenCompose { failedFuture<CitizenSdkQrCapture>(error) }
        }
    }

    @JvmSynthetic
    internal fun closeResources(): List<CompletableFuture<Void>> =
        privateKeys.toList().map { it.close() } + qrCaptures.toList().map { it.close() }

    fun qrParse(text: String): CitizenQrDocument =
        synchronized(lifecycleGate) { requireOpen(); (call {
        CitizenQrDocument.parse(strictUtf8(Bindings.nativeQrParse(it, text.toByteArray(Charsets.UTF_8))))
    }) }
    fun qrEncodeDocument(content: CitizenQrContent): CitizenQrDocument =
        synchronized(lifecycleGate) { requireOpen(); run { val nativeArg0 = content.inputJson; call {
        CitizenQrDocument.parse(strictUtf8(Bindings.nativeQrEncodeDocument(it, nativeArg0.toByteArray(Charsets.UTF_8))))
    } } }
    fun qrPrepareAccountAuthorization(action: Int, payload: ByteArray, accountId: String): CitizenQrAuthorization =
        synchronized(lifecycleGate) { requireOpen(); (call {
        CitizenQrAuthorization.parse(strictUtf8(Bindings.nativeQrPrepareAccountAuthorization(it, action, payload, accountId.toByteArray(Charsets.UTF_8))))
    }) }

    fun qrCreateSignRequest(
        action: Int, signerAccountId: ByteArray, reviewPayload: ByteArray, ttlSeconds: Long,
    ): String = synchronized(lifecycleGate) {
        requireOpen()
        run { val nativeArg1 = signerAccountId.requireSize(32, "signerAccountId"); val nativeArg2 = reviewPayload.clone(); call { strictUtf8(Bindings.nativeQrCreateSignRequest(it, action, nativeArg1, nativeArg2, ttlSeconds)) } }
    }

    /** 只验证本实例会话，不消费；最终提交仍须调用原消费入口。 / Only verify this instance session and do not consume; the final submission still needs to call the original consumption entrance. */
    fun qrValidateSignResponse(sessionId: String, response: String) =
        synchronized(lifecycleGate) { requireOpen(); (call { Bindings.nativeQrValidateSignResponse(it, sessionId.toByteArray(Charsets.UTF_8), response.toByteArray(Charsets.UTF_8)) }) }

    fun qrConsumeSignResponse(text: String): ByteArray =
        synchronized(lifecycleGate) { requireOpen(); (call { Bindings.nativeQrConsumeSignResponse(it, text.toByteArray(Charsets.UTF_8)).also { bytes -> check(bytes.size == 64 || bytes.size == 5261) } }) }

    fun qrCancelSignRequest(requestId: String): Boolean =
        synchronized(lifecycleGate) { requireOpen(); (call { Bindings.nativeQrCancelSignRequest(it, requestId.toByteArray(Charsets.UTF_8)) }) }

    fun qrEncodeAccountId(accountId: ByteArray): String =
        synchronized(lifecycleGate) { requireOpen(); run { val nativeArg0 = accountId.requireSize(32, "accountId"); call { strictUtf8(Bindings.nativeQrEncodeAccountId(it, nativeArg0)) } } }

    fun qrDecodeLuminance(data: ByteArray, width: Int, height: Int, rowStride: Int): CitizenQrDocument =
        synchronized(lifecycleGate) {
            requireOpen(); requireQrModule()
            run { val nativeArg0 = data.clone(); qrDecodeLuminanceAll(nativeArg0, width, height, rowStride, firstOnly = true).first() }
        }

    /** 相册只提供编码图片字节；尺寸检查、像素解码、ZXing识别和用途过滤全部在SDK。 / Albums only provide encoded picture bytes; size checking, pixel decoding, ZXing identification and use filtering are all in SDK. */
    fun decodeImage(encodedImage: ByteArray, purpose: CitizenQrScanPurpose): List<CitizenQrScanResult> {
        require(encodedImage.isNotEmpty() && encodedImage.size <= 16 * 1024 * 1024) { "encoded image size is invalid" }
        synchronized(lifecycleGate) { requireOpen(); requireQrModule() }
        val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
        android.graphics.BitmapFactory.decodeByteArray(encodedImage, 0, encodedImage.size, bounds)
        require(bounds.outWidth in 1..4096 && bounds.outHeight in 1..4096) { "decoded image dimensions are invalid" }
        val bitmap = android.graphics.BitmapFactory.decodeByteArray(encodedImage, 0, encodedImage.size)
            ?: throw CitizenSdkException(CitizenSdkErrorCode.DECODE, "encoded image could not be decoded")
        if (bitmap.width !in 1..4096 || bitmap.height !in 1..4096) {
            bitmap.recycle()
            throw CitizenSdkException(CitizenSdkErrorCode.INVALID_ARGUMENT, "decoded image dimensions are invalid")
        }
        val luminance = ByteArray(bitmap.width * bitmap.height)
        val row = IntArray(bitmap.width)
        try {
            for (y in 0 until bitmap.height) {
                bitmap.getPixels(row, 0, bitmap.width, 0, y, bitmap.width, 1)
                for (x in row.indices) {
                    val color = row[x]
                    luminance[y * bitmap.width + x] = (((color shr 16 and 255) * 77 +
                        (color shr 8 and 255) * 150 + (color and 255) * 29) shr 8).toByte()
                }
            }
            val documents = try {
                synchronized(lifecycleGate) { requireOpen(); this.qrDecodeLuminanceAll(luminance, bitmap.width, bitmap.height, bitmap.width) }
            } catch (error: CitizenSdkException) {
                if (error.code == CitizenSdkErrorCode.NOT_FOUND) return emptyList()
                throw error
            }
            return documents.map { CitizenQrScanResult.forPurpose(it, purpose) }
        } finally { row.fill(0); luminance.fill(0); bitmap.recycle() }
    }

    fun qrEncode(text: String, scale: Int = 4): CitizenQrImage =
        synchronized(lifecycleGate) {
            requireOpen(); requireQrModule()
            (call {
        val encoded = Bindings.nativeQrEncode(it, text.toByteArray(Charsets.UTF_8), scale)
        require(encoded.size >= 8) { "QR image result is truncated" }
        val header = ByteBuffer.wrap(encoded, 0, 8).order(ByteOrder.LITTLE_ENDIAN)
        val width = header.int
        val height = header.int
        require(width in 1..4096 && height in 1..4096 && encoded.size - 8 == width * height) {
            "QR image result dimensions are invalid"
        }
        CitizenQrImage(width, height, encoded.copyOfRange(8, encoded.size))
    })
        }

    /** Core返回审阅事实；是否确认和如何展示由宿主自己的UI负责。 / Core returns to review the facts; whether to confirm and how to display is the responsibility of the host's own UI. */
    fun reviewQrRequest(text: String): CitizenSdkOperation<CitizenQrReview> =
        requestOperation({ (call { Bindings.nativeReviewQrSignRequest(it, text.toByteArray(Charsets.UTF_8)) }) }) {
            CitizenQrReview(this,it.handle,it.value as String) { review -> qrReviews.remove(review) }
                .also { review -> qrReviews.add(review);it.keep() }
        }

    fun signQrRequest(review: CitizenQrReview): CitizenSdkOperation<CitizenQrSigned> {
        val operation = review.withHandle(this) { token ->
            requestOperation({ (call { Bindings.nativeSignQrRequest(it, token) }) }) {
                val document=CitizenQrDocument.parse(it.value as String)
                CitizenQrSigned(document)
            }
        }
        // Core原子领取阻止重复签名；显式release单独归还引用，清理失败不掩盖已接纳操作。 / Core atomic collection prevents duplicate signatures; explicit release returns references separately, and the cleanup failure does not cover up the accepted operation.
        return operation
    }

    fun resetQrScan() { call { Bindings.nativeQrResetScan(it) } }
    fun qrEncoder(text: String): CitizenQrTransport = synchronized(lifecycleGate) {requireOpen();requireQrModule();CitizenQrTransport(text) { qrTransports.remove(it) }.also {qrTransports.add(it)}}
    fun qrDecoder(): CitizenQrTransport = synchronized(lifecycleGate) {requireOpen();requireQrModule();CitizenQrTransport(null) { qrTransports.remove(it) }.also {qrTransports.add(it)}}

    private fun requireQrModule() {
        if (selectedModules and CitizenSdkModules.QR == 0) throw CitizenSdkException(
            CitizenSdkErrorCode.UNSUPPORTED, "CitizenSDK QR module is not enabled",
        )
    }

    fun sign(accountId: ByteArray, message: ByteArray): CitizenSdkOperation<CitizenSignature> {
        InputLimits.requireSignPayload(message.size)
        return requestOperation({
            run { val nativeArg0 = accountId.requireSize(32, "accountId"); val nativeArg1 = message.clone(); call { Bindings.nativeSignWalletPayload(it, nativeArg0, nativeArg1) } }
        }) { (it.value as CitizenSignature) }
    }

    fun beginSigning(intent: CitizenSigningIntent): CitizenSdkOperation<CitizenSigningOutcome> =
        requestOperation({ (call {
        Bindings.nativeBeginSigning(
            it,
            intent.accountId(),
            intent.payload(),
            when (intent.transform) {
                CitizenSigningTransform.RAW -> 1
                CitizenSigningTransform.SUBSTRATE_SIGNING_PAYLOAD -> 2
                CitizenSigningTransform.BLAKE2_DOMAIN -> 3
            },
            intent.domain(),
            when (intent.externalSignerTransport) {
                null -> 0
                CitizenExternalSignerTransport.QR_V1 -> 1
            },
            intent.opaqueAction,
            intent.ttlSeconds,
        )
    }) }) {
            (it.value as? CitizenSigningOutcome)
                ?: throw CitizenSdkException(
                    CitizenSdkErrorCode.INTEGRITY,
                    "Core returned an invalid signing result kind",
                )
        }

    fun consumeExternalSignature(
        sessionId: String,
        response: String,
    ): CitizenSdkOperation<CitizenSigningOutcome> {
        requireExternalSigningText(sessionId, response)
        return requestOperation({ (call {
        Bindings.nativeConsumeExternalSignature(
            it,
            sessionId.toByteArray(Charsets.UTF_8),
            response.toByteArray(Charsets.UTF_8),
        )
    }) }) {
            (it.value as? CitizenSigningOutcome)
                ?: throw CitizenSdkException(
                    CitizenSdkErrorCode.INTEGRITY,
                    "Core returned an invalid signing result kind",
                )
        }
    }

    fun cancelSigningSession(sessionId: String): Boolean {
        require(sessionId.toByteArray(Charsets.UTF_8).size in 1..128) {
            "external signing sessionId must contain 1..128 UTF-8 bytes"
        }
        return synchronized(lifecycleGate) {
            requireOpen()
            (call {
        Bindings.nativeCancelSigningSession(it, sessionId.toByteArray(Charsets.UTF_8))
    })
        }
    }

    private fun requireExternalSigningText(sessionId: String, response: String) {
        require(sessionId.toByteArray(Charsets.UTF_8).size in 1..128) {
            "external signing sessionId must contain 1..128 UTF-8 bytes"
        }
        require(response.toByteArray(Charsets.UTF_8).size in 1..65536) {
            "external signing response must contain 1..65536 UTF-8 bytes"
        }
    }

    /** 准备应用拥有的不透明 RuntimeCall 字节，不接触任何钱包秘密。 / Prepares application-owned opaque RuntimeCall bytes without touching wallet secrets. */
    fun prepareTransaction(
        sourceAccountId: ByteArray,
        callData: ByteArray,
    ): CompletableFuture<CitizenPreparedTransaction> {
        require(callData.size in 1..1024 * 1024) { "callData must contain 1..1 MiB bytes" }
        val source = sourceAccountId.requireSize(32, "sourceAccountId")
        val copiedCall = callData.clone()
        return request({ (call { Bindings.nativePrepareTransaction(it, source, copiedCall) }) }) { result ->
            val prepared=result.value as CitizenPreparedTransaction
            if(!prepared.sourceAccountId().contentEquals(source)||preparedTransactions.putIfAbsent(prepared.preparationId,prepared.nativeHandle)!=null){
                throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY,"Core返回不匹配或重复的交易准备")
            }
            prepared.release={if(preparedTransactions.remove(prepared.preparationId,prepared.nativeHandle))call{Bindings.nativeReleasePreparedTransaction(it,prepared.nativeHandle)}}
            result.keep()
            prepared

        }
    }

    /** 正好取消了这个立面拥有的一个准备。 / Cancels exactly one preparation owned by this facade. */
    fun cancelPreparedTransaction(preparationId: String) {
        require(PREPARATION_ID.matches(preparationId)) { "preparationId is invalid" }
        val token = preparedTransactions.remove(preparationId)
            ?: throw CitizenSdkException(
                CitizenSdkErrorCode.NOT_FOUND,
                "Transaction preparation was not found",
            )
        try {
            (call { Bindings.nativeReleasePreparedTransaction(it, token) })
        } catch (error: Throwable) {
            preparedTransactions.putIfAbsent(preparationId, token)
            throw error
        }
    }

    fun executePreparedTransaction(preparationId: String): CompletableFuture<CitizenTransactionExecution> {
        require(PREPARATION_ID.matches(preparationId)) { "preparationId is invalid" }
        val token = preparedTransactions.remove(preparationId)
            ?: throw CitizenSdkException(CitizenSdkErrorCode.NOT_FOUND, "Transaction preparation was not found")
        return try {
            request({ (call { Bindings.nativeExecutePreparedTransaction(it, token) }) }) {
                (it.value as CitizenTransactionExecution)
            }
        } catch (error: Throwable) {
            // 同步入场失败不会消耗核心句柄。 / A synchronous admission failure does not consume the Core handle.
            preparedTransactions.putIfAbsent(preparationId, token)
            throw error
        }
    }

    enum class CitizenPayInterval(val wire: String) { MONTHLY("monthly"), YEARLY("yearly") }
    enum class CitizenPayParty(val wire: String) { PAYER("payer"), RECIPIENT("recipient") }
    data class CitizenPayActor(val cid: String, val role: String) {
        internal fun wire() = JSONObject().put("cid", cid).put("role", role)
    }
    enum class CitizenPayRecipientKind(val wire: String) { INSTITUTION("institution"), PERSON("person") }
    data class CitizenPayRecipientSubject(val kind: CitizenPayRecipientKind, val cid: String) {
        internal fun wire() = JSONObject().put("kind", kind.wire).put("cid", cid)
    }
    data class CitizenPayTerms(
        val payer: String, val recipient: String, val recipientSubject: CitizenPayRecipientSubject,
        val amount: java.math.BigInteger,
        val authorizationId: String, val validUntilMs: Long, val actor: CitizenPayActor? = null,
    ) {
        internal fun wire() = JSONObject().put("payer", payer).put("recipient", recipient)
            .put("recipientSubject", recipientSubject.wire()).put("amount", amount.toString()).put("authorizationId", authorizationId)
            .put("validUntilMs", validUntilMs).put("actor", actor?.wire())
    }

    fun prepareCitizenPayOnce(genesisHash: String, signer: String, terms: CitizenPayTerms) =
        prepareCitizenPay(genesisHash, JSONObject().put("op", "payOnce").put("signer", signer).put("terms", terms.wire()))

    fun prepareCitizenPayRecurring(genesisHash: String, signer: String, terms: CitizenPayTerms, interval: CitizenPayInterval) =
        prepareCitizenPay(genesisHash, JSONObject().put("op", "startRecurring").put("signer", signer)
            .put("terms", terms.wire()).put("interval", interval.wire))

    fun prepareCitizenPayTermination(genesisHash: String, signer: String, agreementId: String,
        payer: String, recipient: String, party: CitizenPayParty, actor: CitizenPayActor? = null) =
        prepareCitizenPay(genesisHash, JSONObject().put("op", "terminate").put("signer", signer)
            .put("agreementId", agreementId).put("payer", payer).put("recipient", recipient)
            .put("party", party.wire).put("actor", actor?.wire()))

    fun getCitizenPayPayment(genesisHash: String, agreementId: String, period: Long) =
        queryCitizenPay(genesisHash, JSONObject().put("op", "payment").put("agreementId", agreementId).put("period", period))

    fun resolveCitizenPayRecipient(genesisHash: String, subject: CitizenPayRecipientSubject) =
        queryCitizenPay(genesisHash, JSONObject().put("op", "resolveRecipient").put("subject", subject.wire()))

    /** Prepare a CitizenPay payment, agreement, or termination for the existing signing flow. */
    fun prepareCitizenPay(genesisHash: String, action: JSONObject): CompletableFuture<CitizenPreparedTransaction> {
        val input = JSONObject().put("genesisHash", genesisHash).put("action", action)
            .toString().toByteArray(Charsets.UTF_8)
        return request({ call { Bindings.nativeCitizenPay(it, input) } }) { result ->
            val prepared = result.value as CitizenPreparedTransaction
            if (preparedTransactions.putIfAbsent(prepared.preparationId, prepared.nativeHandle) != null)
                throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "Duplicate CitizenPay preparation")
            prepared.release = { if (preparedTransactions.remove(prepared.preparationId, prepared.nativeHandle))
                call { Bindings.nativeReleasePreparedTransaction(it, prepared.nativeHandle) } }
            result.keep()
            prepared
        }
    }

    /** Read a CitizenPay result together with its verified finalized block. */
    fun queryCitizenPay(genesisHash: String, action: JSONObject): CompletableFuture<JSONObject> {
        val input = JSONObject().put("genesisHash", genesisHash).put("action", action)
            .toString().toByteArray(Charsets.UTF_8)
        return request({ call { Bindings.nativeCitizenPay(it, input) } }) {
            JSONObject(strictUtf8(it.value as ByteArray))
        }
    }

    private fun <T> onchainTransfer(input: ByteArray, decode: (Any?) -> T): CompletableFuture<T> {
        require(input.size in 1..4096) { "Invalid transfer request size" }
        val copy = input.clone()
        return request({ call { Bindings.nativeOnchainTransfer(it, copy) } }) { decode(it.value) }
    }

    fun previewOnchainTransfer(input: ByteArray): CompletableFuture<ByteArray> =
        onchainTransfer(input) { (it as ByteArray).clone() }

    fun confirmOnchainTransfer(input: ByteArray): CompletableFuture<CitizenTransactionExecution> {
        if (!Log.isLoggable(TX_LOG_TAG, Log.DEBUG) || input.size !in 1..4096) {
            return onchainTransfer(input) { it as CitizenTransactionExecution }
        }
        val copy = input.clone()
        val id = runCatching { JSONObject(strictUtf8(copy)).optString("transferId") }.getOrNull()
        if (id == null || !transferTraceId.matches(id)) {
            return onchainTransfer(copy) { it as CitizenTransactionExecution }
        }
        txTrace("android_sdk_confirm_start") { "transfer_id=$id" }
        val operation = requestOperation({
            txMeasure("android_jni_admission", { "transfer_id=$id" }) {
                call { Bindings.nativeOnchainTransfer(it, copy) }.also { requestId ->
                    txTrace("android_jni_request_id") {
                        "transfer_id=$id request_id=${java.lang.Long.toUnsignedString(requestId)}"
                    }
                }
            }
        }) { result ->
            txMeasure("android_confirm_projection", { "transfer_id=$id" }) {
                result.value as CitizenTransactionExecution
            }
        }
        operation.future.whenComplete { _, error ->
            txTrace("android_sdk_confirm_end") {
                "transfer_id=$id request_id=${operation.operationId} success=${error == null}"
            }
        }
        return operation.future
    }

    fun cancelOnchainTransfer(input: ByteArray): CompletableFuture<Unit> =
        onchainTransfer(input) { Unit }

    fun getOnchainTransferRecord(input: ByteArray): CompletableFuture<CitizenTransactionHistoryPage> =
        onchainTransfer(input) { it as CitizenTransactionHistoryPage }

    fun consumePreparedTransactionQrResponse(
        executionId: String,
        response: String,
    ): CompletableFuture<CitizenTransactionExecution.Completed> {
        val id = executionIdBytes(executionId)
        require(response.toByteArray(Charsets.UTF_8).size in 1..65536) {
            "response must contain 1..65536 UTF-8 bytes"
        }
        return request({ run { val nativeArg1 = response.toByteArray(Charsets.UTF_8); call { Bindings.nativeConsumePreparedTransactionQrResponse(it, id, nativeArg1) } } }) {
            val value = (it.value as CitizenTransactionExecution)
            value as? CitizenTransactionExecution.Completed
                ?: throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "Core did not return a terminal execution")
        }
    }

    fun cancelPreparedTransactionExecution(executionId: String) {
        run { val nativeArg0 = executionIdBytes(executionId); call { Bindings.nativeCancelPreparedTransactionExecution(it, nativeArg0) } }
    }

    private fun executionIdBytes(value: String): ByteArray {
        require(PREPARATION_ID.matches(value)) { "executionId is invalid" }
        return ByteArray(16) { index ->
            value.substring(2 + index * 2, 4 + index * 2).toInt(16).toByte()
        }
    }

    /** 读取仅包含SDK提交的通用事务的确定性页面。 / Reads a deterministic page containing only SDK-submitted generic transactions. */
    fun getTransactionHistory(
        beforeExecutionId: String? = null,
        limit: Int = 100,
    ): CompletableFuture<CitizenTransactionHistoryPage> {
        require(limit in 1..100) { "limit must be within 1..100" }
        val before = beforeExecutionId?.let(::executionIdBytes)
        return request({ (call { Bindings.nativeGetTransactionHistory(it, before, limit) }) }) {
            (it.value as CitizenTransactionHistoryPage)
        }
    }

    /** 最多对一个有界的通用执行批次进行核对。 / Reconciles at most one bounded generic execution batch. */
    fun syncTransactionHistory(): CompletableFuture<CitizenTransactionHistoryPage> =
        request({ (call { Bindings.nativeSyncTransactionHistory(it) }) }) {
            (it.value as CitizenTransactionHistoryPage)
        }

    /** 只打开无窗口资源；原应用页面决定何时显示、请求reveal和关闭。 / Only open no window resources; the original application page decides when to display, request to be revealed and closed. */
    fun openPrivateKey(accountId: ByteArray): CompletableFuture<CitizenSdkPrivateKey> =
        synchronized(lifecycleGate) {
            requireOpen()
            val host = hostServices.privateKeyActivity()
                ?: throw CitizenSdkException(CitizenSdkErrorCode.AUTHENTICATION_REQUIRED, "private key requires a foreground host")
            val resource = CitizenSdkPrivateKey(this, accountId.requireSize(32, "accountId"), host)
            privateKeys.add(resource)
            resource.closed.whenComplete { _, _ -> privateKeys.remove(resource) }
            resource.opened
        }

    @JvmSynthetic
    internal fun openPrivateKeyResource(accountId: ByteArray, buffer: PrivateKeyReceiver, host: FragmentActivity): Pair<Long, CitizenSdkOperation<Unit>> {
        buffer.bindAuthenticationRegistry { operationId -> hostServices.registerPrivateKeyAuthentication(operationId, host) }
        var identities: LongArray? = null
        val core = synchronized(lifecycleGate) {
            requireOpen()
            requests.submitOperation({
                (call { Bindings.nativeOpenPrivateKeyView(it, accountId, buffer) }).also { identities = it }[0]
            }, {
                check(it.value === Unit) { "private key view returned a non-empty result" }
                Unit
            })
        }
        val ids = checkNotNull(identities)
        val drained = core.future.whenComplete { _, _ ->
            // 普通请求已真实排空，才释放 JNI global ref；阶段 settled 绝不能走此路径。 / Release the JNI global ref only after an ordinary request actually drains; a settled phase must never take this path.
            run { val nativeArg0 = ids[2]; call { Bindings.nativeReleasePrivateKeyViewContext(nativeArg0) } }
            buffer.authenticationId()?.let(hostServices::releasePrivateKeyAuthentication)
            readinessBoundaryCompleted()
        }
        return ids[1] to CitizenSdkOperation(core.operationId, drained, core::cancel)
    }
    @JvmSynthetic internal fun revealPrivateKeyResource(viewId: Long) = (call { Bindings.nativeRevealPrivateKeyView(it, viewId) })
    @JvmSynthetic internal fun cancelPrivateKeyResource(viewId: Long) = (call { Bindings.nativeCancelPrivateKeyView(it, viewId) })
    @JvmSynthetic internal fun finishPrivateKeyResource(viewId: Long) = (call { Bindings.nativeFinishPrivateKeyView(it, viewId) })
    @JvmSynthetic internal fun isPrivateKeyAuthenticationActive(operationId: Long, activity: FragmentActivity): Boolean =
        hostServices.isPrivateKeyAuthenticationActive(operationId, activity)
    @JvmSynthetic internal fun cancelPrivateKeyAuthentication(operationId: Long) = hostServices.cancelPrivateKeyAuthentication(operationId)

    /** 输入字节仅在同步接纳期间借用；Core在返回请求前复制并负责清零。 / Input bytes are only borrowed during synchronous acceptance; Core copies and is responsible for zeroing before returning the request. */
    fun prepareWalletCreation(wordCount: Int, password: ByteArray = byteArrayOf()): CitizenSdkOperation<CitizenSdkPreparedWallet> =
        requestOperation({
            InputLimits.requireWalletSecret("password", password.size)
            (call { Bindings.nativePrepareWalletCreation(it, wordCount, password) })
        }) {
            CitizenSdkPreparedWallet.create(this, it.value as Long, ::commitPreparedWallet) {
                prepared -> preparedWallets.remove(prepared)
            }
                .also { prepared -> preparedWallets.add(prepared);it.keep() }
        }

    fun importWallet(mnemonic: ByteArray, password: ByteArray = byteArrayOf()): CitizenSdkOperation<CitizenWalletProfile> =
        requestOperation({
            InputLimits.requireWalletSecret("mnemonic", mnemonic.size)
            InputLimits.requireWalletSecret("password", password.size)
            (call { Bindings.nativeImportWallet(it, mnemonic, password) })
        }) { requireWalletProfile(it, "import wallet") }

    fun addWalletAccounts(
        mnemonic: ByteArray,
        password: ByteArray = byteArrayOf(),
        indices: IntArray,
        derivation: CitizenAccountDerivation = CitizenAccountDerivation.AUTOMATIC,
    ): CitizenSdkOperation<CitizenWalletProfile> {
        InputLimits.requireAddAccountIndices(indices)
        return requestOperation({
            InputLimits.requireWalletSecret("mnemonic", mnemonic.size)
            InputLimits.requireWalletSecret("password", password.size)
            (call { Bindings.nativeAddWalletAccounts(it, mnemonic, password, indices, derivation.value) })
        }) { requireWalletProfile(it, "add wallet accounts") }
    }

    /** 编号由Core在同一操作门内分配，绑定层不读max+1，也不进行追加后的二次查询。 / The number is assigned by Core within the same operation gate, and the binding layer does not read max+1, nor does it perform secondary queries after addition. */
    fun addNextWalletAccount(mnemonic: ByteArray, password: ByteArray = byteArrayOf(), derivation: CitizenAccountDerivation = CitizenAccountDerivation.AUTOMATIC): CitizenSdkOperation<CitizenWalletProfile> =
        requestOperation({
            InputLimits.requireWalletSecret("mnemonic", mnemonic.size)
            InputLimits.requireWalletSecret("password", password.size)
            (call { Bindings.nativeAddNextWalletAccount(it, mnemonic, password, derivation.value) })
        }) { requireWalletProfile(it, "add next wallet account") }

    private fun commitPreparedWallet(prepared: CitizenSdkPreparedWallet): CitizenSdkOperation<CitizenWalletProfile> =
        requestOperation({ prepared.commitRequest() }) { requireWalletProfile(it, "commit wallet creation") }

    @JvmSynthetic
    internal fun whenActivityReady(callback: (Throwable?) -> Unit): AutoCloseable =
        hostServices.whenActivityReady {
            val convergence = synchronized(lifecycleGate) { readinessBarrierLocked() }
            convergence.whenComplete { _, failure ->
                callback(failure?.let(::unwrapCompletion))
            }
        }

    /** 仅销毁达到检查点安全状态的 Core。RUNNING 实例必须先完成 [stop]，以持久化准确宿主检查点；STARTING/IMPORTING 或存在已受理请求时直接拒绝。START_FAILED 刻意允许不经 stop 销毁，以遵循单向导入状态失败合同。
     * Destroys only a checkpoint-safe Core state.
     *
     * A RUNNING instance must first complete [stop], which persists the exact
     * host checkpoint. STARTING/IMPORTING or any accepted request fails closed.
     * START_FAILED is intentionally destroyable without stop, as required by
     * the one-way imported-state failure contract. 私钥资源先撤销并排空，准备与 / the one-way imported-state failure contract. Revoke and drain private-key resources first, and release preparation and
     * 审阅资源先释放；Core回调仍在执行时close返回BUSY，绝不提前报告销毁成功。 / review resources before closure; close returns BUSY while Core callbacks are still executing and never reports successful destruction early.
     */
    override fun close() {
        synchronized(lifecycleGate) {
            if (closed.get()) return
            if (closeActive) throw CitizenSdkException(CitizenSdkErrorCode.BUSY, "CitizenSDK close is active")
            // 不在事件回调线程等待后续事件完成；未静止时拒绝，调用方在终态后重试。 / Do not wait for the subsequent event to be completed in the event callback thread; refuse when it is not stationary, and the caller will try again after the end state.
            if (readinessInFlight || readinessRetryPending) throw CitizenSdkException(
                CitizenSdkErrorCode.BUSY, "CitizenSDK capability refresh is active",
            )
            if (!closing.get()) {
                val captures = qrCaptures.toList()
                captures.forEach { it.close() }
                if (captures.any { !it.closed.isDone }) throw CitizenSdkException(CitizenSdkErrorCode.BUSY, "camera resources are still draining")
                privateKeys.toList().forEach { it.close() }
                requests.requireIdle()
                preparedWallets.toList().forEach { it.close() }
                qrReviews.toList().forEach { it.close() }
                qrTransports.toList().forEach { it.close() }
                walletInspections.toList().forEach { it.close() }
                ClosePolicy.validate((call { lifecycleFromValue(Bindings.nativeLifecycle(it)) }))
            }
            closing.set(true)
            closeActive = true
        }
        try {
            // 原生已销毁时继续完成宿主释放。只有存储释放成功才交付关闭终态。
            calls.close { Bindings.nativeDestroy(bridge) }
            eventSink = null
            preparedTransactions.clear()
            preparedWallets.clear()
            qrReviews.clear()
            walletInspections.clear()
            requests.close()
            eventListener = null
            hostServices.close()
            lifecycle = CitizenSdkLifecycle.DISPOSED
            closed.set(true)
        } finally {
            synchronized(lifecycleGate) { closeActive = false }
        }
    }

    private fun unitRequest(
        begin: () -> Long,
        notifyReadinessBoundary: Boolean = true,
    ): CompletableFuture<Void> {
        val source = request(begin, notifyReadinessBoundary) {
            if (it.value !== Unit) throw CitizenSdkException(
                CitizenSdkErrorCode.INTEGRITY,
                "Core returned a non-empty result for an empty operation",
            )
            Unit
        }
        val target = CompletableFuture<Void>()
        source.whenComplete { _, error ->
            if (error == null) target.complete(null) else target.completeExceptionally(error)
        }
        return target
    }

    private fun readinessChanged() {
        synchronized(lifecycleGate) {
            if (closed.get() || closing.get()) return
            check(readinessDesiredGeneration != Long.MAX_VALUE) {
                "CitizenSDK readiness generation space is exhausted"
            }
            readinessDesiredGeneration += 1
            if (readinessConvergence.isDone) readinessConvergence = CompletableFuture()
            // Activity 变化只标记代际；open 和私钥资源的显式等待才提交刷新。 / Activity changes only mark intergenerational; open and private key resources are explicitly waiting before they are submitted for refresh.
            // 避免 attachActivity 在 open 返回后抢占紧接着的 Core start 准入。 / Avoid attachActivity grabbing the next Core start access after open returns.
        }
    }

    /** 最多从一次刷新开始，并保留最新请求的边缘。 / Starts at most one refresh and preserves the newest requested edge. */
    private fun ensureReadinessRefreshLocked() {
        if (closed.get() || closing.get() || readinessInFlight ||
            readinessAppliedGeneration == readinessDesiredGeneration
        ) return
        val targetGeneration = readinessDesiredGeneration
        readinessInFlight = true
        readinessRetryPending = false
        val refresh = try {
            unitRequest({ (call { Bindings.nativeRefreshCapabilities(it) }) }, notifyReadinessBoundary = false)
        } catch (error: Throwable) {
            readinessInFlight = false
            handleReadinessFailureLocked(error)
            return
        }
        refresh.whenComplete { _, failure ->
            synchronized(lifecycleGate) {
                readinessInFlight = false
                if (failure == null) {
                    readinessAppliedGeneration = maxOf(readinessAppliedGeneration, targetGeneration)
                    if (readinessAppliedGeneration == readinessDesiredGeneration) {
                        readinessConvergence.complete(null)
                    } else {
                        ensureReadinessRefreshLocked()
                    }
                } else {
                    handleReadinessFailureLocked(failure)
                }
            }
        }
    }

    private fun handleReadinessFailureLocked(failure: Throwable) {
        val cause = unwrapCompletion(failure)
        if (cause is CitizenSdkException && cause.code == CitizenSdkErrorCode.BUSY) {
            readinessRetryPending = true
        } else {
            readinessConvergence.completeExceptionally(cause)
        }
    }

    private fun readinessBoundaryCompleted() {
        synchronized(lifecycleGate) {
            if (!closed.get() && readinessRetryPending) ensureReadinessRefreshLocked()
        }
    }

    private fun readinessBarrierLocked(): CompletableFuture<Void> {
        ensureReadinessRefreshLocked()
        return readinessConvergence
    }

    private fun readinessSettledLocked(): Boolean =
        !readinessInFlight && !readinessRetryPending &&
            readinessAppliedGeneration == readinessDesiredGeneration

    private fun awaitReadinessBarrier() {
        while (true) {
            val barrier = synchronized(lifecycleGate) {
                if (closed.get()) return
                readinessBarrierLocked()
            }
            try {
                barrier.get()
            } catch (error: ExecutionException) {
                throw unwrapCompletion(error)
            }
            if (synchronized(lifecycleGate) { closed.get() || readinessSettledLocked() }) return
        }
    }

    private fun unwrapCompletion(error: Throwable): Throwable = when (error) {
        is CompletionException, is ExecutionException -> error.cause ?: error
        else -> error
    }

    private fun <T> requestOperation(
        begin: () -> Long,
        notifyReadinessBoundary: Boolean = true,
        decode: (CoreResult) -> T,
    ): CitizenSdkOperation<T> {
        val operation = synchronized(lifecycleGate) {
            requireOpen()
            requests.submitOperation(begin, decode)
        }
        if (notifyReadinessBoundary) operation.future.whenComplete { _, _ -> readinessBoundaryCompleted() }
        return operation
    }

    private fun <T> request(
        begin: () -> Long,
        notifyReadinessBoundary: Boolean = true,
        decode: (CoreResult) -> T,
    ): CompletableFuture<T> = requestOperation(begin, notifyReadinessBoundary, decode).future

    private fun emptyOperation(begin: () -> Long): CitizenSdkOperation<Unit> =
        requestOperation(begin) {
            if (it.value !== Unit) throw CitizenSdkException(
                CitizenSdkErrorCode.INTEGRITY, "Core returned a non-empty result",
            )
            Unit
        }

    private fun checkedAccountName(name: String): String {
        InputLimits.requireWalletAccountNameInput(name)
        require(name.codePoints().noneMatch { value ->
            value in 0x00..0x1f || value in 0x7f..0x9f
        }) { "wallet account name must not contain control characters" }
        return name.trim().also { normalized ->
            require(normalized.codePointCount(0, normalized.length) in 1..30) {
                "wallet account name must contain 1..30 Unicode scalars"
            }
        }
    }

    /** 校验只返回Core原因和位置；绑定不复制密码或BIP39规则，不生成UI文案。 / The verification only returns the reason and location of Core; the binding does not copy the password or BIP39 rules, and does not generate UI copy. */
    fun validateWalletPassword(password: ByteArray): CitizenWalletInputValidation =
        validateWalletInput(1, password, 0)

    fun validateWalletMnemonic(mnemonic: ByteArray, wordCount: Int): CitizenWalletInputValidation =
        validateWalletInput(2, mnemonic, wordCount)

    private fun validateWalletInput(kind: Int, input: ByteArray, wordCount: Int): CitizenWalletInputValidation {
        require(kind == 1 && wordCount == 0 || kind == 2 && wordCount in listOf(12, 18, 24))
        if (input.size > InputLimits.MAX_WALLET_SECRET_BYTES) {
            return CitizenWalletInputValidation(CitizenWalletInputReason.INPUT_TOO_LONG, null)
        }
        val tuple = (call { Bindings.nativeValidateWalletInput(kind, input, wordCount) })
        check(tuple.size == 2 && tuple[0] in CitizenWalletInputReason.entries.indices)
        val reason = CitizenWalletInputReason.entries[tuple[0]]
        val position = if (tuple[1] == -1) null else tuple[1]
        check(if (reason == CitizenWalletInputReason.UNKNOWN_WORD) position != null && position in 0..23 else position == null)
        return CitizenWalletInputValidation(reason, position)
    }

    fun walletWordSuggestions(prefix: ByteArray): List<String> {
        InputLimits.requireWalletSecret("prefix", prefix.size)
        val bytes = (call { Bindings.nativeWalletWordSuggestions(prefix) })
        return try { bytes.toString(Charsets.UTF_8).split('\n').filter { it.isNotEmpty() } }
        finally { bytes.fill(0) }
    }

    private fun requireWalletProfile(
        result: CoreResult,
        operation: String,
    ): CitizenWalletProfile = (result.value as? CitizenWalletProfile?)
        ?: throw CitizenSdkException(
            CitizenSdkErrorCode.INTEGRITY,
            "$operation returned no wallet profile",
        )

    private fun <T> failedFuture(error: Throwable): CompletableFuture<T> =
        CompletableFuture<T>().also { it.completeExceptionally(error) }

    private fun requireOpen() {
        check(!closed.get() && !closing.get()) { "CitizenSdk is closing or closed" }
    }

    companion object {
        private val PREPARATION_ID = Regex("^0x[0-9a-f]{32}$")

        /** 派生默认值只读Core编译能力，产品不根据算法名称自行推断。 */
        val defaultAccountDerivation: CitizenAccountDerivation get() =
            CitizenAccountDerivation.entries.single { it.value == Bindings.defaultAccountDerivation() }

        @JvmStatic
        @JvmOverloads
        fun open(context: Context, listener: CitizenSdkEvents.Listener? = null,
                 modules: Int = CitizenSdkModules.FULL, network: CitizenNetwork? = null, storageRoot: java.io.File? = null): CitizenSdk {
            // 先执行唯一 Rust 合同，不加载未选模块资产或探测其设备资源。 / Execute the unique Rust contract first, and do not load the unselected module assets or detect its device resources.
            Bindings.validateModules(modules)
            val required = modules and (CitizenSdkModules.CHAIN or CitizenSdkModules.WALLET or CitizenSdkModules.SIGNING) != 0
            val selected = if (required) network ?: prepareNetwork(context, "CN", modules) else {
                require(network == null) { "QR-only does not use a network" }; null
            }
            val sdk = CitizenSdk(context, listener, modules, selected, storageRoot)
            return try {
                sdk.awaitReadinessBarrier()
                sdk
            } catch (error: Throwable) {
                runCatching { sdk.close() }
                throw error
            }
        }

        @JvmStatic
        @JvmOverloads
        fun prepareNetwork(context: Context, countryCode: String, modules: Int = CitizenSdkModules.FULL): CitizenNetwork {
            Bindings.validateModules(modules)
            val bytes = Assets.load(context.applicationContext, countryCode)
            val info = Bindings.nativeNetworkInfo(countryCode, bytes, modules)
            return CitizenNetwork(countryCode, bytes, info)
        }

        @JvmStatic
        fun verify(accountId: ByteArray, signature: ByteArray, message: ByteArray): Boolean {
            InputLimits.requireSignPayload(message.size)
            return Bindings.verifySignature(
                accountId.requireSize(32, "accountId"), signature.copyOf().also { require(it.size == 64 || it.size == 5261) { "invalid signature" } }, message,
            )
        }
        @JvmStatic
        fun encodePayload(payload: CitizenSigningPayload): ByteArray =
            Bindings.encodeSigningPayload(payload.kind, payload.fieldsJson.toByteArray(Charsets.UTF_8), payload.payloadBytes())
}


    @JvmSynthetic internal fun renameWalletAccount(accountId: ByteArray, name: String): Long =
        call { Bindings.nativeRenameWalletAccount(it, accountId, name.toByteArray(Charsets.UTF_8)) }

    @JvmSynthetic internal fun deleteWalletAccount(accountId: ByteArray): Long = call { Bindings.nativeDeleteWalletAccount(it, accountId) }

    @JvmSynthetic internal fun qrDecodeLuminanceAll(data: ByteArray, width: Int, height: Int, rowStride: Int, firstOnly: Boolean = false, transport: CitizenQrTransport? = null, progress: ((Int) -> Unit)? = null): List<CitizenQrDocument> {
        val encoded = call { Bindings.nativeQrDecodeLuminance(it, data, width, height, rowStride, true) }
        try {
            val reader = ByteBuffer.wrap(encoded).order(ByteOrder.LITTLE_ENDIAN)
            check(reader.remaining() >= 4)
            val count = reader.int
            check(count in 1..64)
            val documents = List(count) { index ->
                check(reader.remaining() >= 4)
                val length = reader.int
                check(length in 1..2331 && length <= reader.remaining())
                val text = ByteArray(length)
                reader.get(text)
                // 实时单次领取保持原入口“首个非空码”语义；不让后面的码改变首码结果。 / Real-time single collection maintains the semantics of "the first non-empty code" at the original entrance; do not allow the following code to change the first code result.
                try {
                    if (!firstOnly || index == 0) {
                        var raw = strictUtf8(text)
                        if (transport != null && raw.startsWith("ur:", ignoreCase = true)) {
                            val received = transport.next(raw); progress?.invoke(received.progress)
                            if (!received.complete) throw CitizenSdkException(CitizenSdkErrorCode.BUSY,"QR frames pending")
                            raw = received.text
                        }
                        qrParse(raw)
                    } else null
                } finally { text.fill(0) }
            }.filterNotNull()
            check(!reader.hasRemaining())
            return documents
        } finally { encoded.fill(0) }
    }

    @JvmSynthetic internal fun copyPreparedMnemonic(token: Long): ByteArray = call { Bindings.nativeCopyPreparedMnemonic(it, token) }

    private fun onNativeRequestCompleted(coreRequestId:Long,result:Long):Boolean = calls.callback {
        txTrace("android_core_callback") { "request_id=${java.lang.Long.toUnsignedString(coreRequestId)}" }
        val decoded = runCatching {
            txMeasure("android_core_decode", { "request_id=${java.lang.Long.toUnsignedString(coreRequestId)}" }) {
                try {
                    CoreResult(result,call{Bindings.nativeReadResult(it,result)}){keep->call{Bindings.nativeReleaseCompletion(it,result,keep)}}
                } catch(error:Throwable){call{Bindings.nativeReleaseCompletion(it,result,false)};throw error}
            }
        }
        requests.onCompletion(coreRequestId,decoded)
    }
    private fun onNativeCapabilities(sequence:Long) {
        calls.callback {
            val value=call{Bindings.nativeCapabilities(it)}
            eventSink?.invoke(CitizenSdkEvents.Event.CapabilitiesChanged(java.lang.Long.toUnsignedString(sequence),value))
        }
    }

    private fun onNativeLifecycle(sequence: Long, lifecycle: Int) {
        eventSink?.invoke(
            CitizenSdkEvents.Event.LifecycleChanged(
                java.lang.Long.toUnsignedString(sequence),
                lifecycleFromValue(lifecycle),
            ),
        )
    }

    private fun onNativeHistoryChanged(sequence: Long) {
        if (!calls.isClosed()) eventSink?.invoke(
            CitizenSdkEvents.Event.HistoryChanged(java.lang.Long.toUnsignedString(sequence)),
        )
    }

    private fun onNativeWalletChanged(sequence: Long) {
        if (!calls.isClosed()) eventSink?.invoke(
            CitizenSdkEvents.Event.WalletChanged(java.lang.Long.toUnsignedString(sequence)),
        )
    }

    private fun onNativeFinalizedBlockChanged(sequence:Long,result:Long):Boolean = calls.callback {
        try {
            val block=call{Bindings.nativeReadResult(it,result)} as CitizenBlockRef
            if(block.finality==CitizenFinality.FINALIZED&&!calls.isClosed())eventSink?.invoke(CitizenSdkEvents.Event.FinalizedBlockChanged(java.lang.Long.toUnsignedString(sequence),block))
        } finally {call{Bindings.nativeReleaseCompletion(it,result,false)}}
    }

    private fun <T> call(block: (Long) -> T): T = calls.call { block(bridge) }

    private fun flattenAccounts(values: Array<ByteArray>): ByteArray =
        ByteArray(values.size * 32).also { output ->
            values.forEachIndexed { index, value -> value.copyInto(output, index * 32) }
        }

    private fun lifecycleFromValue(value: Int): CitizenSdkLifecycle = when (value) {
        1 -> CitizenSdkLifecycle.CREATED
        2 -> CitizenSdkLifecycle.IMPORTING_STATE
        3 -> CitizenSdkLifecycle.STARTING
        4 -> CitizenSdkLifecycle.RUNNING
        5 -> CitizenSdkLifecycle.START_FAILED
        6 -> CitizenSdkLifecycle.STOPPED
        7 -> CitizenSdkLifecycle.DISPOSED
        else -> throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "unknown Core lifecycle $value")
    }

    private fun strictUtf8(value: ByteArray): String = StandardCharsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .onUnmappableCharacter(CodingErrorAction.REPORT)
        .decode(ByteBuffer.wrap(value)).toString()

    @JvmSynthetic internal fun releaseQrReview(token: Long) = call { Bindings.nativeReleaseQrReview(it, token) }


    @JvmSynthetic internal fun releasePreparedWallet(token: Long) {
        // 只有成功 destroy 才能把迟到的释放视为已完成；closing 仍明确拒绝。 / Only successful destroy can regard the late release as completed; closing still clearly rejects.
        if (!calls.isClosed()) call { Bindings.nativeReleasePreparedWallet(it, token) }
    }


    @JvmSynthetic internal fun releaseWalletInspection(token:Long) {
        if(!calls.isClosed()) call{Bindings.nativeReleaseWalletInspection(it,token)}
    }
    @JvmSynthetic internal fun commitPreparedWallet(token:Long):Long = call{Bindings.nativeCommitPreparedWallet(it,token)}
}

/** 本地签名始终使用 SDK 金库；静态验签只处理公开数据，不创建 SDK 或访问设备密钥。 / Local signing always uses the SDK vault; static signature verification handles only public data and neither creates an SDK instance nor accesses device keys. */


/** 在每个比例克隆/扁平化/JNI副本之前应用有界输入验证。 / Bounded input validation applied before every proportional clone/flatten/JNI copy. */
internal object InputLimits {
    const val MAX_BALANCE_ACCOUNTS = 1990
    const val MAX_SIGN_PAYLOAD_BYTES = 16 * 1024 * 1024
    const val MAX_WALLET_SECRET_BYTES = 1024
    const val MAX_ADD_ACCOUNT_INDICES = 1989
    // 热派生范围与冷账户容量、批次分别约束，按实际输入检查重复。 / The hot derivation range is constrained by the cold account capacity and batch respectively, and the check is repeated according to the actual input.
    const val MAX_ACCOUNT_INDEX = 19890604
    const val MAX_WALLET_ACCOUNTS = MAX_ACCOUNT_INDEX + 1
    const val MAX_COLD_WALLET_ACCOUNTS = 1990
    const val MAX_WALLET_CATALOG_ACCOUNTS = MAX_WALLET_ACCOUNTS + MAX_COLD_WALLET_ACCOUNTS
    const val MAX_WALLET_ACCOUNT_NAME_CODE_UNITS = 128
    const val MAX_STORAGE_KEY_BYTES = 4 * 1024
    const val MAX_STORAGE_BATCH_KEYS = 1024
    const val MAX_STORAGE_BATCH_KEY_BYTES = 1024 * 1024

    @JvmSynthetic
    fun requireStorageKey(key: ByteArray) {
        if (key.size !in 1..MAX_STORAGE_KEY_BYTES) throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "storage key must contain 1..$MAX_STORAGE_KEY_BYTES bytes",
        )
    }

    @JvmSynthetic
    fun requireStorageKeys(keys: List<ByteArray>) {
        if (keys.size !in 1..MAX_STORAGE_BATCH_KEYS) throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "storage batch must contain 1..$MAX_STORAGE_BATCH_KEYS keys",
        )
        var total = 0
        keys.forEach {
            requireStorageKey(it)
            total += it.size
            if (total > MAX_STORAGE_BATCH_KEY_BYTES) throw CitizenSdkException(
                CitizenSdkErrorCode.INVALID_ARGUMENT,
                "storage batch keys exceed $MAX_STORAGE_BATCH_KEY_BYTES bytes",
            )
        }
    }

    @JvmSynthetic
    fun requireBalanceAccountCount(count: Int) {
        if (count !in 0..MAX_BALANCE_ACCOUNTS) throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "balance accountIds must contain 0..$MAX_BALANCE_ACCOUNTS entries",
        )
    }

    @JvmSynthetic
    fun requireSignPayload(size: Int) {
        if (size !in 0..MAX_SIGN_PAYLOAD_BYTES) throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "sign payload exceeds $MAX_SIGN_PAYLOAD_BYTES bytes",
        )
    }

    @JvmSynthetic
    fun requireWalletSecret(label: String, size: Int) {
        if (size !in 0..MAX_WALLET_SECRET_BYTES) throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "$label exceeds $MAX_WALLET_SECRET_BYTES UTF-8 bytes",
        )
    }

    @JvmSynthetic
    fun requireAddAccountIndices(indices: IntArray) {
        if (indices.size !in 1..MAX_ADD_ACCOUNT_INDICES) throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "wallet index list must contain 1..$MAX_ADD_ACCOUNT_INDICES items",
        )
        val seen = HashSet<Int>()
        for (index in indices) {
            if (index !in 1..MAX_ACCOUNT_INDEX || !seen.add(index)) throw CitizenSdkException(
                CitizenSdkErrorCode.INVALID_ARGUMENT,
                "wallet indices must be unique values in 1..$MAX_ACCOUNT_INDEX",
            )
        }
    }

    @JvmSynthetic
    fun requireWalletAccountNameInput(name: String) {
        if (name.length !in 1..MAX_WALLET_ACCOUNT_NAME_CODE_UNITS) throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            "wallet account name input exceeds $MAX_WALLET_ACCOUNT_NAME_CODE_UNITS UTF-16 code units",
        )
    }
}

/** 公开 32 字节账户 ID 的内容身份；绝不持有秘密材料。 / Content identity for public 32-byte account ids; never owns secret material. */

/** 外观接口与 JVM 测试共用的纯关闭状态合同，可独立测试。 / Pure, testable close-state contract shared by the facade and JVM tests. */
internal object ClosePolicy {
    enum class Decision { DESTROY, ALREADY_DISPOSED }

    fun validate(lifecycle: CitizenSdkLifecycle): Decision = when (lifecycle) {
        CitizenSdkLifecycle.CREATED,
        CitizenSdkLifecycle.STOPPED,
        CitizenSdkLifecycle.START_FAILED -> Decision.DESTROY
        CitizenSdkLifecycle.RUNNING -> throw CitizenSdkException(
            CitizenSdkErrorCode.INVALID_STATE,
            "A running CitizenSDK must complete stop/checkpoint before close",
        )
        CitizenSdkLifecycle.STARTING,
        CitizenSdkLifecycle.IMPORTING_STATE -> throw CitizenSdkException(
            CitizenSdkErrorCode.BUSY,
            "CitizenSDK lifecycle transition is still running",
        )
        CitizenSdkLifecycle.DISPOSED -> Decision.ALREADY_DISPOSED
    }
}

private fun CitizenFinality.nativeValue(): Int = when (this) {
    CitizenFinality.BEST -> 1
    CitizenFinality.FINALIZED -> 2
}
// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.




// 以Android硬件金库和系统认证执行机密操作，管理取消和密钥代际。 / Use the Android hardware vault and system authentication for secret operations, managing cancellation and key generations.




/** 按代际限定的硬件 KEK 服务；子秘密绝不会传入此服务。 / Generation-scoped hardware KEK service. Child secrets never reach it. */
internal class Vault(
    private val context: Context,
    private val secureStore: Host,
) {
    data class Prompt(val title: String, val addAccounts: String, val authorize: String, val cancel: String)

    private val activities = ActivityRegistry()
    // 仅由主线程访问；每个 prompt 的取消与销毁观察者都拥有同一 terminal owner。 / Only accessed by the main thread; the cancellation and destruction observer of each prompt has the same terminal owner.
    private val prompts = IdentityHashMap<FragmentActivity, MutableSet<() -> Unit>>()
    private val authenticationOperations = HashMap<Long, Pair<WeakReference<FragmentActivity>, () -> Unit>>()
    private val cancelledAuthentications = HashSet<Long>()

    /** 只查询当前视图所属实际操作和 Activity，其他 prompt 不提供失焦豁免。 / Only query the actual operation and Activity to which the current view belongs, and other prompts do not provide off-focus exemption. */
    fun isAuthenticationActive(operationId: Long, activity: FragmentActivity): Boolean {
        check(android.os.Looper.myLooper() == android.os.Looper.getMainLooper())
        return authenticationOperations[operationId]?.first?.get() === activity &&
            !cancelledAuthentications.contains(operationId)
    }
    fun cancelAuthentication(operationId: Long) = dispatchAuthentication {
        cancelledAuthentications.add(operationId)
        authenticationOperations[operationId]?.second?.invoke()
    }
    fun releasePrivateKeyAuthentication(operationId: Long) = dispatchAuthentication {
        cancelledAuthentications.remove(operationId)
    }

    fun attachActivity(value: FragmentActivity) {
        activities.attach(value)
    }

    fun detachActivity(value: FragmentActivity) {
        activities.detach(value)
        dispatchAuthentication {
            prompts[value]?.toList()?.forEach { it() }
        }
    }

    /** AndroidX Fragment/Biometric 的唯一 UI 调度入口，调用者可以来自 Rust worker。 / The only UI scheduling entrance of AndroidX Fragment/Biometric, the caller can come from Rust worker. */
    internal fun dispatchAuthentication(operation: () -> Unit) {
        ContextCompat.getMainExecutor(context).execute(operation)
    }

    fun whenActivityReady(callback: () -> Unit): AutoCloseable = activities.whenResumed(callback)

    fun setReadinessListener(listener: (() -> Unit)?) = activities.setReadinessListener(listener)
    fun currentActivity(): FragmentActivity? = activities.currentResumed()

    fun availability(): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return VAULT_UNSUPPORTED
        val device = when (
            BiometricManager.from(context).canAuthenticate(
                BiometricManager.Authenticators.BIOMETRIC_STRONG,
            )
        ) {
            BiometricManager.BIOMETRIC_SUCCESS -> VAULT_AVAILABLE
            BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED -> VAULT_NO_STRONG_AUTH
            BiometricManager.BIOMETRIC_ERROR_NO_HARDWARE,
            BiometricManager.BIOMETRIC_ERROR_UNSUPPORTED -> VAULT_UNSUPPORTED
            else -> VAULT_UNAVAILABLE
        }
        // 设备支持能力与当前宿主就绪状态是不同事实。现有可用性合同只有一个枚举，因此设备即使具备能力，若没有处于 RESUMED 状态的 FragmentActivity，也保守报告需要认证，绝不报告已就绪。
        // Device support and current host readiness are separate facts. The
        // existing availability contract has one enum, so an otherwise capable
        // device with no RESUMED FragmentActivity is conservatively exposed as
        // authentication-required, never ready.
        return if (device == VAULT_AVAILABLE && activities.currentResumed() == null) {
            VAULT_NO_STRONG_AUTH
        } else {
            device
        }
    }

    @Synchronized
    fun ensureWalletKek(
        walletIndex: Int,
        generation: ByteArray,
        provisioningOperationId: ByteArray,
    ) {
        secureStore.withVaultLock {
            ensureWalletKekLocked(walletIndex, generation, provisioningOperationId)
        }
    }

    private fun ensureWalletKekLocked(
        walletIndex: Int,
        generation: ByteArray,
        provisioningOperationId: ByteArray,
    ) {
        require(walletIndex == 0) { "only wallet index 0 is supported" }
        if (!secureStore.ensureGeneration(walletIndex, generation, provisioningOperationId)) {
            throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet generation is retired")
        }
        val alias = RecordKey.hardwareAlias(walletIndex, generation, secureStore.keyNamespace)
        val keyStore = keyStore()
        if (!keyStore.containsAlias(alias)) generateHardwareKey(alias)
        requireHardwareKey(alias)
    }


    /** 只枚举系统别名，不解锁、不触发弹窗；未知SDK别名和读取错误一律失败。 / Only enumerate the system alias, do not unlock, do not trigger the pop-up window; unknown SDK alias and reading errors will fail. */
    @Synchronized
    fun hasAnyWalletKey(walletIndex: Int): Boolean = secureStore.withVaultLock {
        val known = HashMap<String, Int>()
        for ((index, generation) in secureStore.vaultGenerations()) {
            val alias = RecordKey.hardwareAlias(index, generation, secureStore.keyNamespace)
            if (known.put(alias, index) != null) throw VaultFailure(CitizenSdkErrorCode.INTEGRITY, "金库别名重复")
        }
        val aliases = keyStore().aliases()
        val names = ArrayList<String>()
        var count = 0
        while (aliases.hasMoreElements()) {
            if (++count > 65536) throw VaultFailure(CitizenSdkErrorCode.INTEGRITY, "金库别名枚举超限")
            val alias = aliases.nextElement()
            if (alias.startsWith(RecordKey.prefix(secureStore.keyNamespace))) names.add(alias)
        }
        walletKeyPresent(walletIndex, known, names)
    }

    /** 生产归属判断的有限输入接缝，不把存在或错误转换成热/冷签名结论。 / The limited input seam of production attribution judgment does not convert the existence or error into a hot/cold signature conclusion. */
    internal fun walletKeyPresent(walletIndex: Int, known: Map<String, Int>, names: List<String>): Boolean {
        if (names.size > 65536) throw VaultFailure(CitizenSdkErrorCode.INTEGRITY, "金库别名枚举超限")
        for (alias in names) {
            if (!alias.startsWith(RecordKey.prefix(secureStore.keyNamespace))) continue
            val index = known[alias] ?: throw VaultFailure(CitizenSdkErrorCode.INTEGRITY, "存在无法归属的SDK物理钥")
            if (index == walletIndex) return true
        }
        return false
    }

    @Synchronized
    fun hasWalletKek(walletIndex: Int, generation: ByteArray): Boolean {
        return secureStore.withVaultLock {
            if (!secureStore.isGenerationActive(walletIndex, generation)) return@withVaultLock false
            val alias = RecordKey.hardwareAlias(walletIndex, generation, secureStore.keyNamespace)
            val keyStore = keyStore()
            if (!keyStore.containsAlias(alias)) return@withVaultLock false
            requireHardwareKey(alias)
            true
        }
    }

    /** 读取确切的Rust拥有的32字节直接视图；它永远不会创建明文数组。 / Reads the exact Rust-owned 32-byte direct view; it never creates a plaintext array. */
    @Synchronized
    fun wrapDek(
        walletIndex: Int,
        generation: ByteArray,
        provisioningOperationId: ByteArray,
        plaintextDek: ByteBuffer,
    ): ByteArray {
        require(plaintextDek.isDirect && plaintextDek.remaining() == DEK_BYTES) {
            "DEK must be an exact direct 32-byte Rust view"
        }
        return secureStore.withVaultLock {
            // 追加复用原活动钥；封装不能创建密钥、改写创建所有者或复活退休代际。 / Add and reuse the original active key; encapsulation cannot create the key, rewrite the creation owner or revive the retirement generation.
            require(walletIndex == 0 && generation.size == 16 && provisioningOperationId.size == 16) {
                "wallet KEK identity is malformed"
            }
            if (!secureStore.isGenerationActive(walletIndex, generation)) {
                throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet generation is not active")
            }
            val alias = RecordKey.hardwareAlias(walletIndex, generation, secureStore.keyNamespace)
            requireHardwareKey(alias)
            val publicKey = keyStore().getCertificate(alias)?.publicKey
                ?: throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK is unavailable")
            // 重建不受 AndroidKeyStore 限制的公钥；只有私钥解封路径需要硬件及生物认证授权。
            // Rebuild the public key without AndroidKeyStore restrictions. Only the
            // private unwrap path requires hardware and biometric authorization.
            val unrestricted = KeyFactory.getInstance(publicKey.algorithm)
                .generatePublic(X509EncodedKeySpec(publicKey.encoded))
            val cipher = Cipher.getInstance(RSA_TRANSFORM).apply {
                init(Cipher.ENCRYPT_MODE, unrestricted, oaepSpec())
            }
            val output = ByteArray(cipher.getOutputSize(DEK_BYTES))
            val written = cipher.doFinal(plaintextDek.asReadOnlyBuffer(), ByteBuffer.wrap(output))
            check(written == output.size) { "wrapped DEK length is not canonical" }
            output
        }
    }

    /** 整批追加独立生物认证；不取得原账户私钥，不缓存成功，也不触碰密钥封装格式。 / The whole batch of additional independent biological authentication; do not obtain the original account private key, do not cache successfully, and do not touch the key encapsulation format. */
    fun authorizeAddAccounts(hostOperationId: Long, walletIndex: Int, generation: ByteArray,
        provisioningOperationId: ByteArray, completion: (Int) -> Unit) {
        require(hostOperationId != 0L && generation.size == 16 && provisioningOperationId.size == 16 &&
            provisioningOperationId.any { it != 0.toByte() }) { "追加认证身份无效" }
        if (!hasWalletKek(walletIndex, generation)) throw VaultFailure(
            CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK is unavailable")
        val host = activities.currentResumed() ?: throw VaultFailure(
            CitizenSdkErrorCode.AUTHENTICATION_REQUIRED, "no foreground wallet activity")
        dispatchAuthentication {
            var prompt: BiometricPrompt? = null
            var observer: DefaultLifecycleObserver? = null
            var cancel: (() -> Unit)? = null
            var finished = false
            // 全部状态只在主线程访问；迟到或重复系统回调不能再次完成，也不能覆盖取消。 / All statuses can only be accessed by the main thread; late or repeated system callbacks cannot be completed again, nor can the cancellation be overwritten.
            fun finish(code: CitizenSdkErrorCode) {
                if (finished) return
                finished = true
                observer?.let { host.lifecycle.removeObserver(it) }
                cancel?.let { prompts[host]?.remove(it) }
                if (prompts[host]?.isEmpty() == true) prompts.remove(host)
                authenticationOperations.remove(hostOperationId)
                completion(code.value)
            }
            try {
                if (host.isDestroyed || host.isFinishing || activities.currentResumed() !== host ||
                    !host.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) || host.supportFragmentManager.isStateSaved) {
                    finish(CitizenSdkErrorCode.AUTHENTICATION_CANCELLED)
                    return@dispatchAuthentication
                }
                prompt = BiometricPrompt(host, ContextCompat.getMainExecutor(host), object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        finish(mapAuthenticationError(errorCode))
                    }
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        if (finished) return
                        try {
                            finish(if (hasWalletKek(walletIndex, generation)) CitizenSdkErrorCode.OK
                                else CitizenSdkErrorCode.KEY_INVALIDATED)
                        } catch (_: Throwable) { finish(CitizenSdkErrorCode.KEY_INVALIDATED) }
                    }
                })
                cancel = { finish(CitizenSdkErrorCode.AUTHENTICATION_CANCELLED); prompt?.cancelAuthentication() }
                observer = object : DefaultLifecycleObserver {
                    override fun onDestroy(owner: LifecycleOwner) { cancel?.invoke() }
                }
                prompts.getOrPut(host) { LinkedHashSet() }.add(cancel!!)
                authenticationOperations[hostOperationId] = WeakReference(host) to cancel!!
                host.lifecycle.addObserver(observer!!)
                val text = secureStore.walletPrompt
                prompt!!.authenticate(BiometricPrompt.PromptInfo.Builder().setTitle(text.title)
                    .setSubtitle(text.addAccounts)
                    .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
                    .setNegativeButtonText(text.cancel).build())
            } catch (_: Throwable) {
                finish(CitizenSdkErrorCode.INTERNAL)
                prompt?.cancelAuthentication()
            }
        }
    }

    /** 异步完成认证后直接写入 Rust 内存；cipher 停止访问该视图后才调用完成回调。
     * Authenticates asynchronously, then writes directly into Rust memory.
     * Completion is invoked after the cipher has stopped accessing the view.
     */
    fun unwrapDek(
        hostOperationId: Long,
        privateKeyView: Boolean,
        boundActivity: FragmentActivity?,
        walletIndex: Int,
        generation: ByteArray,
        wrappedDek: ByteArray,
        plaintextDekOut: ByteBuffer,
        completion: (Int) -> Unit,
    ) {
        require(plaintextDekOut.isDirect && plaintextDekOut.remaining() == DEK_BYTES) {
            "DEK output must be an exact direct 32-byte Rust view"
        }
        try {
            txTrace("android_vault_enter") { "host_operation_id=$hostOperationId" }
            if (!txMeasure("android_vault_kek_check", { "host_operation_id=$hostOperationId" }) {
                hasWalletKek(walletIndex, generation)
            }) {
                throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK is unavailable")
            }
            val host = (if (privateKeyView) boundActivity else activities.currentResumed())
                ?: throw VaultFailure(CitizenSdkErrorCode.AUTHENTICATION_REQUIRED, "no foreground wallet activity")
            val alias = RecordKey.hardwareAlias(walletIndex, generation, secureStore.keyNamespace)
            val privateKey = txMeasure("android_vault_key_lookup", { "host_operation_id=$hostOperationId" }) {
                keyStore().getKey(alias, null) as? PrivateKey
                    ?: throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK is unavailable")
            }
            val cipher = try {
                txMeasure("android_vault_cipher_init", { "host_operation_id=$hostOperationId" }) {
                    Cipher.getInstance(RSA_TRANSFORM).apply {
                        init(Cipher.DECRYPT_MODE, privateKey, oaepSpec())
                    }
                }
            } catch (error: KeyPermanentlyInvalidatedException) {
                throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK was invalidated", error)
            }

            // Rust worker 只准备密码学对象；Fragment、prompt 创建/启动/取消全部回主线程。 / Rust worker only prepares cryptographic objects; Fragment and prompt create/start/cancel all back to the main thread.
            txTrace("android_biometric_enqueue") { "host_operation_id=$hostOperationId" }
            dispatchAuthentication {
                txTrace("android_biometric_dequeue") { "host_operation_id=$hostOperationId" }
                var prompt: BiometricPrompt? = null
                var observer: DefaultLifecycleObserver? = null
                var cancel: (() -> Unit)? = null
                val accepted = VaultOperation(plaintextDekOut, wrappedDek) { code ->
                    observer?.let { host.lifecycle.removeObserver(it) }
                    cancel?.let { prompts[host]?.remove(it) }
                    if (prompts[host]?.isEmpty() == true) prompts.remove(host)
                    authenticationOperations.remove(hostOperationId)
                    txTrace("android_vault_complete") { "host_operation_id=$hostOperationId code=$code" }
                    completion(code)
                }
                try {
                    if (host.isDestroyed || host.isFinishing || !host.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                        accepted.finish { CitizenSdkErrorCode.AUTHENTICATION_CANCELLED }
                        return@dispatchAuthentication
                    }
                    if (privateKeyView && cancelledAuthentications.contains(hostOperationId)) {
                        accepted.finish { CitizenSdkErrorCode.AUTHENTICATION_CANCELLED }
                        return@dispatchAuthentication
                    }
                    // 排队期间宿主可能已销毁、暂停或被替换，不能沿用 worker 的就绪快照。 / During the queue, the host may have been destroyed, suspended or replaced, and the ready snapshot of the worker cannot be followed.
                    if (activities.currentResumed() !== host || host.supportFragmentManager.isStateSaved) {
                        accepted.finish { CitizenSdkErrorCode.AUTHENTICATION_REQUIRED }
                        return@dispatchAuthentication
                    }
                    val callback = object : BiometricPrompt.AuthenticationCallback() {
                        override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                            txTrace("android_biometric_callback") { "host_operation_id=$hostOperationId result=failed code=$errorCode" }
                            accepted.finish { mapAuthenticationError(errorCode) }
                        }

                        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                            txTrace("android_biometric_callback") { "host_operation_id=$hostOperationId result=success" }
                            accepted.finish {
                                try {
                                    val authenticated = result.cryptoObject?.cipher
                                        ?: throw VaultFailure(CitizenSdkErrorCode.INTEGRITY, "biometric cipher is missing")
                                    val written = txMeasure("android_vault_decrypt", { "host_operation_id=$hostOperationId" }) {
                                        authenticated.doFinal(ByteBuffer.wrap(wrappedDek), plaintextDekOut.duplicate())
                                    }
                                    if (written == DEK_BYTES) CitizenSdkErrorCode.OK else CitizenSdkErrorCode.INTEGRITY
                                } catch (_: KeyPermanentlyInvalidatedException) {
                                    CitizenSdkErrorCode.KEY_INVALIDATED
                                } catch (_: Throwable) { CitizenSdkErrorCode.INTEGRITY }
                            }
                        }
                    }
                    prompt = BiometricPrompt(host, ContextCompat.getMainExecutor(host), callback)
                    cancel = {
                        // 私钥查看只请求系统取消，必须等真实认证回调归还借用，不能提前伪造排空。 / Private-key reveal requests only system cancellation; wait for the actual authentication callback to return its borrow instead of reporting draining prematurely.
                        if (!privateKeyView) accepted.finish { CitizenSdkErrorCode.AUTHENTICATION_CANCELLED }
                        prompt?.cancelAuthentication()
                    }
                    observer = object : DefaultLifecycleObserver {
                        override fun onDestroy(owner: LifecycleOwner) { cancel?.invoke() }
                    }
                    prompts.getOrPut(host) { LinkedHashSet() }.add(cancel!!)
                    authenticationOperations[hostOperationId] = WeakReference(host) to cancel!!
                    host.lifecycle.addObserver(observer!!)
                    val text = secureStore.walletPrompt
                    val promptInfo = BiometricPrompt.PromptInfo.Builder()
                        .setTitle(text.title)
                        .setSubtitle(text.authorize)
                        .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
                        .setNegativeButtonText(text.cancel)
                        .build()
                    txMeasure("android_biometric_authenticate", { "host_operation_id=$hostOperationId" }) {
                        prompt!!.authenticate(promptInfo, BiometricPrompt.CryptoObject(cipher))
                    }
                } catch (_: Throwable) {
                    accepted.finish { CitizenSdkErrorCode.INTERNAL }
                    prompt?.cancelAuthentication()
                }
            }
        } catch (error: Throwable) {
            clearDirect(plaintextDekOut)
            wrappedDek.fill(0)
            throw error
        }
    }

    @Synchronized
    fun retireWalletKek(
        walletIndex: Int,
        generation: ByteArray,
        cleanupOperationId: ByteArray,
    ) {
        // 永久墓碑是提交点，物理删除随后进行，因此崩溃或迟到的 ensure 也不能使此密钥复活。
        // The permanent tombstone is the commit point. Physical deletion comes
        // afterward, so a crash or late ensure cannot resurrect this key.
        secureStore.withVaultLock {
            secureStore.retireGeneration(walletIndex, generation, cleanupOperationId)
            val alias = RecordKey.hardwareAlias(walletIndex, generation, secureStore.keyNamespace)
            val keyStore = keyStore()
            if (keyStore.containsAlias(alias)) keyStore.deleteEntry(alias)
            check(!keyStore.containsAlias(alias)) { "retired wallet KEK still exists" }
        }
    }

    private fun generateHardwareKey(alias: String) {
        if (availability() != VAULT_AVAILABLE) {
            throw VaultFailure(CitizenSdkErrorCode.AUTHENTICATION_REQUIRED, "strong biometric is unavailable")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            try {
                generateKey(alias, strongBox = true)
                return
            } catch (_: StrongBoxUnavailableException) {
                // 唯一允许的回退目标是硬件 TEE。 / A hardware TEE is the only allowed fallback.
            }
        }
        generateKey(alias, strongBox = false)
    }

    private fun generateKey(alias: String, strongBox: Boolean) {
        val builder = KeyGenParameterSpec.Builder(
            alias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_RSA_OAEP)
            .setKeySize(2048)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            builder.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        } else {
            @Suppress("DEPRECATION")
            builder.setUserAuthenticationValidityDurationSeconds(-1)
        }
        if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) builder.setIsStrongBoxBacked(true)
        KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, KEYSTORE).apply {
            initialize(builder.build())
            generateKeyPair()
        }
    }

    private fun requireHardwareKey(alias: String) {
        val keyStore = keyStore()
        val privateKey = keyStore.getKey(alias, null) as? PrivateKey
            ?: throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK is unavailable")
        val info = KeyFactory.getInstance(privateKey.algorithm, KEYSTORE)
            .getKeySpec(privateKey, KeyInfo::class.java)
        val hardware = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            info.securityLevel == KeyProperties.SECURITY_LEVEL_STRONGBOX ||
                info.securityLevel == KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT
        } else {
            @Suppress("DEPRECATION")
            info.isInsideSecureHardware
        }
        val perUseStrong = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            info.userAuthenticationValidityDurationSeconds == 0 &&
                info.userAuthenticationType == KeyProperties.AUTH_BIOMETRIC_STRONG
        } else {
            @Suppress("DEPRECATION")
            info.userAuthenticationValidityDurationSeconds == -1
        }
        if (!hardware || !info.isUserAuthenticationRequired ||
            !info.isUserAuthenticationRequirementEnforcedBySecureHardware || !perUseStrong
        ) {
            // 查询/校验不能删除已存在的密钥；失败只报告设备事实。 / Query/check cannot delete existing keys; failure only reports device facts.
            // 物理删除仅允许走带持久退休记录的retireWalletKek路径。 / Physical deletion only allows the retireWalletKek path with persistent retirement records.
            throw VaultFailure(CitizenSdkErrorCode.UNAVAILABLE, "wallet KEK is not hardware enforced")
        }
    }

    private fun mapAuthenticationError(code: Int): CitizenSdkErrorCode = when (code) {
        BiometricPrompt.ERROR_USER_CANCELED,
        BiometricPrompt.ERROR_NEGATIVE_BUTTON,
        BiometricPrompt.ERROR_CANCELED -> CitizenSdkErrorCode.AUTHENTICATION_CANCELLED
        BiometricPrompt.ERROR_NO_BIOMETRICS,
        BiometricPrompt.ERROR_NO_DEVICE_CREDENTIAL -> CitizenSdkErrorCode.AUTHENTICATION_REQUIRED
        BiometricPrompt.ERROR_HW_NOT_PRESENT,
        BiometricPrompt.ERROR_HW_UNAVAILABLE -> CitizenSdkErrorCode.UNAVAILABLE
        else -> CitizenSdkErrorCode.AUTHENTICATION_REQUIRED
    }

    private fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    private fun clearDirect(buffer: ByteBuffer) {
        val destination = buffer.duplicate()
        while (destination.hasRemaining()) destination.put(0)
    }

    private fun oaepSpec() = OAEPParameterSpec(
        "SHA-256",
        "MGF1",
        MGF1ParameterSpec.SHA1,
        PSource.PSpecified.DEFAULT,
    )

    internal class VaultFailure(
        val code: CitizenSdkErrorCode,
        message: String,
        cause: Throwable? = null,
    ) : RuntimeException(message, cause)

    companion object {
        private const val KEYSTORE = "AndroidKeyStore"
        private const val RSA_TRANSFORM = "RSA/ECB/OAEPPadding"
        private const val DEK_BYTES = 32
        const val VAULT_AVAILABLE = 1
        const val VAULT_NO_STRONG_AUTH = 2
        const val VAULT_UNSUPPORTED = 3
        const val VAULT_UNAVAILABLE = 4
    }
}

/** 先独占 terminal 权再碰 buffer；完成后所有迟到/重复回调均不得读写借用地址。 / First monopolize the terminal right and then touch the buffer; after completion, all late/repeated callbacks are not allowed to read or write borrowed addresses. */
internal class VaultOperation(
    private val output: ByteBuffer,
    private val wrapped: ByteArray,
    private val completion: (Int) -> Unit,
) {
    private val gate = Any()
    private var finished = false

    fun finish(operation: () -> CitizenSdkErrorCode) {
        val code = synchronized(gate) {
            if (finished) return
            finished = true
            val result = try { operation() } catch (_: Throwable) { CitizenSdkErrorCode.INTERNAL }
            if (result != CitizenSdkErrorCode.OK) {
                val bytes = output.duplicate()
                while (bytes.hasRemaining()) bytes.put(0)
            }
            wrapped.fill(0)
            result
        }
        completion(code.value)
    }
}

/** 由代次拥有的 Activity 栈。安全钱包流程会暂时成为最新宿主，移除该代次后露出仍存活的父宿主；过期生命周期回调绝不能移除更新代次。只有某个已附着宿主恢复到 RESUMED 后才交付延后的流程结果，使紧接着的签名或转账能够安全启动 BIOMETRIC_STRONG。
 * Generation-owned Activity stack.
 *
 * A secure wallet flow temporarily becomes the newest host. Removing that
 * generation exposes the still-live parent host; a stale lifecycle callback
 * can never remove a newer generation. Deferred flow results are released
 * only after some attached host is RESUMED, so an immediate sign/transfer can
 * safely launch BIOMETRIC_STRONG.
 */
internal class ActivityRegistry {
    private data class Entry(
        val generation: Long,
        val activity: FragmentActivity,
        val observer: DefaultLifecycleObserver,
    )

    private val gate = Any()
    private val nextGeneration = AtomicLong(1)
    private val nextWaiter = AtomicLong(1)
    private val entries = IdentityHashMap<FragmentActivity, Entry>()
    private val order = ArrayList<Entry>()
    private val waiters = LinkedHashMap<Long, () -> Unit>()
    private var readinessListener: (() -> Unit)? = null
    private var lastReady = false

    fun attach(activity: FragmentActivity) {
        val generation = nextGeneration.getAndIncrement().also { check(it > 0) }
        lateinit var observer: DefaultLifecycleObserver
        observer = object : DefaultLifecycleObserver {
            override fun onResume(owner: LifecycleOwner) = dispatchIfReady()
            override fun onPause(owner: LifecycleOwner) = dispatchIfReady()
            override fun onDestroy(owner: LifecycleOwner) = detach(activity, generation)
        }
        val old = synchronized(gate) {
            entries.remove(activity)?.also(order::remove).also {
                val entry = Entry(generation, activity, observer)
                entries[activity] = entry
                order += entry
            }
        }
        old?.activity?.lifecycle?.removeObserver(old.observer)
        activity.lifecycle.addObserver(observer)
        dispatchIfReady()
    }

    fun detach(activity: FragmentActivity) {
        val generation = synchronized(gate) { entries[activity]?.generation } ?: return
        detach(activity, generation)
    }

    fun currentResumed(): FragmentActivity? = synchronized(gate) { currentResumedLocked() }

    fun setReadinessListener(listener: (() -> Unit)?) {
        synchronized(gate) {
            readinessListener = listener
            lastReady = currentResumedLocked() != null
        }
    }

    fun whenResumed(callback: () -> Unit): AutoCloseable {
        val waiterId = nextWaiter.getAndIncrement().also { check(it > 0) }
        val immediate = synchronized(gate) {
            if (currentResumedLocked() != null) true else {
                waiters[waiterId] = callback
                false
            }
        }
        if (immediate) callback()
        return AutoCloseable { synchronized(gate) { waiters.remove(waiterId) } }
    }

    private fun detach(activity: FragmentActivity, generation: Long) {
        val removed = synchronized(gate) {
            val entry = entries[activity]
            if (entry == null || entry.generation != generation) null else {
                entries.remove(activity)
                order.remove(entry)
                entry
            }
        }
        removed?.activity?.lifecycle?.removeObserver(removed.observer)
        dispatchIfReady()
    }

    private fun dispatchIfReady() {
        var readinessCallback: (() -> Unit)? = null
        val callbacks = synchronized(gate) {
            val ready = currentResumedLocked() != null
            if (ready != lastReady) {
                lastReady = ready
                readinessCallback = readinessListener
            }
            if (!ready || waiters.isEmpty()) emptyList() else {
                waiters.values.toList().also { waiters.clear() }
            }
        }
        runCatching { readinessCallback?.invoke() }
        callbacks.forEach { callback -> runCatching(callback) }
    }

    private fun currentResumedLocked(): FragmentActivity? = order.asReversed()
        .asSequence()
        .map(Entry::activity)
        .firstOrNull { activity ->
            !activity.isDestroyed && !activity.isFinishing &&
                activity.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
        }
}

// 按SDK记录身份和代际构造硬件金库别名。 / Construct hardware-vault aliases from the SDK record identity and generation.



/** 系统Keystore别名；数据库记录键仅由Rust生成。 / System Keystore alias; the database record key is only generated by Rust. */
internal object RecordKey {
    fun prefix(namespace: String): String = if (namespace.isEmpty()) "citizensdk_wallet_" else "citizensdk_" + namespace + "_wallet_"

    fun hardwareAlias(walletIndex: Int, generation: ByteArray, namespace: String): String {
        val identity = "v1:$walletIndex:${generation.requireExact(16).hex()}".toByteArray(Charsets.US_ASCII)
        val digest = MessageDigest.getInstance("SHA-256").digest(identity)
        return prefix(namespace) + digest.hex()
    }

    private fun ByteArray.requireExact(size: Int): ByteArray {
        require(this.size == size) { "record identity has invalid length" }
        return this
    }

    private fun ByteArray.hex(): String = joinToString("") { "%02x".format(it.toInt() and 0xff) }
}
