// 管理Android Flutter实例、受控资源和订阅，收敛关闭及安全诊断。 / Manage Android Flutter instances, controlled resources and subscriptions, convergence shutdown and security diagnosis.

package org.citizen.sdk

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.fragment.app.FragmentActivity
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodChannel
import io.flutter.view.TextureRegistry
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CompletionException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import java.util.UUID
import org.citizen.sdk.internal.SensitiveBytes

/** 持有公开 Flutter 会话身份，但不暴露 Core 的所有权 ID。 / Owns public Flutter session identities without exposing Core ownership IDs. */
/** 诊断只接受闭集事实；保留最新128条，不接收异常、账户或会话标识。 / Diagnostics accept only a closed set of facts and retain the latest 128 entries; exceptions, accounts, and session identifiers are not accepted. */
internal class Diagnostics(private val emit: (String) -> Unit) {
    enum class Phase { BEGIN, ADMISSION, DECODE, COMPLETE }
    enum class Sync { UNKNOWN, SYNCING, USABLE, UNAVAILABLE }
    enum class StartStep { NONE, RESTORE, BEGIN, PUBLISH_BEGIN, PROVIDER_START, REFRESH, COMPLETE, SERVICES, PUBLISH_COMPLETE }
    private val records = java.util.ArrayDeque<List<Any?>>()
    private val last = mutableMapOf<String, List<Any?>>()
    private var journal: java.io.File? = null
    private var buildIdentity: String = "unknown"
    private val allowed = setOf("open", "start", "stop", "getSyncStatus", "getWalletState", "inspectWallets", "releaseWalletInspection", "cancelOperation")
    private val points = setOf("NONE", "ADMISSION", "LOCAL_READ", "RESULT_READY") + StartStep.entries.map { it.name }

    /** 由SDK自己的平台上下文确定私有文件；从不接受宿主交付的任意路径。 / Resolve private files from the SDK-owned platform context; never accept arbitrary paths supplied by the host. */
    @Synchronized fun attachJournal(file: java.io.File, build: String = "unknown") {
        try {
            if (file.parentFile?.canonicalFile != file.parentFile?.absoluteFile ||
                file.canonicalFile != file.absoluteFile) return
            if (build != "unknown" && !Regex("^[0-9]{1,19}:[0-9]{1,19}$").matches(build)) return
            buildIdentity = build
            val pending = records.toList()
            records.clear()
            journal = file
            readJournal(file)?.forEach { append(it) }
            pending.forEach { append(it); persist(it) }
        } catch (_: Throwable) { /* 诊断故障不影响SDK操作。 / The diagnosis of faults does not affect the operation of SDK. */ }
    }
    private fun valid(row: List<Any?>): Boolean = row.size == 6 && row[0] in allowed &&
        row[1] in Phase.entries.map { it.name } && row[2] is Int && (row[2] as Int) in 0..22 &&
        row[3] is Int && (row[3] as Int) in 0..8 && row[4] in points &&
        (row[5] is Int || row[5] is Long) && (row[5] as Number).toLong() in 0..86_400_000
    private fun readJournal(file: java.io.File): List<List<Any?>>? {
        if (!file.isFile || file.length() > 65536 || file.canonicalFile != file.absoluteFile) return null
        val lines = file.readLines(Charsets.UTF_8)
        if (lines.firstOrNull() != "CitizenSDK/1\t$buildIdentity" || lines.size > 129) return null
        return lines.drop(1).map { line ->
            val fields = line.split('\t')
            if (fields.size != 6) throw IllegalStateException("diagnostic tuple rejected")
            val row = listOf(fields[0], fields[1], fields[2].toInt(), fields[3].toInt(), fields[4], fields[5].toLong())
            if (!valid(row)) throw IllegalStateException("diagnostic tuple rejected")
            row
        }

    }
    // Dart操作也输出同一闭集诊断；正式包可直接通过logcat定位启动阶段，不输出参数、标识或异常正文。
    // Dart operations emit the same closed facts for release logcat inspection, without arguments, identities or exception text.
    @Synchronized fun accept(row:List<Any?>){
        val facts=row.toList()
        require(valid(facts))
        append(facts);persist(facts);emitRow(facts)
    }
    private fun emitRow(row:List<Any?>,lifecycle:CitizenSdkLifecycle?=null,sync:Sync=Sync.UNKNOWN){
        val code=CitizenSdkErrorCode.fromValue(row[2] as Int)
        val stage=CitizenSdkFailureStage.fromValue(row[3] as Int)
        try {emit("method=${row[0]} phase=${row[1]} code=${code.name} stage=${stage?.name ?: "NONE"} lifecycle=${lifecycle?.name ?: "UNKNOWN"} sync=${sync.name} point=${row[4]} elapsed_ms=${row[5]}")} catch (_:Throwable) { }
    }
    private fun append(row: List<Any?>) { records.addLast(row); while (records.size > 128) records.removeFirst() }
    @Synchronized fun snapshot(): List<List<Any?>> = synchronized(journalLock) {
        try { journal?.let(::readJournal) ?: records.toList() } catch (_: Throwable) { records.toList() }
    }
    @Synchronized fun record(method: String, phase: Phase, code: CitizenSdkErrorCode = CitizenSdkErrorCode.OK,
               stage: CitizenSdkFailureStage? = null, lifecycle: CitizenSdkLifecycle? = null,
               elapsedNanos: Long = 0, sync: Sync = Sync.UNKNOWN, startStep: StartStep = StartStep.NONE,
               point: String = "NONE") {
        if (method !in allowed || point !in points) return
        val millis = (elapsedNanos.coerceAtLeast(0) / 1_000_000).coerceAtMost(86_400_000)
        val fixedPoint = if (method == "start") startStep.name else point
        val row = listOf(method, phase.name, code.value, stage?.value ?: 0, fixedPoint, millis)
        // 连续相同健康状态去重；新的失败永不因历史容量耗尽而丢弃。 / The same health status is repeated in a row; new failures will never be discarded by the exhaustion of historical capacity.
        val key = "$method/${phase.name}"
        val signature = row.take(5) + listOf(lifecycle?.name ?: "UNKNOWN", sync.name)
        if (code == CitizenSdkErrorCode.OK && last[key] == signature) return
        last[key] = signature
        append(row)
        emitRow(row,lifecycle,sync)
        persist(row)
    }
    private fun persist(row:List<Any?>) {
        synchronized(journalLock) {
            val file = journal ?: return
            try {
                if (file.canonicalFile != file.absoluteFile) return
                val rows = ((readJournal(file) ?: emptyList()) + listOf(row)).takeLast(128)
                val text = "CitizenSDK/1\t$buildIdentity\n" + rows.joinToString("\n") { it.joinToString("\t") } + "\n"
                if (text.toByteArray(Charsets.UTF_8).size > 65536) return
                val temporary = java.io.File(file.path + ".new")
                if (temporary.canonicalFile != temporary.absoluteFile || (temporary.exists() && !temporary.isFile)) return
                java.io.FileOutputStream(temporary).use { stream -> stream.write(text.toByteArray(Charsets.UTF_8)); stream.fd.sync() }
                if (!temporary.renameTo(file)) { temporary.delete(); return }
                file.setReadable(false, false); file.setWritable(false, false)
                file.setReadable(true, true); file.setWritable(true, true)
            } catch (_: Throwable) { /* 日志故障不改变原请求结果。 / Log failure does not change the result of the original request. */ }
        }
    }
    companion object {
        private val journalLock = Any()
        fun journalName(scope: String): String? = when {
            scope.isEmpty() -> null
            scope.startsWith("citizenchain-cn-") && scope.endsWith("/legacy") -> "citizensdk-diagnostics.log"
            else -> "citizensdk-diagnostics-" + scope.replace('/', '_') + ".log"
        }
    }
}

