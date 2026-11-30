// 验证同功能SDK合同，保留原测试类、方法、断言和清理边界。 / Verify the SDK contract with the same function, and retain the original test class, method, assertions and clean-up boundaries.

package org.citizen.sdk

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import org.citizen.sdk.internal.RequestRouter
import org.citizen.sdk.internal.CoreResult
import org.junit.Assert.*
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

// 验证钱包准备消费、恢复词释放及私钥一次性交付所有权。 / Verify consumption of wallet preparations, release of recovery words, and ownership of one-time private-key delivery.



class PreparedTest {
    @Test
    fun `accepted commit consumes preparation even if later completion fails`() {
        val ownership = PreparedOwnership()
        assertEquals(7L, ownership.consume { 7L })
        assertThrows(IllegalStateException::class.java) { ownership.consume { 8L } }
        assertEquals(PreparedReleaseStatus.TERMINAL, ownership.release {
            error("accepted Core preparation must not be released twice")
        })
    }

    @Test
    fun `recovery release is idempotent and cannot export after close`() {
        val phrase = CitizenSdkRecoveryPhrase.create("synthetic display".toByteArray())
        val copy = phrase.copyBytes()
        assertEquals("synthetic display", copy.toString(Charsets.UTF_8))
        copy.fill(0)
        assertEquals("CitizenSdkRecoveryPhrase(<redacted>)", phrase.toString())
        phrase.close()
        phrase.close()
        assertThrows(IllegalStateException::class.java) { phrase.copyBytes() }
        assertThrows(IllegalStateException::class.java) { phrase.useCharacters { it.remaining() } }
    }

    @Test
    fun `private key receiver rejects foreign repeated and late delivery`() {
        val receiver = PrivateKeyReceiver()
        receiver.bind(7)
        val bytes = java.nio.ByteBuffer.allocateDirect(32)
        repeat(32) { bytes.put(it.toByte()) }
        bytes.flip()
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, receiver.receive(8, bytes))
        assertEquals(CitizenSdkErrorCode.OK.value, receiver.receive(7, bytes))
        val copy = receiver.copyBytes()
        assertArrayEquals(ByteArray(32) { it.toByte() }, copy)
        copy.fill(0)
        bytes.position(0)
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, receiver.receive(7, bytes))
        receiver.clear()
        assertThrows(IllegalStateException::class.java) { receiver.copyBytes() }
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, receiver.receive(7, bytes))
        bytes.clear()
        repeat(32) { bytes.put(0) }
    }

    @Test
    fun `private key authorization is bound once to the actual host operation`() {
        val receiver = PrivateKeyReceiver()
        receiver.bind(9)
        val ids = mutableListOf<Long>()
        receiver.bindAuthenticationRegistry { id -> ids += id; CitizenSdkErrorCode.OK.value }
        assertEquals(CitizenSdkErrorCode.INTEGRITY.value, receiver.authorizing(10, 12))
        assertEquals(CitizenSdkErrorCode.OK.value, receiver.authorizing(9, 12))
        assertEquals(listOf(12L), ids)
        assertEquals(12L, receiver.authenticationId())
        assertEquals(CitizenSdkErrorCode.INTEGRITY.value, receiver.authorizing(9, 13))
        receiver.clear()
        assertEquals(CitizenSdkErrorCode.CANCELLED.value, receiver.authorizing(9, 14))
    }

    @Test
    fun `recovery phrase takes ownership and clears caller buffer`() {
        val input = "alpha beta gamma".toByteArray()
        val phrase = CitizenSdkRecoveryPhrase.create(input)
        assertArrayEquals(ByteArray(input.size), input)
        phrase.useCharacters { chars -> assertEquals("alpha beta gamma", chars.toString()) }
        phrase.close()
    }

    @Test
    fun `prepared release failure restores ownership for exact retry`() {
        val ownership = PreparedOwnership()
        var attempts = 0
        assertThrows(IllegalStateException::class.java) {
            ownership.release {
                attempts += 1
                throw IllegalStateException("release rejected")
            }
        }
        assertFalse(ownership.isConsumed())
        assertEquals(
            PreparedReleaseStatus.TERMINAL,
            ownership.release { attempts += 1 },
        )
        assertTrue(ownership.isConsumed())
        assertEquals(2, attempts)
        ownership.release { attempts += 1 }
        assertEquals(2, attempts)
    }

    @Test
    fun `concurrent release in progress never clears retry ownership`() {
        val ownership = PreparedOwnership()
        val entered = CountDownLatch(1)
        val resume = CountDownLatch(1)
        val failure = AtomicReference<Throwable?>()
        val first = thread {
            try {
                ownership.release {
                    entered.countDown()
                    resume.await(1, TimeUnit.SECONDS)
                    throw IllegalStateException("release rejected")
                }
            } catch (error: Throwable) {
                failure.set(error)
            }
        }
        assertTrue(entered.await(1, TimeUnit.SECONDS))
        assertEquals(
            PreparedReleaseStatus.IN_PROGRESS,
            ownership.release { error("must not run a concurrent release") },
        )
        resume.countDown()
        first.join()
        assertTrue(failure.get() is IllegalStateException)
        assertFalse(ownership.isConsumed())
        assertEquals(
            PreparedReleaseStatus.TERMINAL,
            ownership.release { },
        )
    }

    @Test
    fun `release cannot clear owner while commit is still settling`() {
        val ownership = PreparedOwnership()
        val entered = CountDownLatch(1)
        val resume = CountDownLatch(1)
        val failure = AtomicReference<Throwable?>()
        val commit = thread {
            try {
                ownership.consume<Unit> {
                    entered.countDown()
                    resume.await(1, TimeUnit.SECONDS)
                    throw IllegalStateException("commit rejected")
                }
            } catch (error: Throwable) {
                failure.set(error)
            }
        }
        assertTrue(entered.await(1, TimeUnit.SECONDS))
        assertEquals(
            PreparedReleaseStatus.IN_PROGRESS,
            ownership.release { error("must not release during commit") },
        )
        resume.countDown()
        commit.join()
        assertTrue(failure.get() is IllegalStateException)
        assertFalse(ownership.isConsumed())
        assertEquals(
            PreparedReleaseStatus.TERMINAL,
            ownership.release { },
        )
    }
}

