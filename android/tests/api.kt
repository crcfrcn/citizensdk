// 验证同功能SDK合同，保留原测试方法、断言和清理边界。 / Verify the SDK contract with the same function, and retain the original test method, assertions and clean the boundary.

package org.citizen.sdk

import java.lang.reflect.Modifier
import java.nio.ByteBuffer
import java.util.Arrays
import java.util.Locale
import org.citizen.sdk.internal.Bindings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

// 验证公开Android生命周期、二维码和私钥资源的签名及所有权合同。 / Verify the signature and ownership contract of public Android lifecycle, QR code and private key resources.



class ApiTest {

    @Test
    fun qrTransportEntriesKeepExactNativeJvmSignatures() {
        val type = Bindings::class.java
        val open = type.getDeclaredMethod("nativeQrTransportOpen", Int::class.javaPrimitiveType, ByteArray::class.java)
        val step = type.getDeclaredMethod("nativeQrTransportStep", Long::class.javaPrimitiveType, ByteArray::class.java)
        val close = type.getDeclaredMethod("nativeQrTransportClose", Long::class.javaPrimitiveType)
        val reset = type.getDeclaredMethod("nativeQrResetScan", Long::class.javaPrimitiveType)
        assertEquals(Void.TYPE, reset.returnType)
        assertEquals(Long::class.javaPrimitiveType, open.returnType)
        assertEquals(ByteArray::class.java, step.returnType)
        assertEquals(Void.TYPE, close.returnType)
        for (method in listOf(open, step, close, reset)) {
            assertTrue(Modifier.isStatic(method.modifiers))
            assertTrue(Modifier.isNative(method.modifiers))
            assertEquals(1, type.declaredMethods.count { it.name == method.name })
        }
    }



    @Test
    fun lifecycleEntriesKeepTheSameZeroArgumentVoidFutureContract() {
        // 统一调用路径只删内部屏障，不改变Java/Kotlin公开签名或增加第二入口。 / The unified call path only deletes the internal barrier and does not change the Java/Kotlin public signature or add the second entrance.
        val type = Class.forName("org.citizen.sdk.CitizenSdk", false, javaClass.classLoader)
        for (name in listOf("start", "stop")) {
            val methods = type.methods.filter { it.name == name }
            assertEquals(1, methods.size)
            val method = methods.single()
            assertEquals(0, method.parameterCount)
            assertEquals(java.util.concurrent.CompletableFuture::class.java, method.returnType)
            val result = method.genericReturnType as java.lang.reflect.ParameterizedType
            assertEquals(listOf(Void::class.java), result.actualTypeArguments.toList())
        }
    }



    @Test
    fun `static JNI entries keep the exact single registration names`() {
        val type = Bindings::class.java
        val expected = listOf("validateModules", "verifySignature", "completeVaultStatus")
        val names = type.declaredMethods.map { it.name }
        for (name in expected) {
            assertEquals(1, names.count { it == name })
            assertTrue(names.none { it.startsWith("${name}\$") })
        }
        assertTrue(Modifier.isStatic(type.getDeclaredMethod(
            "validateModules", Int::class.javaPrimitiveType,
        ).modifiers))
        assertTrue(Modifier.isStatic(type.getDeclaredMethod(
            "verifySignature", ByteArray::class.java, ByteArray::class.java, ByteArray::class.java,
        ).modifiers))
        assertTrue(Modifier.isStatic(type.getDeclaredMethod(
            "completeVaultStatus", Long::class.javaPrimitiveType, Long::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
        ).modifiers))
    }

    @Test
    fun `native creation passes application context to Android TLS verifier`() {
        // 反射真实 JVM 签名，防止 Kotlin 与 RegisterNatives 的 Context 参数再次漂移。 / Reflect the real JVM signature to prevent the Context parameters of Kotlin and RegisterNatives from drifting again.
        assertNotNull(Class.forName(
            "org.rustls.platformverifier.CertificateVerifier", false, javaClass.classLoader,
        ))
        val create = Bindings::class.java.getDeclaredMethod(
            "nativeCreate",
            android.content.Context::class.java,
            org.citizen.sdk.internal.Host::class.java,
            String::class.java, ByteArray::class.java, String::class.java,
            Int::class.javaPrimitiveType,
        )
        assertTrue(Modifier.isNative(create.modifiers))
        assertEquals(Long::class.javaPrimitiveType, create.returnType)
    }

