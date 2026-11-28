// 验证同功能SDK合同，保留原测试类、方法、断言和清理边界。

package org.citizen.sdk

import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import org.citizen.sdk.internal.Database
import org.citizen.sdk.internal.Vault
import org.citizen.sdk.internal.Host
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

// 验证硬件金库代际、密钥存在性、串行修改及主线程认证分派。



class VaultTest {

    /** 无活动代际、物理钥缺失和已退休都不能由封装隐式创建钥。 */
    @Test
    fun wrapNeverInitializesOrRebindsWalletGeneration() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/wrap-" + System.nanoTime())
        try {
            Host(context, storageRoot = directory).use { store ->
                val vault = Vault(context, store)
                val generation = ByteArray(16) { 61 }; val original = ByteArray(16) { 62 }
                val append = ByteArray(16) { 63 }
                val dek = java.nio.ByteBuffer.allocateDirect(32)
                fun rejected() {
                    val failure = runCatching { vault.wrapDek(0, generation, append, dek) }.exceptionOrNull()
                    assertTrue(failure is Vault.VaultFailure)
                    assertEquals(CitizenSdkErrorCode.KEY_INVALIDATED, (failure as Vault.VaultFailure).code)
                }
                rejected()
                assertTrue(!store.isGenerationActive(0, generation))
                assertTrue(store.ensureGeneration(0, generation, original))
                rejected()
                assertTrue(store.ensureGeneration(0, generation, original))
                assertTrue(!store.ensureGeneration(0, generation, append))
                store.retireGeneration(0, generation, append)
                rejected()
                assertTrue(!store.isGenerationActive(0, generation))
            }
        } finally { directory.deleteRecursively() }
    }

    /** 缺钥追加认证拒绝受理，不触发生物识别、不产生新代际。 */
    @Test
    fun addAuthorizationFailsBeforePromptWhenKeyIsMissing() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/add-" + System.nanoTime())
        try {
            Host(context, storageRoot = directory).use { store ->
                val vault = Vault(context, store)
                val generation = ByteArray(16) { 41 }
                val failure = runCatching {
                    vault.authorizeAddAccounts(1, 0, generation, ByteArray(16) { 42 }) {
                        throw AssertionError("拒绝前不得受理完成回调")
                    }
                }.exceptionOrNull()
                assertTrue(failure is Vault.VaultFailure)
                assertEquals(CitizenSdkErrorCode.KEY_INVALIDATED, (failure as Vault.VaultFailure).code)
                assertTrue(!store.isGenerationActive(0, generation))
            }
        } finally { directory.deleteRecursively() }
    }

    @Test
    fun physicalKeyPresenceRejectsUnknownSdkAliases() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/aliases-" + System.nanoTime())
        try {
            Host(context, storageRoot = directory).use { store ->
                val vault = Vault(context, store)
                val first = "citizensdk_wallet_first"; val second = "citizensdk_wallet_second"
                val known = mapOf(first to 0, second to -1) // -1只承载u32最大值的位，不改变系统别名。
                assertTrue(!vault.walletKeyPresent(0, known, emptyList()))
                assertTrue(!vault.walletKeyPresent(0, known, listOf(second)))
                assertTrue(vault.walletKeyPresent(-1, known, listOf(second)))
                assertTrue(vault.walletKeyPresent(0, known, listOf(first)))
                assertTrue(runCatching { vault.walletKeyPresent(0, known, listOf("citizensdk_wallet_unknown")) }.isFailure)
                assertTrue(runCatching { vault.walletKeyPresent(0, known, List(65537) { first }) }.isFailure)
                assertTrue(!vault.walletKeyPresent(0, known, listOf("another-product")))
            }
        } finally { directory.deleteRecursively() }
    }

    @Test
    fun vaultMutationLockSerializesIndependentStores() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/lock-${System.nanoTime()}")
        try {
            Host(context, storageRoot = directory).use { first ->
                Host(context, storageRoot = directory).use { second ->
                    val entered = CountDownLatch(1)
                    val release = CountDownLatch(1)
                    val finished = CountDownLatch(1)
                    val owner = Thread {
                        first.withVaultLock {
                            entered.countDown()
                            check(release.await(2, TimeUnit.SECONDS))
                        }
                    }
                    owner.start()
                    assertTrue(entered.await(2, TimeUnit.SECONDS))
                    val waiter = Thread { second.withVaultLock { finished.countDown() } }
                    waiter.start()
                    assertTrue(!finished.await(100, TimeUnit.MILLISECONDS))
                    release.countDown()
                    assertTrue(finished.await(2, TimeUnit.SECONDS))
                    owner.join(2_000)
                    waiter.join(2_000)
                    assertTrue(!owner.isAlive && !waiter.isAlive)
                }
            }
        } finally { directory.deleteRecursively() }
    }

    @Test
    fun rustWorkerAuthenticationDispatchReachesAndroidMainLooper() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/dispatch-${System.nanoTime()}")
        try {
            Host(context, storageRoot = directory).use { store ->
                val vault = Vault(context, store)
                val completed = CountDownLatch(1)
                val actual = AtomicReference<Looper>()
                val worker = Thread {
                    vault.dispatchAuthentication {
                        actual.set(Looper.myLooper())
                        completed.countDown()
                    }
                }
                worker.start()
                worker.join()
                assertTrue(completed.await(2, TimeUnit.SECONDS))
                assertEquals(Looper.getMainLooper(), actual.get())
            }
        } finally { directory.deleteRecursively() }
    }

    @Test
    fun deviceReportsStableFailClosedVaultAvailability() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/secure-${System.nanoTime()}")
        Host(context, storageRoot = directory).use { store ->
            val availability = Vault(context, store).availability()
            assertTrue(availability in 1..4)
        }
    }
}