/** 只认可Rust固定文案；异常原文、后缀、控制字符和其它方法一律映射为NONE。 / Only Rust fixed copy is recognized; abnormal original text, suffix, control characters and other methods are all mapped to NONE. */
internal fun decodeStartStep(code: CitizenSdkErrorCode, message: String?): Diagnostics.StartStep {
    if (code != CitizenSdkErrorCode.PANIC) return Diagnostics.StartStep.NONE
    val prefix = "CitizenSDK start panicked at "
    return when (message) {
        "${prefix}RESTORE" -> Diagnostics.StartStep.RESTORE
        "${prefix}BEGIN" -> Diagnostics.StartStep.BEGIN
        "${prefix}PUBLISH_BEGIN" -> Diagnostics.StartStep.PUBLISH_BEGIN
        "${prefix}PROVIDER_START" -> Diagnostics.StartStep.PROVIDER_START
        "${prefix}REFRESH" -> Diagnostics.StartStep.REFRESH
        "${prefix}COMPLETE" -> Diagnostics.StartStep.COMPLETE
        "${prefix}SERVICES" -> Diagnostics.StartStep.SERVICES
        "${prefix}PUBLISH_COMPLETE" -> Diagnostics.StartStep.PUBLISH_COMPLETE
        else -> Diagnostics.StartStep.NONE
    }
}

internal enum class CloseAction { STOP_THEN_CLOSE, CLOSE, REJECT_UNSTABLE }

internal fun closeAction(lifecycle: CitizenSdkLifecycle): CloseAction =
    when (lifecycle) {
        CitizenSdkLifecycle.RUNNING -> CloseAction.STOP_THEN_CLOSE
        CitizenSdkLifecycle.CREATED,
        CitizenSdkLifecycle.STOPPED,
        CitizenSdkLifecycle.START_FAILED,
        CitizenSdkLifecycle.DISPOSED,
        -> CloseAction.CLOSE
        CitizenSdkLifecycle.STARTING,
        CitizenSdkLifecycle.IMPORTING_STATE,
        -> CloseAction.REJECT_UNSTABLE
    }

