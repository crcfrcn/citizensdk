// 验证同功能SDK合同，保留原测试类、方法、断言和清理边界。 / Verify the SDK contract with the same function, and retain the original test class, method, assertions and clean-up boundaries.

package org.citizen.sdk

import android.content.pm.PackageManager
import androidx.test.core.app.ApplicationProvider
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

// 验证SDK生命周期无需自有钱包或二维码Activity。 / Verify SDK lifecycle without own wallet or QR code Activity.



class LifecycleTest {
    @Test
    @Suppress("DEPRECATION")
    fun sdkOwnsNoWalletOrQrActivity() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val activities = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_ACTIVITIES).activities.orEmpty()
        assertTrue(activities.none { it.name.startsWith("org.citizen.sdk.ui.") })
        for (name in listOf("CitizenSdkWalletFlowActivity", "CitizenSdkQrFlowActivity")) {
            assertThrows(ClassNotFoundException::class.java) {
                Class.forName("org.citizen.sdk.ui.$name", false, javaClass.classLoader)
            }
        }
    }
}

// 通过真实JNI和Core验证模块接纳、资源归属、事件及安全关闭。 / Verify module acceptance, resource ownership, event and security closure through real JNI and Core.



class AbiTest {
    @Test
    fun inspectionRejectsAnotherRealSdkBeforeBorrowingItsHandle() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val first = CitizenSdk.open(context, modules = CitizenSdkModules.WALLET)
        val second = CitizenSdk.open(context, modules = CitizenSdkModules.WALLET)
        try {
            val inspection = first.inspectWallets().future.get(5, TimeUnit.SECONDS)
            try {
                assertEquals(emptyList<ByteArray>(), inspection.state.removedAccountIds())
                var borrowed = false
                val error = assertThrows(CitizenSdkException::class.java) {
                    inspection.withHandle(second) { borrowed = true }
                }
                assertEquals(CitizenSdkErrorCode.INVALID_STATE, error.code)
                assertEquals(false, borrowed)
            } finally { inspection.close() }
        } finally { closeAfterCallbacks(second); closeAfterCallbacks(first) }
    }

    @Test
    fun qrOnlyRoundTripUsesRustAfterZxingWithoutOpeningChainOrWallet() {
        val sdk = CitizenSdk.open(ApplicationProvider.getApplicationContext(), modules = CitizenSdkModules.QR)
        try {
            val account = ByteArray(32) { 7 }
            val text = sdk.qrEncodeAccountId(account)
            val parsed = sdk.qrParse(text)
            assertEquals(5, parsed.kind)
            assertEquals(CitizenQrDocument.Content.AccountId("0x" + "07".repeat(32)), parsed.content)
            val image = sdk.qrEncode(text)
            assertEquals(text, sdk.qrDecodeLuminance(image.luminance(), image.width, image.height, image.width).canonicalText)
            assertEquals(CitizenSdkLifecycle.CREATED, sdk.lifecycle)
            assertEquals(CitizenSdkErrorCode.UNSUPPORTED, assertThrows(CitizenSdkException::class.java) { sdk.getGenesisHash() }.code)
        } finally { closeAfterCallbacks(sdk) }
    }

    @Test
    fun createdChainEmptyBatchCompletesWithNotReadyBeforeSafeClose() {
        val sdk = CitizenSdk.open(ApplicationProvider.getApplicationContext(), modules = CitizenSdkModules.CHAIN)
        var request: CompletableFuture<List<CitizenAccountBalance>>? = null
        try {
            assertEquals(CitizenSdkLifecycle.CREATED, sdk.lifecycle)
            // 调用真实 JNI/Core 路径；空列表必须返回异步 NOT_READY，不能直接成功。 / Call the real JNI/Core path; the empty list must return asynchronous NOT_READY, which cannot be directly successful.
            val accepted = sdk.getAccountBalances(emptyList())
            request = accepted
            val failure = assertThrows(ExecutionException::class.java) {
                accepted.get(5, TimeUnit.SECONDS)
            }
            assertEquals(CitizenSdkErrorCode.NOT_READY, (failure.cause as? CitizenSdkException)?.code)
            assertEquals(CitizenSdkLifecycle.CREATED, sdk.lifecycle)
        } finally {
            // 不取消或伪造终态；先排空已接受请求，JNI 已释放结果后才关闭宿主。 / Neither cancel nor fabricate a terminal state; drain accepted requests first and close the host only after JNI releases results.
            request?.handle { _, _ -> null }?.join()
            closeAfterCallbacks(sdk)
        }
        assertEquals(CitizenSdkLifecycle.DISPOSED, sdk.lifecycle)
    }

    /** 真JNI/Core/ZXing的重复打开、同步桥接、关闭后拒绝与三尺寸采样。 / Repeated opening of true JNI/Core/ZXing, synchronous bridging, rejection and three-dimensional sampling after closing. */
    @Test
    fun repeatedQrBridgeClosesEveryOwnedHandle() {
        val performance = androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("performance") == "true"
        val rounds = if (performance) 20 else 2
        val application = androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("baseline") ?: "none"
        val opens = mutableListOf<Long>(); val closes = mutableListOf<Long>()
        val encodes = mutableListOf<Long>(); val decodes = mutableListOf<Long>()
        repeat(rounds) {
            var now = System.nanoTime()
            val sdk = CitizenSdk.open(ApplicationProvider.getApplicationContext(), modules = CitizenSdkModules.QR)
            opens += System.nanoTime() - now
            try {
                val text = sdk.qrEncodeAccountId(ByteArray(32) { 7 })
                for (scale in listOf(2, 4, 8)) {
                    now = System.nanoTime(); val image = sdk.qrEncode(text, scale)
                    encodes += System.nanoTime() - now
                    now = System.nanoTime()
                    assertEquals(text, sdk.qrDecodeLuminance(image.luminance(), image.width, image.height, image.width).canonicalText)
                    decodes += System.nanoTime() - now
                }
            } finally {
                now = System.nanoTime(); closeAfterCallbacks(sdk); closes += System.nanoTime() - now
            }
            sdk.close()
            assertThrows(IllegalStateException::class.java) { sdk.qrParse("closed") }
            assertEquals(CitizenSdkLifecycle.DISPOSED, sdk.lifecycle)
        }
        if (performance) for ((name, samples) in listOf("open" to opens, "close" to closes, "encode_mixed_scale" to encodes, "decode_mixed_scale" to decodes)) {
            val sorted = samples.sorted(); val n = sorted.size
            android.util.Log.i("CitizenSDKBaseline", "sdk-baseline android_jni application=$application operation=$name rounds=$n p50_ns=${sorted[(n * 50 + 99) / 100 - 1]} p95_ns=${sorted[(n * 95 + 99) / 100 - 1]} max_ns=${sorted.last()}")
        }
    }

    private fun closeAfterCallbacks(sdk: CitizenSdk) {
        repeat(500) {
            try {
                sdk.close()
                return
            } catch (failure: CitizenSdkException) {
                if (failure.code != CitizenSdkErrorCode.BUSY) throw failure
                Thread.sleep(10)
            }
        }
        sdk.close()
    }

    @Test
    fun selectedChainExposesGenesisBeforeStartWhileNonChainModulesRejectIt() {
        val chain = CitizenSdk.open(ApplicationProvider.getApplicationContext(), modules = CitizenSdkModules.CHAIN)
        try {
            val genesis = chain.getGenesisHash()
            assertEquals(32, genesis.size)
            assertArrayEquals(genesis, chain.getGenesisHash())
            assertEquals(CitizenSdkLifecycle.CREATED, chain.lifecycle)
        } finally { closeAfterCallbacks(chain) }
        val signing = CitizenSdk.open(ApplicationProvider.getApplicationContext(), modules = CitizenSdkModules.SIGNING)
        try {
            assertEquals(CitizenSdkErrorCode.UNSUPPORTED, assertThrows(CitizenSdkException::class.java) {
                signing.getGenesisHash()
            }.code)
        } finally { closeAfterCallbacks(signing) }
    }

    @Test
    fun coreRejectsInvalidModuleSelectionBeforeCreatingAndroidResources() {
        for (modules in listOf(0, 64, CitizenSdkModules.TRANSACTIONS, CitizenSdkModules.HISTORY, -1)) {
            assertThrows(CitizenSdkException::class.java) {
                CitizenSdk.open(ApplicationProvider.getApplicationContext(), modules = modules)
            }
        }
    }

    @Test
    fun officialAarLoadsCurrentCoreAndClosesAfterCallbacks() {
        val sdk = CitizenSdk.open(ApplicationProvider.getApplicationContext())
        assertEquals(CitizenSdkLifecycle.CREATED, sdk.lifecycle)
        closeAfterCallbacks(sdk)
    }
}

