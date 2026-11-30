// 验证同功能SDK合同，保留原测试类、方法、断言和清理边界。 / Verify the SDK contract with the same function, and retain the original test class, method, assertions and clean-up boundaries.

package org.citizen.sdk

import androidx.test.core.app.ApplicationProvider
import java.nio.ByteBuffer
import org.citizen.sdk.internal.SensitiveBytes
import org.junit.Assert.*
import org.junit.Test

// 验证秘密接收撤销、迟到交付及受控输入和恢复资源释放。 / Verify secret-receiver revocation, late delivery, and release of controlled input and recovery resources.



/** 只检查SDK实际拥有的副本；宿主String/Editable及窗口安全策略属于App。 / Only check the copy actually owned by the SDK; the host String/Editable and window security policy belong to the App. */
class SecretTest {
    @Test
    fun receiverRevocationRejectsLateDeliveryAndExposesNoDrawingSurface() {
        val receiver = PrivateKeyReceiver()
        receiver.bind(7)
        val source = ByteBuffer.allocateDirect(32)
        repeat(32) { source.put(it, it.toByte()) }
        assertEquals(CitizenSdkErrorCode.OK.value, receiver.receive(7, source))
        val copy = receiver.copyBytes()
        assertEquals(0, source.position())
        receiver.clear()
        assertThrows(IllegalStateException::class.java) { receiver.copyBytes() }
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, receiver.receive(7, source))
        copy.fill(0)
        repeat(32) { source.put(it, 0) }
    }

    @Test
    fun recoveryReleaseAndInputBoundsUseOriginalSensitiveOwners() {
        val input = "synthetic display".toByteArray()
        val phrase = CitizenSdkRecoveryPhrase.create(input)
        assertTrue(input.all { it == 0.toByte() })
        phrase.useCharacters { assertTrue(it.isReadOnly) }
        phrase.close(); phrase.close()
        assertThrows(IllegalStateException::class.java) { phrase.useCharacters { } }
        SensitiveBytes.utf8("a".repeat(1024)).use { assertEquals(1024, it.size) }
        assertThrows(CitizenSdkException::class.java) { SensitiveBytes.utf8("a".repeat(1025)) }
    }
}

// 验证真实Core钱包输入原因、公开词表及派生序号边界。 / Verify the real Core wallet input reason, public word list and derived serial number boundary.



/** 直接调用真实Core纯校验，不创建/导入钱包，不把App输入编辑规则放回SDK。 / Directly call the real Core pure verification, do not create/import the wallet, and do not put the App input editing rules back into the SDK. */
class InputTest {
    @Test
    fun actualCoreInputReasonsAndPublicWordListNeedNoSdkUi() {
        val sdk = CitizenSdk.open(ApplicationProvider.getApplicationContext(), modules = CitizenSdkModules.QR)
        try {
            assertEquals(CitizenWalletInputReason.VALID, sdk.validateWalletPassword(byteArrayOf()).reason)
            assertEquals(CitizenWalletInputReason.VALID, sdk.validateWalletPassword("abcdef".toByteArray()).reason)
            assertEquals(CitizenWalletInputReason.PASSWORD_LENGTH, sdk.validateWalletPassword("abcde".toByteArray()).reason)
            assertEquals(CitizenWalletInputReason.INPUT_TOO_LONG, sdk.validateWalletPassword(ByteArray(1025)).reason)
            assertEquals(listOf("abandon"), sdk.walletWordSuggestions("aban".toByteArray()))
            // BIP39公开全零熵向量，只校验，不生成、存储或签名。 / BIP39 publishes all-zero entropy vectors, only checks, does not generate, store or sign.
            for ((count, checksum) in listOf(12 to "about", 18 to "agent", 24 to "art")) {
                val phrase = (List(count - 1) { "abandon" } + checksum).joinToString(" ").toByteArray()
                try {
                    assertEquals(CitizenWalletInputReason.VALID, sdk.validateWalletMnemonic(phrase, count).reason)
                    assertThrows(IllegalArgumentException::class.java) { sdk.validateWalletMnemonic(phrase, 15) }
                } finally { phrase.fill(0) }
            }
        } finally { sdk.close() }
    }

    @Test
    fun explicitIndicesAreBoundedAndNextIndexIsNotAssignedByUi() {
        InputLimits.requireAddAccountIndices(intArrayOf(1, 1989, 1990, 19890604))
        for (indices in listOf(intArrayOf(0), intArrayOf(19890605), intArrayOf(1, 1), IntArray(1990) { 1 })) {
            assertThrows(CitizenSdkException::class.java) { InputLimits.requireAddAccountIndices(indices) }
        }
    }
}