internal fun closeLifecycle(
    lifecycle: CitizenSdkLifecycle,
    stop: () -> CompletableFuture<Void>,
    dispose: () -> Unit,
): CompletableFuture<Void> {
    val prerequisite = when (closeAction(lifecycle)) {
        CloseAction.STOP_THEN_CLOSE -> stop()
        CloseAction.CLOSE -> CompletableFuture.completedFuture(null)
        CloseAction.REJECT_UNSTABLE -> CompletableFuture<Void>().also {
            it.completeExceptionally(
                CitizenSdkException(
                    CitizenSdkErrorCode.INVALID_STATE,
                    "CitizenSDK lifecycle did not settle before supervised close",
                ),
            )
        }
    }
    // 只有在停止持续后，正在运行的实例才会到达处置 检查站。 失败的停止使实例拥有并可重试。
    // A running instance reaches dispose only after stop has persisted its
    // checkpoint. A failed stop leaves the instance owned and retryable.
    return prerequisite.thenRun { dispose() }
}

private const val CITIZEN_SDK_OPEN_INVALID_STATE =
    "CitizenSDK operation is invalid in the current state"

/** Open没有业务输入；只允许单行有界宿主不变量穿过Flutter边界，其他内容仍使用通用文案。 / Open has no business input; only single-line bounded host invariants are allowed to cross the Flutter boundary, and other contents still use general copywriting. */
internal fun openInvalidState(message: String?): String {
    val value = message ?: return CITIZEN_SDK_OPEN_INVALID_STATE
    if (value.toByteArray(Charsets.UTF_8).size !in 1..512 ||
        value.any { it.code < 0x20 || it.code == 0x7f }
    ) return CITIZEN_SDK_OPEN_INVALID_STATE
    return value
}

/** Open宿主错误同样没有业务输入；只暴露受限类型名与单行消息。 / Open host errors also have no business input; only restricted type names and single-line messages are exposed. */
internal fun openHostFailure(error: Throwable): String {
    val type = error.javaClass.simpleName.takeIf { it.matches(Regex("[A-Za-z][A-Za-z0-9]{0,127}")) }
        ?: return "CitizenSDK host failure"
    val message = openInvalidState(error.message)
    return "$type: $message"
}

internal fun interface RetryScheduler {
    fun schedule(delayMillis: Long, task: () -> Unit)
}

/** 流程拥有的强大注册表，用于分离清理，必须在插件GC中幸存下来。 / Process-owned strong registry for detach cleanup that must survive plugin GC. */
internal class OrphanSupervisor<T : Any>(
    private val scheduler: RetryScheduler,
    private val close: (T) -> CompletableFuture<Void>,
) {
    private class State(var failures: Int = 0)
    private val entries = ConcurrentHashMap<T, State>()

    fun supervise(value: T) {
        val state = State()
        if (entries.putIfAbsent(value, state) == null) attempt(value, state)
    }

    private fun attempt(value: T, state: State) {
        val future = try {
            close(value)
        } catch (error: Throwable) {
            CompletableFuture<Void>().also { it.completeExceptionally(error) }
        }
        future.whenComplete { _, error ->
            if (error == null) {
                entries.remove(value, state)
                return@whenComplete
            }
            // 无限期重试，但保持计数器本身的边界，所以 永久不可用的提供商不能溢出。
            // Retry indefinitely, but keep the counter itself bounded so a
            // permanently unavailable provider cannot overflow it.
            if (state.failures < 128) state.failures++
            val delay = retryDelayMillis(state.failures)
            scheduler.schedule(delay) {
                if (entries[value] === state) attempt(value, state)
            }
        }
    }

    internal fun sizeForTest(): Int = entries.size
    internal fun failuresForTest(value: T): Int? = entries[value]?.failures

    companion object {
        internal fun retryDelayMillis(failures: Int): Long {
            val shift = (failures - 1).coerceIn(0, 7)
            return (250L shl shift).coerceAtMost(30_000L)
        }
    }
}

internal object ProcessOrphans : RetryScheduler {
    private val executor = Executors.newSingleThreadScheduledExecutor { runnable ->
        Thread(runnable, "citizensdk-flutter-detach").apply { isDaemon = true }
    }
    private val supervisor = OrphanSupervisor<Sessions>(
        RetryScheduler { delay, task ->
            executor.schedule({ task() }, delay, TimeUnit.MILLISECONDS)
        },
        Sessions::closeAll,
    )

    fun supervise(sessions: Sessions) = supervisor.supervise(sessions)

    override fun schedule(delayMillis: Long, task: () -> Unit) {
        executor.schedule({ task() }, delayMillis, TimeUnit.MILLISECONDS)
    }
}

private data class ClosePlan(
    val owner: Boolean,
    val outstanding: List<CompletableFuture<*>>,
    val completion: CompletableFuture<Void>,
)

internal fun settleWithin(
    outstanding: List<CompletableFuture<*>>,
    timeoutMillis: Long,
    scheduler: RetryScheduler,
): CompletableFuture<Void> {
    require(timeoutMillis > 0)
    if (outstanding.isEmpty()) return CompletableFuture.completedFuture(null)
    val settlement = CompletableFuture<Void>()
    CompletableFuture.allOf(*outstanding.toTypedArray()).whenComplete { _, _ ->
        settlement.complete(null)
    }
    if (!settlement.isDone) {
        scheduler.schedule(timeoutMillis) {
            settlement.completeExceptionally(
                CitizenSdkException(
                    CitizenSdkErrorCode.TIMEOUT,
                    "CitizenSDK accepted work did not settle before supervised close",
                ),
            )
        }
    }
    return settlement
}

