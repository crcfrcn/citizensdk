// 验证同功能SDK合同，保留原测试类、方法、断言和清理边界。

package org.citizen.sdk

import java.util.concurrent.CompletableFuture
import java.util.concurrent.CompletionException
import org.junit.Assert.*
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

// 验证Flutter资源参数的准确形状及非法类型和业务调用拒绝。

class CodecTest {
 @Test fun resourcesUseExactShapes(){
  assertEquals(32,(Codec.decode("open",listOf(2,32,false)) as Codec.Request.Open).modules)
  val request=Codec.decode("openPrivateKey",listOf(2,"sdk",1L,"0x"+"01".repeat(32))) as Codec.Request.Account
  assertEquals("sdk",request.sessionId);assertArrayEquals(ByteArray(32){1},request.accountId)
  for(method in listOf("close","readDiagnostics"))Codec.decode(method,listOf(2,"sdk",2L))
 }
 @Test fun resourceBoundaryRejectsWrongTypesAndBusinessRequests(){
  for(args in listOf(listOf(2,"sdk",true),listOf(2,"sdk",0L),listOf(2,"sdk",1.5)))assertTrue(runCatching{Codec.decode("close",args)}.isFailure)
  assertTrue(runCatching{Codec.decode("openPrivateKey",listOf(2,"sdk",1L,17))}.isFailure)
  assertTrue(runCatching{Codec.decode("openQrCapture",listOf(2,"sdk",1L,6))}.isFailure)
  for(method in listOf("getWalletState","cancelOperation")){
   val error=runCatching{Codec.decode(method,listOf(2,"sdk",1L))}.exceptionOrNull()
   assertEquals(4,(error as Codec.ContractFailure).errorCode)
  }
 }
}

// 验证预览旋转、会话诊断及停止失败时的实例和错误保留。



class SessionsTest {
    @Test
    fun surfaceTexturePreviewCompensatesOnlyRemainingRotationAndKeepsAspectRatio() {
        // 后置传感器90度：已由纹理转正，竖屏不能再旋转；横屏仅补显示方向。
        val expected = listOf(
            CitizenQrPreview(480, 640, 0), CitizenQrPreview(480, 640, 270),
            CitizenQrPreview(480, 640, 180), CitizenQrPreview(480, 640, 90),
        )
        for ((target, sensorToTarget) in listOf(90, 0, 270, 180).withIndex()) {
            assertEquals(expected[target], CitizenQrPreview.fromSurfaceTexture(640, 480, sensorToTarget, target, true))
        }
        // 前置270度与自然横屏设备同样只扣除已有旋转；不额外加入镜像。
        assertEquals(CitizenQrPreview(480, 640, 0), CitizenQrPreview.fromSurfaceTexture(640, 480, 270, 0, true))
        assertEquals(CitizenQrPreview(640, 480, 0), CitizenQrPreview.fromSurfaceTexture(640, 480, 0, 0, true))
        assertEquals(CitizenQrPreview(640, 480, 270), CitizenQrPreview.fromSurfaceTexture(640, 480, 270, 1, true))
        // Surface不含camera transform时，完整角度由宿主应用，宽高不能提前互换。
        for (rotation in listOf(0, 90, 180, 270)) {
            assertEquals(CitizenQrPreview(640, 480, rotation), CitizenQrPreview.fromSurfaceTexture(640, 480, rotation, 0, false))
        }
    }

    @Test
    fun surfaceTexturePreviewRejectsInvalidDimensionsAndRotations() {
        // 拒绝畸形元数据，不能取模吞掉错误后显示错误画面。
        for (input in listOf(listOf(0, 480, 90, 0), listOf(640, -1, 90, 0),
            listOf(640, 480, 45, 0), listOf(640, 480, 360, 0),
            listOf(640, 480, -90, 0), listOf(640, 480, 90, -1), listOf(640, 480, 90, 4))) {
            assertEquals(CitizenSdkErrorCode.INTEGRITY, assertThrows(CitizenSdkException::class.java) {
                CitizenQrPreview.fromSurfaceTexture(input[0], input[1], input[2], input[3], true)
            }.code)
        }
    }

    @Test
    fun `open exposes only bounded single-line host invariant`() {
        assertEquals("Core returned reserved request ID 0", openInvalidState("Core returned reserved request ID 0"))
        for (value in listOf<String?>(null, "", "line\nbreak", "x".repeat(513))) {
            assertEquals(
                "CitizenSDK operation is invalid in the current state",
                openInvalidState(value),
            )
        }
        assertEquals(
            "IllegalArgumentException: host fixture",
            openHostFailure(IllegalArgumentException("host fixture")),
        )
    }

