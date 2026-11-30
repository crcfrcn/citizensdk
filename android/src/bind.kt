// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.

@file:kotlin.jvm.JvmSynthetic

package org.citizen.sdk.internal

import android.content.Context
import java.nio.ByteBuffer
import java.nio.CharBuffer
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.util.concurrent.CompletableFuture
import java.util.concurrent.atomic.AtomicBoolean
import org.citizen.sdk.*
import org.citizen.sdk.CitizenSdkErrorCode
import org.citizen.sdk.CitizenSdkException
import org.citizen.sdk.InputLimits
import org.citizen.sdk.CitizenSdkOperation

// 声明并协调JNI绑定调用，保持原生方法签名和回调生命周期。 / Declare and coordinate JNI binding calls, maintain native method signatures and callback lifecycle.

/** 唯一JNI声明；业务直接由CitizenSdk调用Core，不携带业务转发方法。 / The only JNI declaration; the business is directly called by CitizenSdk to Core, and does not carry the business forwarding method. */
internal object Bindings {

        init { System.loadLibrary("citizensdk_jni") }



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

    @JvmStatic external fun nativeDetachFfi(bridge: Long)
    @JvmStatic external fun nativeCoreHandle(bridge: Long): Long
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
    @JvmStatic external fun nativeAcceptRequestSequence(bridge: Long, sequence: Long)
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