internal class SubscriptionGate<T : Any> {
    data class Token<T : Any>(val generation: Long, val value: T)

    private var generation = 0L
    private var current: Token<T>? = null

    @Synchronized
    fun open(value: T): Token<T>? {
        if (current != null || generation == Long.MAX_VALUE) return null
        val token = Token(++generation, value)
        current = token
        return token
    }

    @Synchronized
    fun close() {
        current = null
        if (generation != Long.MAX_VALUE) generation++
    }

    @Synchronized
    fun current(): Token<T>? = current

    @Synchronized
    fun owns(token: Token<T>): Boolean =
        current?.generation == token.generation && current?.value === token.value
}

internal class Sessions(context: Context, private val textures: TextureRegistry? = null) : EventChannel.StreamHandler {

    private inner class Session(val sdk: CitizenSdk, val diagnostics: Diagnostics) {
        val nextEvent = AtomicLong(1)
        private val stateLock = Any()
        private val inFlight = linkedSetOf<CompletableFuture<*>>()
        val privateKeys = ConcurrentHashMap<String, CitizenSdkPrivateKey>()
        val diagnosticStarted = ConcurrentHashMap<Long, Long>()
        val captures = ConcurrentHashMap<String, CitizenSdkQrCapture>()
        private var closing = false
        private var closeCompletion: CompletableFuture<Void>? = null

        fun acceptRequestSequence(sequence: Long) = synchronized(stateLock) {
            if (closing) throw CitizenSdkException(CitizenSdkErrorCode.INVALID_STATE, "CitizenSDK session is closing")
            sdk.acceptRequestSequence(sequence)
        }

        fun dispatchAccepted(action: () -> Unit): Boolean = synchronized(stateLock) {
            if (closing) return false
            // 接纳已在参数解码前由Core执行；本锁仅防detach穿过原生调用及在途登记。 / Accepting has been executed by Core before parameter decoding; this lock only prevents detach from passing through native calls and in-tray registration.
            action()
            true
        }

        fun track(future: CompletableFuture<*>) {
            synchronized(stateLock) { inFlight.add(future) }
            future.whenComplete { _, _ -> synchronized(stateLock) { inFlight.remove(future) } }
        }

        fun <T : AutoCloseable> adopt(map: ConcurrentHashMap<String, T>, resource: T): String = synchronized(stateLock) {
            if (closing) {
                resource.close()
                throw CitizenSdkException(CitizenSdkErrorCode.CANCELLED, "session is closing")
            }
            UUID.randomUUID().toString().also { map[it] = resource }
        }
        fun adoptPrivate(resource: CitizenSdkPrivateKey): CompletableFuture<String> = synchronized(stateLock) {
            if (closing) resource.close().thenApply<String> {
                throw CitizenSdkException(CitizenSdkErrorCode.CANCELLED, "session is closing")
            }
            else CompletableFuture.completedFuture(UUID.randomUUID().toString().also { id ->
                privateKeys[id] = resource
                resource.closed.whenComplete { _, _ -> emit(this, "privateKeyClosed", listOf(id)) }
            })
        }

        fun adoptCapture(id: String, resource: CitizenSdkQrCapture): CompletableFuture<CitizenSdkQrCapture> = synchronized(stateLock) {
            if (closing) resource.close().thenApply { throw CitizenSdkException(CitizenSdkErrorCode.CANCELLED, "session is closing") }
            else CompletableFuture.completedFuture(resource.also { captures[id] = it })
        }

        fun beginClose(): ClosePlan = synchronized(stateLock) {
            closeCompletion?.let { return ClosePlan(false, emptyList(), it) }
            closing = true
            val completion = CompletableFuture<Void>()
            closeCompletion = completion
            ClosePlan(true, inFlight.toList(), completion)
        }

        fun reopenAfterFailedClose() = synchronized(stateLock) {
            closing = false
            closeCompletion = null
        }
    }

    private val applicationContext = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val lock = Any()
    private val sessions = linkedMapOf<String, Session>()

    @Volatile private var activity: FragmentActivity? = null
    private val subscriptions = SubscriptionGate<EventChannel.EventSink>()

    fun attachActivity(value: FragmentActivity) {
        activity = value
        snapshot().forEach { it.sdk.attachActivity(value) }
    }

    /** 配置更改仅取代UI主机；会话保持活力。 / Configuration changes only replace the UI host; sessions stay alive. */
    fun detachActivity(value: FragmentActivity) {
        if (activity === value) activity = null
        snapshot().forEach { it.sdk.detachActivity(value) }
    }