    @Test
    fun envelopeSurvivesInvalidParametersAndNeverInspectsSecrets() {
        // 这里只验证平台外壳投影，序号重复/跳号/实例隔离由唯一Rust接纳测试验证。
        val envelope = Codec.envelope("openPrivateKey", listOf(2, "synthetic", 1, Any()))
        assertEquals("synthetic", envelope?.sessionId)
        assertEquals(1L, envelope?.requestSequence)
        assertThrows(Codec.ContractFailure::class.java) {
            Codec.decode("openPrivateKey", listOf(2, "synthetic", 1, Any()))
        }
        assertEquals(2L, Codec.envelope("close", listOf(2, "synthetic", 2))?.requestSequence)
        for (bad in listOf(listOf(1, "synthetic", 1), listOf(2, "synthetic", 0), listOf(2))) {
            assertThrows(Codec.ContractFailure::class.java) {
                Codec.envelope("close", bad)
            }
        }
    }

    @Test
    fun boundedDiagnosticsRejectUnlistedMethodsDeduplicateAndCapEachInstance() {
        val lines = mutableListOf<String>()
        val diagnostic = Diagnostics(lines::add)
        diagnostic.record("importWallet", Diagnostics.Phase.BEGIN)
        diagnostic.record("untrusted\nmethod", Diagnostics.Phase.BEGIN)
        assertTrue(lines.isEmpty())
        repeat(100) { diagnostic.record("getSyncStatus", Diagnostics.Phase.COMPLETE,
            elapsedNanos = Long.MAX_VALUE, sync = Diagnostics.Sync.USABLE) }
        assertEquals(1, lines.size)
        assertTrue(lines.single().endsWith("elapsed_ms=86400000"))
        repeat(200) { diagnostic.record("inspectWallets", Diagnostics.Phase.COMPLETE,
            CitizenSdkErrorCode.PANIC, CitizenSdkFailureStage.TEARDOWN, point = "LOCAL_READ") }
        assertEquals(128, diagnostic.snapshot().size)
        assertEquals("inspectWallets", diagnostic.snapshot().last()[0])
        assertEquals("LOCAL_READ", diagnostic.snapshot().last()[4])
        diagnostic.record("inspectWallets", Diagnostics.Phase.COMPLETE, point = "secret input")
        assertTrue(lines.none { it.contains("secret input") || it.contains('\n') })
        Diagnostics { throw IllegalStateException("synthetic sink failure") }
            .record("open", Diagnostics.Phase.BEGIN)
    }

    @Test
    fun safeJournalSurvivesReopenAndRejectsCorruptOrOversizedData() {
        val directory = java.nio.file.Files.createTempDirectory("citizensdk-safe-diagnostics-").toFile().canonicalFile
        try {
            val file = java.io.File(directory, "diagnostics.log")
            val first = Diagnostics { }
            first.attachJournal(file)
            repeat(140) { first.record("inspectWallets", Diagnostics.Phase.COMPLETE,
                CitizenSdkErrorCode.PANIC, CitizenSdkFailureStage.TEARDOWN, point = "LOCAL_READ") }
            val reopened = Diagnostics { }
            reopened.attachJournal(file)
            assertEquals(128, reopened.snapshot().size)
            assertEquals("LOCAL_READ", reopened.snapshot().last()[4])
            assertTrue(file.length() <= 65536)
            assertFalse(java.io.File(file.path + ".new").exists())
            val otherBuild = Diagnostics { }
            otherBuild.attachJournal(file, "2:12345")
            assertTrue(otherBuild.snapshot().isEmpty())
            file.writeText("CitizenSDK/1\tunknown\ninspectWallets\tCOMPLETE\t21\t8\tsynthetic private input\t0\n")
            val corrupt = Diagnostics { }
            corrupt.attachJournal(file)
            assertTrue(corrupt.snapshot().isEmpty())
            file.writeText("x".repeat(65537))
            val oversized = Diagnostics { }
            oversized.attachJournal(file)
            assertTrue(oversized.snapshot().isEmpty())
        } finally { directory.deleteRecursively() }
    }

