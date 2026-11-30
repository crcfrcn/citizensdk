// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.

package org.citizen.sdk

import java.nio.ByteBuffer
import java.nio.CharBuffer
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.util.concurrent.CompletableFuture
import java.util.concurrent.atomic.AtomicBoolean
import org.citizen.sdk.CitizenSdk

// 表示可关联和取消的异步SDK操作及其真实完成结果。 / Indicates the asynchronous SDK operation that can be associated and canceled and its real completion result.



/** 公共关联身份加上完成接受的立面呼叫。 十进制`operationId`是在JNI入场前分配的，并且永远不会等于 或显示 Core 请求 ID。 它允许Flutter或Java寄存器相关性 在发送早期本地回调之前。
 * Public correlation identity plus completion for an accepted facade call.
 *
 * The decimal `operationId` is allocated before JNI admission and never equals
 * or reveals the Core request ID. It lets Flutter or Java register correlation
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

    /** Flutter显式备份显示通道使用独立字节副本；发送完必须清零该副本。 / Flutter explicit backup shows that the channel uses an independent byte copy; the copy must be cleared after sending. */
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