// 验证取消等待Core真实终态，且早到或丢弃结果只释放一次引用。 / Verify and cancel the waiting for the real final state of Core, and only release the reference once to arrive early or discard the result.

class CancelTest {
 @Test fun cancellationWaitsForActualCoreTerminal(){
  val cancelled=mutableListOf<Long>();var released=0
  val router=RequestRouter{cancelled+=it;true}
  val operation=router.submitOperation({71L}){check(it.value===Unit);Unit}
  assertEquals("71",operation.operationId);assertTrue(operation.cancel());assertEquals(listOf(71L),cancelled);assertFalse(operation.future.isDone)
  assertFalse(router.cancel("071"));assertThrows(CitizenSdkException::class.java){router.requireIdle()}
  router.onCompletion(71,Result.success(CoreResult(9,Unit){keep->assertFalse(keep);released++}))
  operation.future.join();assertEquals(1,released);assertFalse(operation.cancel());router.requireIdle();router.close()
 }
 @Test fun onlyActualCoreCancellationCompletesAsCancelled(){
  val router=RequestRouter{true};val operation=router.submitOperation({72L}){Unit}
  router.onCompletion(72,Result.failure(CitizenSdkException(CitizenSdkErrorCode.CANCELLED,"cancelled")))
  assertTrue(operation.future.isCompletedExceptionally);router.requireIdle();router.close()
 }
 @Test fun earlyTerminalKeepsActualCReferenceUntilAdmissionReturns(){
  var released=0;val router=RequestRouter{false}
  val operation=router.submitOperation({router.onCompletion(73,Result.success(CoreResult(10,Unit){released++}));assertEquals(0,released);73L}){it.value}
  assertEquals("73",operation.operationId);assertEquals(Unit,operation.future.join());assertEquals(1,released);router.requireIdle();router.close()
 }
 @Test fun discardedAndFailedConsumerReleaseExactlyOneCReference(){
  var released=0;val router=RequestRouter{false}
  val cancelled=router.submitOperation({74L}){error("cancelled consumer decoded")};cancelled.future.cancel(false)
  router.onCompletion(74,Result.success(CoreResult(11,Unit){released++}));assertEquals(1,released)
  val failed=router.submitOperation({75L}){error("decode rejected")};router.onCompletion(75,Result.success(CoreResult(12,Unit){released++}));assertTrue(failed.future.isCompletedExceptionally);assertEquals(2,released)
  router.onCompletion(999,Result.success(CoreResult(13,Unit){released++}));assertEquals(3,released);router.requireIdle();router.close()
 }
}