    fun acceptRequestSequence(request: Codec.Request.Empty) {
        val session = synchronized(lock) { sessions[request.sessionId] }
            ?: throw CitizenSdkException(CitizenSdkErrorCode.NOT_FOUND, "CitizenSDK session was not found")
        try {
            session.acceptRequestSequence(request.requestSequence)
            session.diagnostics.record(request.method, Diagnostics.Phase.ADMISSION, lifecycle = session.sdk.lifecycle)
        } catch (error: CitizenSdkException) {
            session.diagnostics.record(request.method, Diagnostics.Phase.ADMISSION,
                error.code, error.stage, session.sdk.lifecycle)
            throw error
        }
    }

    fun dispatch(request: Codec.Request, result: MethodChannel.Result) {
        if (request is Codec.Request.Open) {
            open(request, result)
            return
        }
        if (request is Codec.Request.CheckNetwork) {
            try {
                val snapshot=CitizenSdk.prepareNetwork(applicationContext,request.countryCode,request.modules)
                success(result,"",0,listOf(snapshot.bytes()))
            } catch (error:Throwable) {fail(result,error,request)}
            return
        }
        val sessionRequest = request as Codec.Request.SessionRequest
        val session = synchronized(lock) { sessions[sessionRequest.sessionId] }
        if (session == null) {
            fail(result, CitizenSdkErrorCode.NOT_FOUND, "CitizenSDK session was not found", request)
            return
        }
        try {
            if (!session.dispatchAccepted {
                    route(session, sessionRequest, result)
                }
            ) {
                fail(
                    result,
                    CitizenSdkErrorCode.INVALID_STATE,
                    "CitizenSDK session is closing",
                    request,
                )
            }
        } catch (error: Throwable) {
            fail(result, error, request)
        }
    }

    /** 引擎分离与 close 共用先持久化检查点并停止、再销毁的路径。 / Engine detach uses the same checkpointed stop-then-destroy path as close. */
    fun closeAll(): CompletableFuture<Void> {
        val futures = snapshot().map { supervisedClose(it) }
        return CompletableFuture.allOf(*futures.toTypedArray())
    }

    override fun onListen(arguments: Any?, events: EventChannel.EventSink) {
        if (arguments != listOf(Codec.PROTOCOL_VERSION)) {
            events.error(
                "citizensdk.invalidArgument",
                "CitizenSDK event subscription tuple is invalid",
                Codec.errorDetails(
                    CitizenSdkErrorCode.INVALID_ARGUMENT,
                    "CitizenSDK event subscription tuple is invalid",
                    null,
                    null,
                    "open",
                ),
            )
            return
        }
        if (subscriptions.open(events) == null) {
            events.error(
                "citizensdk.busy",
                "CitizenSDK event subscription is already active",
                Codec.errorDetails(
                    CitizenSdkErrorCode.BUSY,
                    "CitizenSDK event subscription is already active",
                    null,
                    null,
                    "open",
                ),
            )
            return
        }

    }

    override fun onCancel(arguments: Any?) {
        subscriptions.close()
    }

