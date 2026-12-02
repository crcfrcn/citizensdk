// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.

@file:kotlin.jvm.JvmSynthetic

package org.citizen.sdk.internal

import android.content.Context
import androidx.fragment.app.FragmentActivity
import java.io.File
import java.io.FileNotFoundException
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean
import org.citizen.sdk.CitizenSdkErrorCode
import org.citizen.sdk.CitizenSdkModules

// 定位Android安装包内的链资产和正式SDK资源。 / Locate the chain assets and official SDK resources in the Android installation package.



internal object Assets {
    private val prefixes = listOf("chains", "flutter_assets/packages/citizen_sdk/chains", "packages/citizen_sdk/chains")
    fun load(context: Context, countryCode: String): ByteArray {
        require(Regex("[A-Z]{2}").matches(countryCode)) { "invalid country code" }
        val name = "citizenchain-" + countryCode.lowercase(java.util.Locale.ROOT) + ".json"
        for (prefix in prefixes) {
            try { return context.assets.open("$prefix/$name").use { input -> input.readBytes().also {
                require(it.isNotEmpty() && it.size <= 16 * 1024 * 1024) { "invalid country file size" }
            } } } catch (_: FileNotFoundException) { }
        }
        throw FileNotFoundException("CitizenSDK country file is missing: $countryCode")
    }
}

// 向Core提供Android存储和金库宿主服务，并维持请求线程边界。 / Provide Android storage and vault host services to Core while preserving request thread boundaries.




/** JNI 私有宿主：按模块延迟创建类型化存储和 KEK/DEK 金库，关闭只释放已创建资源。 / Private JNI host: lazily create typed storage and the KEK/DEK vault by module; closure releases only resources that were created. */
internal class Host(context: Context, private val modules: Int = CitizenSdkModules.FULL, private val storageRoot: File? = null, network: org.citizen.sdk.CitizenNetwork? = null) : AutoCloseable {
    private val closed = AtomicBoolean(false)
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

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        if (vaultDelegate.isInitialized()) vault.setReadinessListener(null)
        val publicFailure = runCatching { if (databaseDelegate.isInitialized()) database.close() }.exceptionOrNull()
        val secureFailure = runCatching { if (secureDatabaseDelegate.isInitialized()) secureDatabase.close() }.exceptionOrNull()
        if (publicFailure == null && secureFailure == null && storageLease != 0L) Bindings.nativeStorageClose(storageLease)
        when {
            publicFailure != null -> {
                if (secureFailure != null) publicFailure.addSuppressed(secureFailure)
                throw publicFailure
            }
            secureFailure != null -> throw secureFailure
        }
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