    @Test
    fun startPanicStepUsesOnlyTheFixedClosedSet() {
        val expected = listOf("RESTORE", "BEGIN", "PUBLISH_BEGIN", "PROVIDER_START",
            "REFRESH", "COMPLETE", "SERVICES", "PUBLISH_COMPLETE")
        for (name in expected) {
            assertEquals(name, decodeStartStep(CitizenSdkErrorCode.PANIC,
                "CitizenSDK start panicked at $name").name)
        }
        assertEquals(Diagnostics.StartStep.NONE,
            decodeStartStep(CitizenSdkErrorCode.NETWORK, "CitizenSDK start panicked at RESTORE"))
        assertEquals(Diagnostics.StartStep.NONE,
            decodeStartStep(CitizenSdkErrorCode.PANIC, "CitizenSDK start panicked at RESTORE\nprivate"))
        assertEquals(Diagnostics.StartStep.NONE,
            decodeStartStep(CitizenSdkErrorCode.PANIC, "arbitrary panic text"))

        val lines = mutableListOf<String>()
        Diagnostics(lines::add).record("start", Diagnostics.Phase.COMPLETE,
            CitizenSdkErrorCode.PANIC, CitizenSdkFailureStage.TEARDOWN,
            startStep = Diagnostics.StartStep.PROVIDER_START)
        assertEquals(1, lines.size)
        assertTrue(lines.single().contains("point=PROVIDER_START"))
        assertTrue(lines.single().length < 256)
    }

    @Test
    fun `queued event token cannot cross cancel and relisten generation`() {
        val gate = SubscriptionGate<Any>()
        val firstSink = Any()
        val first = checkNotNull(gate.open(firstSink))
        assertTrue(gate.owns(first))
        assertNull(gate.open(Any()))

        gate.close()
        val secondSink = Any()
        val second = checkNotNull(gate.open(secondSink))
        assertFalse(gate.owns(first))
        assertTrue(gate.owns(second))
    }

    @Test
    fun `supervised close stops only a running provider`() {
        assertEquals(
            CloseAction.STOP_THEN_CLOSE,
            closeAction(CitizenSdkLifecycle.RUNNING),
        )
        for (lifecycle in listOf(
            CitizenSdkLifecycle.CREATED,
            CitizenSdkLifecycle.STOPPED,
            CitizenSdkLifecycle.START_FAILED,
            CitizenSdkLifecycle.DISPOSED,
        )) {
            assertEquals(CloseAction.CLOSE, closeAction(lifecycle))
        }
        for (lifecycle in listOf(
            CitizenSdkLifecycle.STARTING,
            CitizenSdkLifecycle.IMPORTING_STATE,
        )) {
            assertEquals(
                CloseAction.REJECT_UNSTABLE,
                closeAction(lifecycle),
            )
        }
    }

    @Test
    fun `running close checkpoints before dispose and stop failure never disposes`() {
        val stop = CompletableFuture<Void>()
        var disposeCount = 0
        val close = closeLifecycle(
            CitizenSdkLifecycle.RUNNING,
            { stop },
            { disposeCount++ },
        )
        assertFalse(close.isDone)
        assertEquals(0, disposeCount)

        stop.complete(null)
        assertTrue(close.isDone)
        assertFalse(close.isCompletedExceptionally)
        assertEquals(1, disposeCount)

        var failedDisposeCount = 0
        val failed = closeLifecycle(
            CitizenSdkLifecycle.RUNNING,
            { failedFuture(IllegalStateException("checkpoint failed")) },
            { failedDisposeCount++ },
        )
        assertTrue(failed.isCompletedExceptionally)
        assertEquals(0, failedDisposeCount)
    }

    @Test
    fun asynchronousStopRejectionPreservesTheNativeErrorWithoutRetryOrDispose() {
        // 调用真实关闭组合器，只替换原生停止结果；BUSY与其他失败不得被吞掉或触发销毁。
        for (code in listOf(CitizenSdkErrorCode.BUSY, CitizenSdkErrorCode.INVALID_STATE)) {
            val stop = CompletableFuture<Void>()
            val failure = CitizenSdkException(code, "synthetic stop rejection")
            var stopCalls = 0
            var disposeCalls = 0
            var completions = 0
            val close = closeLifecycle(
                CitizenSdkLifecycle.RUNNING,
                { stopCalls++; stop },
                { disposeCalls++ },
            )
            close.whenComplete { _, _ -> completions++ }
            assertEquals(1, stopCalls)
            assertFalse(close.isDone)
            assertTrue(stop.completeExceptionally(failure))
            // 迟到成功不得把原生拒绝改写成成功，也不能重复交付终态。
            assertFalse(stop.complete(null))
            val error = assertThrows(CompletionException::class.java) { close.join() }
            assertSame(failure, error.cause)
            assertEquals(1, stopCalls)
            assertEquals(1, completions)
            assertEquals(0, disposeCalls)
        }
    }