// 验证SQLite类型绑定、事务回滚和重开后的持久记录。



class StoreTest {

    @Test
    fun sqliteResourceBindsTypedValuesAndRollsBack() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/sqlite-" + System.nanoTime())
        try { Database(directory).use { db ->
            db.acquire()
            try {
                db.execute("CREATE TABLE resource(row_index INTEGER, row_data BLOB)", emptyArray())
                db.begin()
                db.execute("INSERT INTO resource VALUES(?, ?)", arrayOf(1L, byteArrayOf(2)))
                db.end(false)
                db.cursor("SELECT count(*) FROM resource", emptyArray()).use { assertTrue(it.moveToFirst()); assertEquals(0L, it.getLong(0)) }
                assertTrue(runCatching { db.cursor("SELECT * FROM missing", emptyArray()).use { it.moveToFirst() } }.isFailure)
            } finally { db.release() }
        } } finally { directory.deleteRecursively() }
    }

    /** 真实系统连接，检查实际WAL模式、等待预算恢复及事务内失败。 */
    @Test
    fun walVerifiesModeRestoresTimeoutAndRejectsTransactionSwitch() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/wal-" + System.nanoTime())
        try { Database(directory).use { db ->
            db.acquire()
            try {
                db.execute("CREATE TABLE probe(item_value INTEGER)", emptyArray())
                db.cursor("PRAGMA busy_timeout=10", emptyArray()).use { assertTrue(it.moveToFirst()) }
                db.begin()
                val failure = runCatching { db.wal() }.exceptionOrNull()
                assertTrue(failure is IllegalStateException)
                db.execute("INSERT INTO probe VALUES(7)", emptyArray())
                db.end(false)
                db.wal()
                db.cursor("PRAGMA journal_mode", emptyArray()).use { assertTrue(it.moveToFirst()); assertEquals("wal", it.getString(0)) }
                db.cursor("PRAGMA busy_timeout", emptyArray()).use { assertTrue(it.moveToFirst()); assertEquals(10L, it.getLong(0)) }
                db.cursor("SELECT count(*) FROM probe", emptyArray()).use { assertTrue(it.moveToFirst()); assertEquals(0L, it.getLong(0)) }
            } finally { db.release() }
        } } finally { directory.deleteRecursively() }
    }

    /** 同一系统SQLite连接提交、关闭和重开；仅拥有本测试临时目录。 */
    @Test
    fun committedRowsSurviveReopen() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val directory = File(context.noBackupFilesDir, "citizensdk-test/reopen-" + System.nanoTime())
        try {
            Database(directory).use { db ->
                db.acquire()
                try {
                    db.execute("CREATE TABLE resource(row_index INTEGER, row_data BLOB)", emptyArray())
                    db.begin()
                    repeat(32) { db.execute("INSERT INTO resource VALUES(?, ?)", arrayOf(it.toLong(), byteArrayOf(2))) }
                    db.end(true)
                } finally { db.release() }
            }
            Database(directory).use { db ->
                db.acquire()
                try { db.cursor("SELECT count(*) FROM resource", emptyArray()).use { assertTrue(it.moveToFirst()); assertEquals(32L, it.getLong(0)) } }
                finally { db.release() }
            }
        } finally { directory.deleteRecursively() }
    }

}