// 仅测试APK声明本Activity；不进入AAR，也不增加SDK业务页面。 / Only test APK declare this Activity; do not enter AAR, and do not add SDK business pages.
class HardwareActivity : androidx.fragment.app.FragmentActivity() {
    lateinit var preview: android.view.TextureView
    override fun onCreate(state: android.os.Bundle?) {
        super.onCreate(state)
        preview = android.view.TextureView(this)
        setContentView(preview)
    }
}

/** 由运行器annotation参数显式选择，普通设备/JVM验收不计入硬件通过。 / It is explicitly selected by the annotation parameter of the actor, and the acceptance of ordinary equipment/JVM is not included in the hardware pass. */
@Retention(AnnotationRetention.RUNTIME)
@Target(AnnotationTarget.CLASS)
annotation class Hardware

@Hardware
class HardwareTest {
    private fun host(): HardwareActivity {
        val instrumentation = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(android.content.Intent().setClassName(
            instrumentation.context.packageName, HardwareActivity::class.java.name
        ).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)) as HardwareActivity
        instrumentation.waitForIdleSync()
        return activity
    }

    @Test
    fun hardwareKeyWrapReopenAuthenticateCancelAndRetire() {
        val instrumentation = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
        val activity = host()
        val directory = java.io.File(activity.noBackupFilesDir, "citizensdk-test/hardware-" + System.nanoTime())
        val generation = ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }
        val operation = ByteArray(16) { 31 }
        var store: org.citizen.sdk.internal.Host? = null
        var vault: org.citizen.sdk.internal.Vault? = null
        try {
            store = org.citizen.sdk.internal.Host(activity, storageRoot = directory, network = CitizenSdk.prepareNetwork(activity,"CN"))
            vault = org.citizen.sdk.internal.Vault(activity, store)
            val initial = vault
            instrumentation.runOnMainSync { initial.attachActivity(activity) }
            assertEquals(1, initial.availability())
            initial.ensureWalletKek(0, generation, operation)
            val plain = java.nio.ByteBuffer.allocateDirect(32).apply { put(ByteArray(32) { 7 }); flip() }
            val wrapped = initial.wrapDek(0, generation, operation, plain)
            instrumentation.runOnMainSync { initial.detachActivity(activity) }
            store.close()
            store = org.citizen.sdk.internal.Host(activity, storageRoot = directory, network = CitizenSdk.prepareNetwork(activity,"CN"))
            vault = org.citizen.sdk.internal.Vault(activity, store)
            val reopened = vault
            instrumentation.runOnMainSync { reopened.attachActivity(activity) }
            assertTrue(reopened.hasWalletKek(0, generation))
            val output = java.nio.ByteBuffer.allocateDirect(32)
            val accepted = CompletableFuture<Int>()
            reopened.unwrapDek(1, false, null, 0, generation, wrapped.copyOf(), output) { accepted.complete(it) }
            assertEquals(0, accepted.get(60, TimeUnit.SECONDS).toInt())
            assertTrue((0 until 32).all { output.get(it) == 7.toByte() })
            val cancelled = CompletableFuture<Int>()
            reopened.unwrapDek(2, false, null, 0, generation, wrapped.copyOf(), output) { cancelled.complete(it) }
            reopened.cancelAuthentication(2)
            assertEquals(CitizenSdkErrorCode.AUTHENTICATION_CANCELLED.value, cancelled.get(60, TimeUnit.SECONDS).toInt())
            assertTrue((0 until 32).all { output.get(it) == 0.toByte() })
            reopened.retireWalletKek(0, generation, ByteArray(16) { 32 })
            assertTrue(!reopened.hasWalletKek(0, generation))
        } finally {
            try {
                org.citizen.sdk.internal.Host(activity, storageRoot = directory, network = CitizenSdk.prepareNetwork(activity,"CN")).use { cleanupStore ->
                    org.citizen.sdk.internal.Vault(activity, cleanupStore).retireWalletKek(0, generation, ByteArray(16) { 32 })
                }
            } finally {
                try {
                    val attached = vault
                    if (attached != null) instrumentation.runOnMainSync { attached.detachActivity(activity) }
                    store?.close()
                } finally {
                    instrumentation.runOnMainSync { activity.finish() }
                    directory.deleteRecursively()
                }
            }
        }
    }

    @Test
    fun physicalCameraPausesResumesScansAndDrains() {
        val instrumentation = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
        val activity = host()
        val sdk = CitizenSdk.open(activity, modules = CitizenSdkModules.QR)
        var capture: CitizenSdkQrCapture? = null
        try {
            val expected = sdk.qrEncodeAccountId(ByteArray(32) { 7 })
            val texture = CompletableFuture<android.graphics.SurfaceTexture>()
            instrumentation.runOnMainSync {
                if (activity.preview.isAvailable) texture.complete(activity.preview.surfaceTexture!!)
                else activity.preview.surfaceTextureListener = object : android.view.TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(value: android.graphics.SurfaceTexture, width: Int, height: Int) { texture.complete(value) }
                    override fun onSurfaceTextureSizeChanged(value: android.graphics.SurfaceTexture, width: Int, height: Int) = Unit
                    override fun onSurfaceTextureUpdated(value: android.graphics.SurfaceTexture) = Unit
                    override fun onSurfaceTextureDestroyed(value: android.graphics.SurfaceTexture) = true
                }
            }
            val surface = texture.get(30, TimeUnit.SECONDS)
            val scanned = CompletableFuture<String>()
            val resumed = java.util.concurrent.atomic.AtomicBoolean(false)
            val opened = CompletableFuture<CitizenSdkQrCapture>()
            instrumentation.runOnMainSync {
                sdk.openCapture(activity, surface, CitizenQrScanPurpose.ACCOUNT_TARGET, object : CitizenSdkQrCapture.Listener {
                    override fun onResult(result: CitizenQrScanResult) { assertEquals(expected, result.canonicalText); if (resumed.get()) scanned.complete(result.canonicalText) }
                    override fun onError(error: CitizenSdkException) { scanned.completeExceptionally(error) }
                    override fun onPreview(width: Int, height: Int, rotationDegrees: Int) { assertTrue(width > 0 && height > 0) }
                }).whenComplete { value, error -> if (error == null) opened.complete(value) else opened.completeExceptionally(error) }
            }
            val resource = opened.get(30, TimeUnit.SECONDS); capture = resource
            resource.pause().get(10, TimeUnit.SECONDS)
            resource.resume().get(10, TimeUnit.SECONDS)
            resumed.set(true)
            assertEquals(expected, scanned.get(120, TimeUnit.SECONDS))
            resource.close().get(10, TimeUnit.SECONDS)
            assertTrue(resource.closed.isDone)
        } finally {
            capture?.close()?.get(10, TimeUnit.SECONDS)
            sdk.close()
            instrumentation.runOnMainSync { activity.finish() }
        }
    }
}