    @Test
    fun qrReviewAndCaptureExposeDataResourcesWithoutSdkWindows() {
        assertEquals(CitizenSdkOperation::class.java, CitizenSdk::class.java.getMethod("reviewQrRequest", String::class.java).returnType)
        assertEquals(CitizenSdkOperation::class.java, CitizenSdk::class.java.getMethod("signQrRequest", CitizenQrReview::class.java).returnType)
        assertEquals(CitizenQrDocument::class.java, CitizenSdk::class.java.getMethod("qrParse", String::class.java).returnType)
        for (removed in listOf("qrScan", "viewAccountPrivateKey", "initializeWallet", "qrSigningInput", "qrCreateSignResponse", "qrEncodeImage")) {
            assertTrue(CitizenSdk::class.java.methods.none { it.name == removed })
        }
        assertNotNull(CitizenQrSigned::class.java.getMethod("getDocument"))
        assertTrue(CitizenQrSigned::class.java.methods.none { it.name == "getQrImage" })
        assertEquals(CitizenSdkOperation::class.java, CitizenSdk::class.java.getMethod("inspectWallets").returnType)
    }

    @Test
    fun `private authorization binds exactly one actual host operation and rejects late notification`() {
        val buffer = PrivateKeyReceiver()
        buffer.bind(7)
        val registered = mutableListOf<Long>()
        buffer.bindAuthenticationRegistry { registered.add(it); CitizenSdkErrorCode.OK.value }
        assertEquals(CitizenSdkErrorCode.INTEGRITY.value, buffer.authorizing(8, 19))
        assertEquals(CitizenSdkErrorCode.INTEGRITY.value, buffer.authorizing(7, 0))
        assertEquals(null, buffer.authenticationId())
        assertEquals(CitizenSdkErrorCode.OK.value, buffer.authorizing(7, 19))
        assertEquals(19L, buffer.authenticationId())
        assertEquals(CitizenSdkErrorCode.INTEGRITY.value, buffer.authorizing(7, 20))
        buffer.clear()
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, buffer.authorizing(7, 21))
        assertEquals(listOf(19L), registered)
    }

    @Test
    fun privateKeyResourcePublicEntryReturnsNoSecretUntilExplicitReveal() {
        val method = CitizenSdk::class.java.getMethod("openPrivateKey", ByteArray::class.java)
        assertEquals(java.util.concurrent.CompletableFuture::class.java, method.returnType)
        assertEquals(1, method.parameterCount)
        assertNotNull(CitizenSdkPrivateKey::class.java.getMethod("reveal"))
        assertNotNull(CitizenSdkPrivateKey::class.java.getMethod("getClosed"))
    }

    @Test
    fun receiverCopiesOnlyOnceWithoutMutatingBorrowedBufferAndClearsOwnedBytes() {
        val buffer = PrivateKeyReceiver()
        buffer.bind(7)
        val source = ByteBuffer.allocateDirect(32)
        repeat(32) { source.put(it, it.toByte()) }
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, buffer.receive(8, source))
        assertEquals(CitizenSdkErrorCode.INTEGRITY.value, buffer.receive(7, ByteBuffer.allocate(32)))
        assertEquals(CitizenSdkErrorCode.INTEGRITY.value, buffer.receive(7, ByteBuffer.allocateDirect(31)))
        assertEquals(CitizenSdkErrorCode.OK.value, buffer.receive(7, source))
        assertEquals(0, source.position())
        val copied = buffer.copyBytes()
        assertEquals((0..31).map(Int::toByte), copied.toList())
        copied[0] = 99
        assertEquals(0.toByte(), buffer.copyBytes()[0])
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, buffer.receive(7, source))
        buffer.clear()
        assertThrows(IllegalStateException::class.java) { buffer.copyBytes() }
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, buffer.receive(7, source))
        repeat(32) { source.put(it, 0) }
    }

    @Test
    fun `early private settlement retains a no secret notification until the view binds`() {
        val buffer = PrivateKeyReceiver()
        buffer.settled(9, CitizenSdkErrorCode.NOT_FOUND.value)
        buffer.bind(9)
        var notifications = 0
        buffer.listen { assertEquals(CitizenSdkErrorCode.NOT_FOUND.value, it); notifications += 1 }
        assertEquals(1, notifications)
        buffer.clear()
        assertThrows(IllegalStateException::class.java) { buffer.copyBytes() }
    }
    @Test
    fun `chain facade exposes one genesis and batch balance entry with bounded input`() {
        assertNotNull(CitizenSdk::class.java.getMethod("getGenesisHash"))
        assertNotNull(CitizenSdk::class.java.getMethod("getAccountBalances", List::class.java))
        for (count in listOf(0, 1, 1990)) InputLimits.requireBalanceAccountCount(count)
        for (count in listOf(-1, 1991)) {
            assertEquals(CitizenSdkErrorCode.INVALID_ARGUMENT, assertThrows(CitizenSdkException::class.java) {
                InputLimits.requireBalanceAccountCount(count)
            }.code)
        }
    }

    @Test
    fun inspectionResourcesHaveNoJavaSourceNativeHandleGetter() {
        for (type in listOf(CitizenWalletInspection::class.java, CitizenSdkPrivateKey::class.java)) {
            assertTrue(type.methods.filterNot { it.isSynthetic }.none { it.name.contains("handle", ignoreCase = true) })
        }
        assertNotNull(CitizenWalletInspection::class.java.getMethod("getState"))
        assertNotNull(CitizenWalletInspection::class.java.getMethod("release"))
    }

    @Test
    fun `wallet and signing are independent modules with one direct Sdk signing entry`() {
        assertEquals(listOf(1, 2, 4, 8, 16), listOf(CitizenSdkModules.WALLET,
            CitizenSdkModules.SIGNING, CitizenSdkModules.CHAIN, CitizenSdkModules.TRANSACTIONS,
            CitizenSdkModules.HISTORY))
        assertEquals(63, CitizenSdkModules.FULL)
        assertEquals(0, CitizenSdkModules.WALLET and CitizenSdkModules.SIGNING)
        val names = CitizenSdk::class.java.methods.map { it.name }
        assertTrue("getSigning" !in names)
        assertTrue("sign" in names && "beginSigning" in names)
        assertTrue("signWalletPayload" !in names)
        assertNotNull(CitizenSdk::class.java.getMethod("verify", ByteArray::class.java,
            ByteArray::class.java, ByteArray::class.java))
    }

    @Test
    fun `native facade enforces sign and wallet allocation boundaries`() {
        InputLimits.requireSignPayload(16 * 1024 * 1024)
        InputLimits.requireSignPayload(0)
        assertEquals(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            assertThrows(CitizenSdkException::class.java) {
                InputLimits.requireSignPayload(16 * 1024 * 1024 + 1)
            }.code,
        )
        InputLimits.requireWalletSecret("mnemonic", 1024)
        assertEquals(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            assertThrows(CitizenSdkException::class.java) {
                InputLimits.requireWalletSecret("mnemonic", 1025)
            }.code,
        )
        InputLimits.requireAddAccountIndices(intArrayOf(1, 1989, 1990, 19890604))
        for (indices in listOf(intArrayOf(0), intArrayOf(-1), intArrayOf(19890605), intArrayOf(8, 19890605))) {
            assertThrows(CitizenSdkException::class.java) { InputLimits.requireAddAccountIndices(indices) }
        }
        assertEquals(1990, InputLimits.MAX_COLD_WALLET_ACCOUNTS)
        assertEquals(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            assertThrows(CitizenSdkException::class.java) {
                InputLimits.requireAddAccountIndices(IntArray(1990) { 1 })
            }.code,
        )
        assertEquals(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            assertThrows(CitizenSdkException::class.java) {
                InputLimits.requireAddAccountIndices(intArrayOf(1, 1))
            }.code,
        )
        InputLimits.requireWalletAccountNameInput("x".repeat(128))
        assertEquals(
            CitizenSdkErrorCode.INVALID_ARGUMENT,
            assertThrows(CitizenSdkException::class.java) {
                InputLimits.requireWalletAccountNameInput("x".repeat(129))
            }.code,
        )
        assertThrows(IllegalArgumentException::class.java) {
            CitizenU128("1".repeat(40))
        }
    }

    @Test
    fun `public facade contains no native handle getter`() {
        val type = Class.forName("org.citizen.sdk.CitizenSdk", false, javaClass.classLoader)
        val names = type.methods.filterNot { it.isSynthetic }.map { it.name }
        assertTrue(type.methods.single { it.name == "ffiHandle" }.isSynthetic)
        assertTrue("start" in names)
        assertTrue("stop" in names)
        assertTrue("getTransactionHistory" in names)
        assertTrue("syncTransactionHistory" in names)
        assertTrue("getStorageKeysPaged" in names)
        assertTrue("callRuntimeApi" in names)
        assertTrue(names.none { it.contains("ApplicationKey") })
        assertTrue(names.none { it.contains("transferWithRemark", ignoreCase = true) })
        assertTrue(names.none { it.contains("handle", ignoreCase = true) })
        assertNotNull(CitizenSdkOperation::class.java.getMethod("cancel"))
    }
    // 验证JVM公开API准确保留u128无符号十进制值。 / Verify that the JVM public API accurately retains the unsigned decimal value of u128.
    @Test
    fun u128KeepsExactUnsignedDecimal() {
        val value = CitizenU128("340282366920938463463374607431768211455")
        assertEquals("340282366920938463463374607431768211455", value.decimal)
    }

    // 验证JVM操作的关联、取消及秘密入口边界。 / Verify the association, cancellation and secret entrance boundaries of JVM operations.
    @Test
    @Throws(Exception::class)
    fun operationExposesCorrelationAndCancelButNoCoreHandle() {
        val cancel = CitizenSdkOperation::class.java.getMethod("cancel")
        val operationId = CitizenSdkOperation::class.java.getMethod("getOperationId")
        assertNotNull(cancel)
        assertNotNull(operationId)
        assertTrue(Arrays.stream(CitizenSdkOperation::class.java.methods).noneMatch { method ->
            method.name.lowercase(Locale.getDefault()).contains("handle")
        })
    }

    @Test
    @Throws(Exception::class)
    fun secretAndHandleEntrypointsAreNotJavaSourceApi() {
        // 显式创建/导入接收有界输入是公开合同，不要求由SDK窗口收集。 / The explicit creation/import receiving bounded input is a public contract and does not require collection by the SDK window.
        assertNotNull(CitizenSdk::class.java.getMethod("importWallet", ByteArray::class.java, ByteArray::class.java))
        assertNotNull(CitizenSdk::class.java.getMethod("prepareWalletCreation", Int::class.javaPrimitiveType, ByteArray::class.java))
        assertNotNull(CitizenWalletInspection::class.java.getMethod("release"))
        val loader = ApiTest::class.java.classLoader
        val nativeOwner = Class.forName("org.citizen.sdk.internal.Bindings", false, loader)
        assertTrue(Arrays.stream(nativeOwner.declaredConstructors).allMatch { constructor ->
            Modifier.isPrivate(constructor.modifiers) || constructor.isSynthetic
        })
        val prepared = Class.forName("org.citizen.sdk.CitizenSdkPreparedWallet", false, loader)
        assertTrue(Arrays.stream(prepared.declaredConstructors).allMatch { constructor ->
            Modifier.isPrivate(constructor.modifiers) || constructor.isSynthetic
        })
        assertThrows(ClassNotFoundException::class.java) {
            Class.forName("org.citizen.sdk.ui.CitizenSdkWalletFlowCoordinator", false, loader)
        }
    }
}