    private fun open(request: Codec.Request.Open, result: MethodChannel.Result) {
        val modules=request.modules
        val diagnostics = Diagnostics { android.util.Log.i("CitizenSDK", it) }
        val started = System.nanoTime()
        diagnostics.record("open", Diagnostics.Phase.BEGIN)
        var sdk: CitizenSdk? = null
        try {
            val needsNetwork=modules and (CitizenSdkModules.CHAIN or CitizenSdkModules.WALLET or CitizenSdkModules.SIGNING)!=0
            val network=if(needsNetwork) CitizenNetwork(request.countryCode,request.networkConfig,
                org.citizen.sdk.internal.Bindings.nativeNetworkInfo(request.countryCode,request.networkConfig,modules)) else null
            if(!needsNetwork && (request.countryCode.isNotEmpty()||request.networkConfig.isNotEmpty())) throw CitizenSdkException(CitizenSdkErrorCode.INVALID_ARGUMENT,"QR-only network input")
            val opened = CitizenSdk.open(applicationContext, null, modules,network,request.storageRoot?.let({ value -> java.io.File(value) }))
            sdk = opened
            Diagnostics.journalName(opened.storageScope)?.let { journalName ->
                try {
                    val info = applicationContext.packageManager.getPackageInfo(applicationContext.packageName, 0)
                    @Suppress("DEPRECATION")
                    val version = if (android.os.Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()
                    diagnostics.attachJournal(java.io.File(applicationContext.noBackupFilesDir.canonicalFile, journalName), "$version:${info.lastUpdateTime}")
                } catch (_: Throwable) { /* 诊断故障不改变本实例实际结果。 / Diagnostic failures do not change this instance's actual result. */ }
            }
            val session = Session(opened, diagnostics)
            diagnostics.record("open", Diagnostics.Phase.COMPLETE,
                lifecycle = opened.lifecycle, elapsedNanos = System.nanoTime() - started)
            activity?.let(opened::attachActivity)
            synchronized(lock) {
                check(sessions.putIfAbsent(opened.sessionId, session) == null)
            }
            success(
                result,
                opened.sessionId,
                0,
                listOf(Codec.lifecycle(opened.lifecycle), 1L, java.lang.Long.toUnsignedString(opened.ffiHandle())),
            )

        } catch (error: Throwable) {
            diagnosticFailure(diagnostics, "open", error, sdk?.lifecycle, started)
            sdk?.close()
            fail(result, error, Codec.Request.Open(modules))
        }
    }

    private fun route(
        session: Session,
        request: Codec.Request.SessionRequest,
        result: MethodChannel.Result,
    ) {
        val sdk = session.sdk
        val started = System.nanoTime()
        val method = Codec.requestMethod(request)
        val detailed = method == "start" || method == "getSyncStatus"
        session.diagnosticStarted[request.requestSequence] = started
        if (!detailed) session.diagnostics.record(method, Diagnostics.Phase.BEGIN, lifecycle = sdk.lifecycle)
        val downstream = result
        val result = object : MethodChannel.Result {
            override fun success(value: Any?) {
                val began = session.diagnosticStarted.remove(request.requestSequence) ?: started
                if (!detailed) session.diagnostics.record(method, Diagnostics.Phase.COMPLETE,
                    lifecycle = sdk.lifecycle, elapsedNanos = System.nanoTime() - began)
                downstream.success(value)
            }
            override fun error(code: String, message: String?, details: Any?) {
                // Throwable失败已由fail记录；直接错误同样只投影准确闭集错误码。 / Throwable failures have already been recorded by fail; direct errors likewise expose only the exact error code from the closed set.
                val began = session.diagnosticStarted.remove(request.requestSequence)
                if (began != null) {
                    val stable = CitizenSdkErrorCode.entries.firstOrNull {
                        code == "citizensdk.${Codec.errorName(it)}"
                    } ?: CitizenSdkErrorCode.INTERNAL
                    session.diagnostics.record(method, Diagnostics.Phase.COMPLETE,
                        stable, CitizenSdkFailureStage.fromErrorCode(stable), sdk.lifecycle, System.nanoTime() - began)
                }
                downstream.error(code, message, details)
            }
            override fun notImplemented() = downstream.notImplemented()
        }
        when(request){
         is Codec.Request.Diagnostic->{session.diagnostics.accept(request.row);success(result,request.sessionId,0L,emptyList())}
         is Codec.Request.Empty->when(request.method){
          "close"->close(session,request,result)
          "readDiagnostics"->success(result,request.sessionId,request.requestSequence,listOf(session.diagnostics.snapshot()))
          else->throw CitizenSdkException(CitizenSdkErrorCode.UNSUPPORTED,"Unsupported platform operation")
         }
         is Codec.Request.Account->{val opened=sdk.openPrivateKey(request.accountId).thenCompose(session::adoptPrivate);complete(session,request,result,opened){listOf(it)}}
         is Codec.Request.Resource->routeResource(session,request,result)
         is Codec.Request.WalletPrompt -> {
             sdk.setWalletPrompt(request.title, request.addAccounts, request.authorize, request.cancel)
             success(result, request.sessionId, request.requestSequence, emptyList())
         }
         is Codec.Request.Qr->when(request.method){
          "openQrCapture"->openCapture(session,request,result)
          "setQrCaptureTorch"->{val capture=session.captures[request.fields[0] as String]?:throw CitizenSdkException(CitizenSdkErrorCode.NOT_FOUND,"capture unavailable");complete(session,request,result,capture.setTorch(request.fields[1] as Boolean)){emptyList()}}
          "qrDecodeImage"->success(result,request.sessionId,request.requestSequence,listOf(sdk.decodeImage(request.fields[0] as ByteArray,CitizenQrScanPurpose.entries.single{it.value==request.fields[1] as Int}).map{it.document.coreJson}))
          else->throw CitizenSdkException(CitizenSdkErrorCode.UNSUPPORTED,"Unsupported platform operation")
         }
        }
    }
    private fun routeResource(session:Session,request:Codec.Request.Resource,result:MethodChannel.Result){
      fun missing():Nothing=throw CitizenSdkException(CitizenSdkErrorCode.NOT_FOUND,"resource unavailable")
      val id=request.resourceId
      when(request.method){
       "respondCredential","cancelCredential"->throw CitizenSdkException(CitizenSdkErrorCode.INVALID_STATE,"No active credential challenge")
       "revealPrivateKey"->complete(session,request,result,(session.privateKeys[id]?:missing()).reveal()){listOf(it)}
       "closePrivateKey"->{val key=session.privateKeys[id]?:missing();complete(session,request,result,key.close().thenApply{session.privateKeys.remove(id,key);Unit}){emptyList()}}
       "closeQrCapture","pauseQrCapture","resumeQrCapture"->{val capture=session.captures[id]?:missing();val future=when(request.method){"closeQrCapture"->capture.close().thenApply{session.captures.remove(id,capture);null};"pauseQrCapture"->capture.pause();else->capture.resume()};complete(session,request,result,future){emptyList()}}
       else->throw CitizenSdkException(CitizenSdkErrorCode.UNSUPPORTED,"Unsupported platform operation")
      }
    }

    private fun openCapture(session: Session, request: Codec.Request.Qr, result: MethodChannel.Result) {
        val host = activity ?: throw CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera host is unavailable")
        val registry = textures ?: throw CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "texture registry is unavailable")
        val purpose = CitizenQrScanPurpose.entries.single { it.value == request.fields[0] as Int }
        val entry = registry.createSurfaceTexture()
        val id = UUID.randomUUID().toString()
        val released = java.util.concurrent.atomic.AtomicBoolean(false)
        var published = false
        var owned: CitizenSdkQrCapture? = null
        val listener = object : CitizenSdkQrCapture.Listener {
            override fun onResult(result: CitizenQrScanResult) {
                if (published) emit(session, "qrCaptureResult", listOf(id, result.purpose.value, result.document.coreJson))
            }
            override fun onError(error: CitizenSdkException) {
                if (published) emit(session, "qrCaptureError", listOf(id, error.code.value, Codec.errorName(error.code), error.stage.value))
            }
            override fun onProgress(progress: Int) {
                if (published) emit(session, "qrCaptureProgress", listOf(id, progress))
            }
            override fun onPreview(width: Int, height: Int, rotationDegrees: Int) {
                if (published) emit(session, "qrCapturePreview", listOf(id, width, height, rotationDegrees))
            }
            override fun onClosed() {
                if (released.compareAndSet(false, true)) entry.release()
                if (published) emit(session, "qrCaptureClosed", listOf(id))
            }
        }
        val opening = try {
            session.sdk.openCapture(host, entry.surfaceTexture(), purpose, listener)
        } catch (error: Throwable) {
            if (released.compareAndSet(false, true)) entry.release()
            throw error
        }
        val ready = opening.thenCompose { capture ->
            owned = capture
            capture.pause().thenCompose { session.adoptCapture(id, capture) }
        }.thenApply { capture ->
            published = true
            listOf<Any?>(id, entry.id(), capture.previewWidth, capture.previewHeight, capture.rotationDegrees)
        }
        ready.whenComplete { _, error -> if (error != null) owned?.close() }
        complete(session, request, result, ready) { it }
    }