    @Test
    fun synchronousStopBusyIsReturnedWithoutRetryOrDispose() {
        // 原生接纳前的同步拒绝同样保持原错误；不能靠关闭或重试掩盖并发冲突。
        val failure = CitizenSdkException(CitizenSdkErrorCode.BUSY, "synthetic admission rejection")
        var stopCalls = 0
        var disposeCalls = 0
        val actual = assertThrows(CitizenSdkException::class.java) {
            closeLifecycle(
                CitizenSdkLifecycle.RUNNING,
                { stopCalls++; throw failure },
                { disposeCalls++ },
            )
        }
        assertSame(failure, actual)
        assertEquals(1, stopCalls)
        assertEquals(0, disposeCalls)
    }

    @Test
    fun `start failed disposes without stop while unstable lifecycle fails closed`() {
        var stopCount = 0
        var disposeCount = 0
        val startFailed = closeLifecycle(
            CitizenSdkLifecycle.START_FAILED,
            { stopCount++; CompletableFuture.completedFuture(null) },
            { disposeCount++ },
        )
        assertTrue(startFailed.isDone)
        assertEquals(0, stopCount)
        assertEquals(1, disposeCount)

        val unstable = closeLifecycle(
            CitizenSdkLifecycle.STARTING,
            { stopCount++; CompletableFuture.completedFuture(null) },
            { disposeCount++ },
        )
        assertTrue(unstable.isCompletedExceptionally)
        assertEquals(0, stopCount)
        assertEquals(1, disposeCount)
    }

    @Test
    fun `process orphan supervisor retains detach ownership and retries a failed close`() {
        val scheduled = ArrayDeque<() -> Unit>()
        var closeAttempts = 0
        val supervisor = OrphanSupervisor<String>(
            scheduler = RetryScheduler { _, task -> scheduled.addLast(task) },
            close = {
                closeAttempts++
                if (closeAttempts == 1) failedFuture(IllegalStateException("stop failed"))
                else CompletableFuture.completedFuture(null)
            },
        )

        supervisor.supervise("detached-registry")
        assertEquals(1, supervisor.sizeForTest())
        assertEquals(1, supervisor.failuresForTest("detached-registry"))
        assertEquals(1, scheduled.size)

        scheduled.removeFirst().invoke()
        assertEquals(2, closeAttempts)
        assertEquals(0, supervisor.sizeForTest())
        assertNull(supervisor.failuresForTest("detached-registry"))
    }

    @Test
    fun `repeated detach close failures remain supervised without a destroy fallback`() {
        val scheduled = ArrayDeque<() -> Unit>()
        var supervisedCloseAttempts = 0
        val supervisor = OrphanSupervisor<String>(
            scheduler = RetryScheduler { _, task -> scheduled.addLast(task) },
            close = {
                supervisedCloseAttempts++
                failedFuture(IllegalStateException("checkpoint unavailable"))
            },
        )

        supervisor.supervise("detached-registry")
        repeat(4) { scheduled.removeFirst().invoke() }

        assertEquals(5, supervisedCloseAttempts)
        assertEquals(1, supervisor.sizeForTest())
        assertEquals(5, supervisor.failuresForTest("detached-registry"))
        assertEquals(1, scheduled.size)
        assertEquals(250L, OrphanSupervisor.retryDelayMillis(1))
        assertEquals(30_000L, OrphanSupervisor.retryDelayMillis(128))
    }

    @Test
    fun `accepted work settlement is bounded without completing or destroying the work`() {
        val scheduled = ArrayDeque<() -> Unit>()
        val pending = CompletableFuture<Void>()
        val settlement = settleWithin(
            listOf(pending),
            Sessions.CLOSE_SETTLEMENT_TIMEOUT_MILLIS,
            RetryScheduler { _, task -> scheduled.addLast(task) },
        )

        assertFalse(settlement.isDone)
        assertFalse(pending.isDone)
        scheduled.removeFirst().invoke()
        assertTrue(settlement.isCompletedExceptionally)
        assertFalse(pending.isDone)
    }

    @Test
    fun `accepted work failure still counts as settled before lifecycle close`() {
        val scheduled = ArrayDeque<() -> Unit>()
        val failed = failedFuture<Void>(IllegalStateException("operation failed"))
        val settlement = settleWithin(
            listOf(failed),
            Sessions.CLOSE_SETTLEMENT_TIMEOUT_MILLIS,
            RetryScheduler { _, task -> scheduled.addLast(task) },
        )

        assertTrue(settlement.isDone)
        assertFalse(settlement.isCompletedExceptionally)
    }

    private fun <T> failedFuture(error: Throwable): CompletableFuture<T> =
        CompletableFuture<T>().also { it.completeExceptionally(error) }
}
