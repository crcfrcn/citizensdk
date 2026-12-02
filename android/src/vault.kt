// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.

@file:kotlin.jvm.JvmSynthetic

package org.citizen.sdk.internal

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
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
import org.citizen.sdk.CitizenSdkErrorCode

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
            if (!hasWalletKek(walletIndex, generation)) {
                throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK is unavailable")
            }
            val host = (if (privateKeyView) boundActivity else activities.currentResumed())
                ?: throw VaultFailure(CitizenSdkErrorCode.AUTHENTICATION_REQUIRED, "no foreground wallet activity")
            val alias = RecordKey.hardwareAlias(walletIndex, generation, secureStore.keyNamespace)
            val privateKey = keyStore().getKey(alias, null) as? PrivateKey
                ?: throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK is unavailable")
            val cipher = try {
                Cipher.getInstance(RSA_TRANSFORM).apply {
                    init(Cipher.DECRYPT_MODE, privateKey, oaepSpec())
                }
            } catch (error: KeyPermanentlyInvalidatedException) {
                throw VaultFailure(CitizenSdkErrorCode.KEY_INVALIDATED, "wallet KEK was invalidated", error)
            }

            // Rust worker 只准备密码学对象；Fragment、prompt 创建/启动/取消全部回主线程。 / Rust worker only prepares cryptographic objects; Fragment and prompt create/start/cancel all back to the main thread.
            dispatchAuthentication {
                var prompt: BiometricPrompt? = null
                var observer: DefaultLifecycleObserver? = null
                var cancel: (() -> Unit)? = null
                val accepted = VaultOperation(plaintextDekOut, wrappedDek) { code ->
                    observer?.let { host.lifecycle.removeObserver(it) }
                    cancel?.let { prompts[host]?.remove(it) }
                    if (prompts[host]?.isEmpty() == true) prompts.remove(host)
                    authenticationOperations.remove(hostOperationId)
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
                            accepted.finish { mapAuthenticationError(errorCode) }
                        }

                        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                            accepted.finish {
                                try {
                                    val authenticated = result.cryptoObject?.cipher
                                        ?: throw VaultFailure(CitizenSdkErrorCode.INTEGRITY, "biometric cipher is missing")
                                    val written = authenticated.doFinal(ByteBuffer.wrap(wrappedDek), plaintextDekOut.duplicate())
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
                    prompt!!.authenticate(promptInfo, BiometricPrompt.CryptoObject(cipher))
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