    private fun close(
        session: Session,
        request: Codec.Request.SessionRequest,
        result: MethodChannel.Result,
    ) {
        val future = supervisedClose(session)
        future.whenComplete { _, error ->
            main.post {
                if (error == null) {
                    success(result, request.sessionId, request.requestSequence, listOf("disposed"))
                } else {
                    fail(result, error, request)
                }
            }
        }
    }

    private fun supervisedClose(session: Session): CompletableFuture<Void> {
        val plan = session.beginClose()
        if (!plan.owner) return plan.completion
        // SDK拥有已交付和仍在打开的资源，先请求全部关闭，再等待真实终态。 / The SDK owns both delivered resources and resources still opening. Request closure of all resources before awaiting their actual terminal states.
        val resourceClosures = try {
            session.sdk.closeResources()
        } catch (error: Throwable) {
            session.reopenAfterFailedClose()
            plan.completion.completeExceptionally(error)
            return plan.completion
        }
        val settled = settleWithin(
            plan.outstanding + resourceClosures,
            CLOSE_SETTLEMENT_TIMEOUT_MILLIS,
            ProcessOrphans,
        )
        settled.thenCompose {
            closeLifecycle(
                session.sdk.lifecycle,
                session.sdk::stop,
                session.sdk::close,
            )
        }.thenRun {
            session.privateKeys.clear()
            session.captures.clear()
            synchronized(lock) { sessions.remove(session.sdk.sessionId, session) }
        }.whenComplete { _, error ->
            if (error == null) {
                plan.completion.complete(null)
            } else {
                session.reopenAfterFailedClose()
                plan.completion.completeExceptionally(error)
            }
        }
        return plan.completion
    }

    private fun emit(session: Session, type: String, payload: List<Any?>) {
        val subscription = subscriptions.current() ?: return
        main.post {
            if (!subscriptions.owns(subscription)) return@post
            val event = try {
                Codec.event(session.sdk.sessionId, session.nextEvent.getAndIncrement(), type, payload)
            } catch (_: IllegalArgumentException) {
                // Handler外没有可接收此异常的调用栈；通过原事件通道报告完整性失败。
                // A posted Handler has no caller to catch validation errors; fail the event channel explicitly.
                subscription.value.error(Codec.errorName(CitizenSdkErrorCode.INTEGRITY),
                    "Invalid CitizenSDK resource event",
                    Codec.errorDetails(CitizenSdkErrorCode.INTEGRITY,
                        "Invalid CitizenSDK resource event", session.sdk.sessionId, null, "openQrCapture"))
                return@post
            }
            subscription.value.success(event)
        }
    }

    private fun <T> complete(
        session: Session,
        request: Codec.Request.SessionRequest,
        result: MethodChannel.Result,
        future: CompletableFuture<T>,
        encode: (T) -> List<Any?>,
    ) {
        // 异步完成只保留方法、会话和序号，不延长请求载荷的持有期。 / Asynchronous completion only retains the method, session and serial number, and does not extend the holding period of the request load.
        val context = Codec.Request.Empty(
            Codec.requestMethod(request), request.sessionId, request.requestSequence,
        )
        session.track(future)
        future.whenComplete { value, error ->
            main.post {
                if (error == null) {
                    try {
                        val payload = encode(value)
                        try { success(result, context.sessionId, context.requestSequence, payload) }
                        finally {
                            if (context.method == "revealPrivateKey") {
                                payload.filterIsInstance<ByteArray>().forEach { it.fill(0) }
                            }
                        }
                    } catch (encodingError: Throwable) {
                        fail(result, encodingError, context)
                    }
                } else {
                    fail(result, error, context)
                }
            }
        }
    }

    private fun success(
        result: MethodChannel.Result,
        sessionId: String,
        requestSequence: Long,
        value: List<Any?>,
    ) = result.success(Codec.response(sessionId, requestSequence, value))

    private fun fail(
        result: MethodChannel.Result,
        error: Throwable,
        request: Codec.Request,
    ) {
        val cause = unwrap(error)
        val active = (request as? Codec.Request.SessionRequest)?.let { synchronized(lock) { sessions[it.sessionId] } }
        if (active != null) diagnosticFailure(active.diagnostics, Codec.requestMethod(request), error,
            active.sdk.lifecycle, active.diagnosticStarted.remove(request.requestSequence) ?: System.nanoTime())
        val sdkError = when (cause) {
            is CitizenSdkException -> cause
            is Codec.ContractFailure -> CitizenSdkException(
                CitizenSdkErrorCode.fromValue(cause.errorCode),
                cause.message,
                stage = cause.stage,
            )
            is IllegalArgumentException -> CitizenSdkException(
                CitizenSdkErrorCode.INVALID_ARGUMENT,
                "Invalid CitizenSDK argument",
            )
            is IllegalStateException -> CitizenSdkException(
                CitizenSdkErrorCode.INVALID_STATE,
                if (request is Codec.Request.Open) {
                    openInvalidState(cause.message)
                } else {
                    CITIZEN_SDK_OPEN_INVALID_STATE
                },
            )
            else -> CitizenSdkException(
                CitizenSdkErrorCode.INTERNAL,
                if (request is Codec.Request.Open) {
                    openHostFailure(cause)
                } else {
                    "CitizenSDK host failure"
                },
            )
        }
        fail(
            result,
            sdkError.code,
            sdkError.message ?: "CitizenSDK failure",
            request,
            sdkError.stage,
        )
    }

    private fun fail(
        result: MethodChannel.Result,
        code: CitizenSdkErrorCode,
        message: String,
        request: Codec.Request,
        stage: CitizenSdkFailureStage = CitizenSdkFailureStage.fromErrorCode(code),
    ) = result.error(
        "citizensdk.${Codec.errorName(code)}",
        message,
        Codec.errorDetails(
            code,
            message,
            request.sessionId,
            if (request is Codec.Request.SessionRequest) request.requestSequence else null,
            Codec.requestMethod(request),
            stage,
        ),
    )

    /** 参数解码拒绝只记录闭集枚举，不保留输入或异常内容。 / When argument decoding is rejected, record only the closed enumeration; retain neither input nor exception contents. */
    fun diagnoseRejected(request: Codec.Request.Empty?, code: CitizenSdkErrorCode,
                         stage: CitizenSdkFailureStage) {
        if (request == null) return
        val session = synchronized(lock) { sessions[request.sessionId] } ?: return
        session.diagnostics.record(request.method, Diagnostics.Phase.DECODE,
            code, stage, session.sdk.lifecycle)
    }

    private fun diagnosticFailure(diagnostics: Diagnostics, method: String,
                                  error: Throwable, lifecycle: CitizenSdkLifecycle?, started: Long) {
        val cause = unwrap(error) as? CitizenSdkException
        val startStep = if (method == "start" && cause != null)
            decodeStartStep(cause.code, cause.message)
        else Diagnostics.StartStep.NONE
        val point = if (cause?.code == CitizenSdkErrorCode.PANIC) when (cause.message) {
            "CitizenSDK request panicked at ADMISSION" -> "ADMISSION"
            "CitizenSDK request panicked at LOCAL_READ" -> "LOCAL_READ"
            "CitizenSDK request panicked at RESULT_READY" -> "RESULT_READY"
            else -> "NONE"
        } else "NONE"
        diagnostics.record(method, Diagnostics.Phase.COMPLETE,
            cause?.code ?: CitizenSdkErrorCode.INTERNAL,
            cause?.stage ?: CitizenSdkFailureStage.TEARDOWN, lifecycle, System.nanoTime() - started,
            startStep = startStep, point = point)
    }

    fun detachFfi() {snapshot().forEach {it.sdk.detachFfi()}}
    private fun snapshot(): List<Session> = synchronized(lock) { sessions.values.toList() }

    private fun unwrap(error: Throwable): Throwable {
        var current = error
        while (current is CompletionException && current.cause != null) current = current.cause!!
        return current
    }

    companion object {internal const val CLOSE_SETTLEMENT_TIMEOUT_MILLIS=30000L}
}
