// 归并同功能Android SDK声明与实现，保持原包、JVM接口和资源生命周期。 / Merge the declaration and implementation of Android SDK with the same function, and maintain the original package, JVM interface and resource lifecycle.

package org.citizen.sdk

import org.citizen.sdk.internal.Bindings

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.view.Surface
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import java.util.UUID
import java.util.concurrent.CompletableFuture
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import org.citizen.sdk.CitizenSdk
import org.json.JSONObject

// 表示二维码内容、审阅、授权和签名载荷的受控公开资源。 / Controlled public resources indicating QR code content, review, authorization and signature payload.




/** 仅保存规范输入字段；短键、Base64、随机编号和协议校验只由Core处理。 / Only save the specification input fields; short keys, Base64, random numbers and protocol verification are only processed by Core. */
class CitizenQrContent internal constructor(internal val inputJson: String) {
    companion object {
        private fun content(vararg fields: Pair<String, Any?>) =
            CitizenQrContent(JSONObject(fields.associate { it.first to (it.second ?: JSONObject.NULL) }).toString())
        private fun hex(bytes: ByteArray) = "0x" + bytes.joinToString("") { (it.toInt() and 255).toString(16).padStart(2, '0') }
        fun signRequest(action: Int, signerAccountId: String?, reviewPayload: ByteArray, expiresAt: ULong,
                        requestId: String? = null, requestIdPrefix: String = "") =
            content("kind" to 1, "request_id" to requestId, "request_id_prefix" to requestIdPrefix,
                "expires_at" to expiresAt.toString(), "action" to action, "signer_account_id" to signerAccountId,
                "review_payload" to hex(reviewPayload))
        fun signResponse(requestId: String, expiresAt: ULong, signerAccountId: String, signature: ByteArray,
                         currentAccountId: String? = null, currentAccountSignature: ByteArray? = null) =
            content("kind" to 2, "request_id" to requestId, "expires_at" to expiresAt.toString(),
                "signer_account_id" to signerAccountId, "signature" to hex(signature),
                "current_account_id" to currentAccountId, "current_account_signature" to currentAccountSignature?.let(::hex))
        fun userContact(cidNumber: String, accountId: String) =
            content("kind" to 3, "cid_number" to cidNumber, "account_id" to accountId)
        fun userTransfer(requestId: String, expiresAt: ULong, accountId: String, amount: String,
                         symbol: String, memo: String, bankCidNumber: String) =
            content("kind" to 4, "request_id" to requestId, "expires_at" to expiresAt.toString(),
                "account_id" to accountId, "amount" to amount, "symbol" to symbol, "memo" to memo, "bank_cid_number" to bankCidNumber)
    }
}

enum class CitizenQrAuthorizationReason { VALID, INVALID_TEMPLATE, INVALID_ACCOUNT_ID, SAME_ACCOUNT }

/** Core返回的纯准备事实；不是设备授权或链上资格证明。 / The pure preparation fact returned by Core; not the device authorization or on-chain qualification certificate. */
class CitizenQrAuthorization private constructor(
    val reason: CitizenQrAuthorizationReason, val genesisHash: String?, val cidNumber: String?,
    val currentAccountId: String?, val expectedBindingRevision: ULong?, val expiresAt: ULong?,
    private val materialized: ByteArray?, internal val coreJson: String,
) {
    val materializedPayload: ByteArray? get() = materialized?.clone()
    internal companion object {
        fun parse(json: String): CitizenQrAuthorization = CitizenQrDocument.projection {
            with(CitizenQrDocument) {
                val v = objectValue(json)
                val keys = setOf("reason", "genesis_hash", "cid_number", "current_account_id",
                    "expected_binding_revision", "expires_at", "materialized_payload")
                check(v.keys().asSequence().toSet() == keys)
                val reason = CitizenQrAuthorizationReason.entries[v.getInt("reason")]
                if (reason != CitizenQrAuthorizationReason.VALID) {
                    check(keys.filter { it != "reason" }.all { v.isNull(it) })
                    CitizenQrAuthorization(reason, null, null, null, null, null, null, json)
                } else {
                    val hex = v.hex("materialized_payload").drop(2)
                    check(hex.isNotEmpty() && hex.length <= 3840)
                    val bytes = ByteArray(hex.length / 2) { hex.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
                    CitizenQrAuthorization(reason, v.hex("genesis_hash", 32), v.text("cid_number"),
                        if (v.isNull("current_account_id")) null else v.hex("current_account_id", 32),
                        v.text("expected_binding_revision").toULong(), v.text("expires_at").toULong(), bytes, json)
                }
            }
        }
    }
}

/** 不在绑定层实现哈希或SCALE；只把六种原输入投影给Rust。 / Hash or SCALE is not implemented in the binding layer; only six original inputs are projected to Rust. */
class CitizenSigningPayload internal constructor(internal val kind: Int, internal val fieldsJson: String, bytes: ByteArray) {
    private val bytes = bytes.clone()
    internal fun payloadBytes() = bytes.clone()
    companion object {
        private fun hex(bytes: ByteArray) = "0x" + bytes.joinToString("") { (it.toInt() and 255).toString(16).padStart(2, '0') }
        fun message(opTag: Int, scalePayload: ByteArray) = CitizenSigningPayload(1, JSONObject(mapOf("op_tag" to opTag)).toString(), scalePayload)
        fun binaryPrefix(opTag: Int) = CitizenSigningPayload(2, JSONObject(mapOf("op_tag" to opTag)).toString(), byteArrayOf())
        fun roleAccess(cidNumber: String, institutionCode: ByteArray, kind: Int, signerPublicKey: ByteArray, timestamp: ULong, nonce: ByteArray) =
            CitizenSigningPayload(3, JSONObject(mapOf("cid_number" to cidNumber, "institution_code" to hex(institutionCode),
                "kind" to kind, "signer_public_key" to hex(signerPublicKey), "timestamp" to timestamp.toString(), "nonce" to hex(nonce))).toString(), byteArrayOf())
        fun clearingDecrypt(cidNumber: String, signerPublicKey: ByteArray, timestamp: ULong, nonce: ByteArray) =
            CitizenSigningPayload(4, JSONObject(mapOf("cid_number" to cidNumber, "signer_public_key" to hex(signerPublicKey),
                "timestamp" to timestamp.toString(), "nonce" to hex(nonce))).toString(), byteArrayOf())
        fun scaleString(value: String) = CitizenSigningPayload(5, "{}", value.toByteArray(Charsets.UTF_8))
        fun u64Le(value: ULong) = CitizenSigningPayload(6, JSONObject(mapOf("value" to value.toString())).toString(), byteArrayOf())
    }
}
enum class CitizenQrScanPurpose(val value: Int) {
    COLD_ACCOUNT_IMPORT(1), TRANSFER_RECIPIENT(2), CONTACT(3), EXTERNAL_SIGNATURE(4),
    SIGNING_REQUEST(5), GENERAL_SCAN(7), ACCOUNT_TARGET(8),
}

class CitizenQrScanResult private constructor(val purpose: CitizenQrScanPurpose, val document: CitizenQrDocument) {
    val canonicalText: String get() = document.canonicalText
    internal companion object {
        fun forPurpose(document: CitizenQrDocument, purpose: CitizenQrScanPurpose): CitizenQrScanResult {
            // 允许集来自Core投影；绑定不维护自己的kind表，宿主也不能放宽冷导入。 / Allow the set to come from Core projection; the binding does not maintain its own kind table, and the host cannot relax the cold import.
            if (document.scanPurposeMask and (1 shl (purpose.value - 1)) == 0) {
                throw CitizenSdkException(CitizenSdkErrorCode.INVALID_ARGUMENT, "QR code does not match scan purpose")
            }
            return CitizenQrScanResult(purpose, document)
        }
    }
}

/** Rust 唯一解析结果；公开结构不暴露可注入签名或内部审阅凭证。 / Rust unique analysis results; the public structure does not reveal signatures that can be injected or internal review credentials. */
class CitizenQrDocument internal constructor(
    val kind: Int,
    val canonicalText: String,
    val content: Content,
    val signRequest: String?,
    @get:JvmSynthetic internal val coreJson: String,
    @get:JvmSynthetic internal val scanPurposeMask: Int,
) {

    sealed class Content {
        data class SignRequest(val requestId: String, val expiresAt: Long, val action: Int,
            val signerAccountId: String?, val reviewPayload: String, val algorithmHint: Int = 0) : Content()
        data class SignResponse(val requestId: String, val expiresAt: Long,
            val signerAccountId: String, val signature: String,
            val currentAccountId: String? = null, val currentAccountSignature: String? = null) : Content()
        data class AccountId(val accountId: String) : Content()
        data class UserContact(val cidNumber: String, val accountId: String) : Content()
        data class UserTransfer(val requestId: String, val expiresAt: Long, val accountId: String,
            val amount: String, val symbol: String, val memo: String, val bankCidNumber: String) : Content()
    }
    val algorithmHint: Int? get() = (content as? Content.SignRequest)?.algorithmHint

    internal companion object {
        fun parse(json: String): CitizenQrDocument = projection {
            val value = objectValue(json)
            val kind = value.getInt("kind")
            val canonical = value.text("canonical_text").also { check(it.toByteArray(Charsets.UTF_8).size in 1..(2 * 1024 * 1024)) }
            val content = when (kind) {
                1 -> Content.SignRequest(value.text("request_id"), value.expiration(),
                    value.getInt("action").also { check(it in 0..65535) },
                    if (value.isNull("signer_account_id")) null else value.hex("signer_account_id", 32), value.hex("review_payload"),
                    value.getInt("algorithm_hint").also { check(it in 0..2) })
                2 -> Content.SignResponse(value.text("request_id"), value.expiration(),
                    value.hex("signer_account_id", 32), value.hex("signature").also { check(it.length == 130 || it.length == 10524) },
                    if (value.isNull("current_account_id")) null else value.hex("current_account_id", 32),
                    if (value.isNull("current_account_signature")) null else value.hex("current_account_signature", 64)).also {
                        check(value.has("current_account_id") && value.has("current_account_signature"))
                        check((it.currentAccountId == null) == (it.currentAccountSignature == null))
                    }
                3 -> Content.UserContact(value.text("cid_number"), value.hex("account_id", 32))
                4 -> Content.UserTransfer(value.text("request_id"), value.expiration(), value.hex("account_id", 32),
                    value.text("amount"), value.text("symbol"), value.text("memo"), value.text("bank_cid_number"))
                5 -> Content.AccountId(value.hex("account_id", 32))
                else -> error("unsupported Core QR kind")
            }
            val mask = value.getInt("scan_purpose_mask").also { check(it in 1..255) }
            CitizenQrDocument(kind, canonical, content, if (value.has("sign_request")) value.text("sign_request") else null, json, mask)
        }
        fun objectValue(json: String): JSONObject {
            check(json.toByteArray(Charsets.UTF_8).size in 1..(6 * 1024 * 1024))
            return JSONObject(json)
        }
        fun JSONObject.text(key: String): String = get(key).let { check(it is String); it }
        fun JSONObject.unsigned(key: String): String = get(key).let {
            check(it is Number); it.toString().also { number -> check(number.toULongOrNull() != null) }
        }
        fun JSONObject.expiration(): Long = get("expires_at").let {
            // Core 统一为正 i64，拒绝 Double 和字符串，禁止平台自行舍入时间。 / Core is unified to positive i64, rejects Double and strings, and prohibits the platform from rounding the time by itself.
            check(it is Long || it is Int)
            (it as Number).toLong().also { expiration -> check(expiration > 0) }
        }
        fun JSONObject.hex(key: String, count: Int? = null): String = text(key).also {
            check(it.startsWith("0x") && it.length % 2 == 0 && it.drop(2).all { char -> char in '0'..'9' || char in 'a'..'f' })
            if (count != null) check(it.length == 2 + 2 * count)
        }
        fun <T> projection(body: () -> T): T = try { body() } catch (error: Throwable) {
            throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "Core QR 文档不完整", error)
        }
    }
}

/** 不可变审阅事实及同实例凭证；不含标题、按钮或排版字符串。 / Immutable review facts and certificates of the same instance; without titles, buttons or typesetting strings. */
class CitizenQrReview internal constructor(
    private val native: CitizenSdk,
    result: Long,
    @get:JvmSynthetic internal val coreJson: String,
    private val released: (CitizenQrReview) -> Unit,
) : AutoCloseable {
    private val gate = Any()
    private var handle = result
    val document = CitizenQrDocument.parse(coreJson)
    private val facts = CitizenQrDocument.projection {
        with(CitizenQrDocument) {
            objectValue(coreJson).also {
                check(document.kind == 1)
                check(it.unsigned("spec_version").toULong() <= UInt.MAX_VALUE.toULong())
                check(it.unsigned("transaction_version").toULong() <= UInt.MAX_VALUE.toULong())
            }
        }
    }
    val requestId = (document.content as CitizenQrDocument.Content.SignRequest).requestId
    val signerAccountId = requireNotNull((document.content as CitizenQrDocument.Content.SignRequest).signerAccountId)
    val expiresAt = (document.content as CitizenQrDocument.Content.SignRequest).expiresAt
    val palletName: String = with(CitizenQrDocument) { facts.text("pallet_name") }
    val callName: String = with(CitizenQrDocument) { facts.text("call_name") }
    val callArguments: String = with(CitizenQrDocument) { facts.text("call_arguments") }

    @JvmSynthetic
    internal fun <T> withHandle(owner: CitizenSdk, body: (Long) -> T): T = synchronized(gate) {
        check(owner === native && handle != 0L) { "QR review is closed or belongs to another SDK" }
        body(handle)
    }
    override fun close() = synchronized(gate) {
        if (handle != 0L) {
            native.releaseQrReview(handle)
            handle = 0L
            released(this)
        }
    }
}

/** 公开文本的独立UR会话；配置和喷泉码只来自同一Rust核心。 / Independent UR session of public text; configuration and fountain code only come from the same Rust core. */
class CitizenQrTransport internal constructor(text: String? = null, private val released: (CitizenQrTransport) -> Unit = {}) : AutoCloseable {
    data class Profile(val fragmentBytes: Int, val intervalMs: Long, val foreground: String, val background: String, val quietZone: Int, val maxVersion: Int)
    data class Frame(val text: String, val progress: Int, val animated: Boolean, val complete: Boolean)
    private var handle: Long = 0
    val profile: Profile
    init {
        val value = packet(0, "")
        val data = JSONObject(value.copyOfRange(2, value.size).toString(Charsets.UTF_8))
        profile = Profile(data.getInt("fragment_bytes"),data.getLong("interval_ms"),data.getString("foreground"),data.getString("background"),data.getInt("quiet_zone"),data.getInt("max_version"))
        val input=(text ?: "").toByteArray(Charsets.UTF_8)
        try { handle=Bindings.nativeQrTransportOpen(if(text == null) 2 else 1,input) } finally {input.fill(0)}
        if(handle == 0L) throw CitizenSdkException(CitizenSdkErrorCode.INVALID_ARGUMENT,"QR transport creation failed")
    }
    private fun packet(id: Long, raw: String): ByteArray {
        val input=raw.toByteArray(Charsets.UTF_8)
        val result=try {Bindings.nativeQrTransportStep(id,input)} finally {input.fill(0)}
        if(result.size<2)throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY,"QR transport packet is truncated")
        if(result[0].toInt() and 255 == 255)throw CitizenSdkException(CitizenSdkErrorCode.DECODE,result.copyOfRange(2,result.size).toString(Charsets.UTF_8))
        return result
    }
    @Synchronized fun next(raw: String = ""): Frame {
        if(handle == 0L)throw CitizenSdkException(CitizenSdkErrorCode.CANCELLED,"QR transport is closed")
        val value=packet(handle,raw);val status=value[0].toInt() and 255;val progress=value[1].toInt() and 255
        return Frame(value.copyOfRange(2,value.size).toString(Charsets.UTF_8),progress,status==1 && progress!=0,status==2)
    }
    @Synchronized override fun close() {val current=handle;handle=0;if(current!=0L){Bindings.nativeQrTransportClose(current);released(this)}}
}

/** ZXing-C++ 生成的 8 位灰度 QR Code Model 2 图像。 / 8-bit grayscale QR Code Model 2 image generated by ZXing-C++. */
data class CitizenQrSigned(val document: CitizenQrDocument)

/** ZXing-C++ 生成的 8 位灰度 QR Code Model 2 图像。 / 8-bit grayscale QR Code Model 2 image generated by ZXing-C++. */
data class CitizenQrImage(val width: Int, val height: Int, val luminance: ByteArray) {
    fun luminance(): ByteArray = luminance.clone()
}

// 通过CameraX采集二维码，转换亮度和预览方向并管理捕获资源。 / Capture QR codes through CameraX, convert brightness and preview direction, and manage captured resources.



/** 纹理已应用的相机变换只计算一次；尺寸表示宿主追加旋转之前的真实纵横比。 / The camera transformation applied by the texture is only calculated once; the size indicates the real astitudinal ratio before the host's additional rotation. */
internal data class CitizenQrPreview(val width: Int, val height: Int, val rotationDegrees: Int) {
    companion object {
        fun fromSurfaceTexture(width: Int, height: Int, rotationDegrees: Int,
                               targetRotation: Int, hasCameraTransform: Boolean): CitizenQrPreview {
            if (width <= 0 || height <= 0 || rotationDegrees !in listOf(0, 90, 180, 270) ||
                targetRotation !in 0..3) {
                throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "相机预览方向无效")
            }
            // CameraX PreviewTransformation：Surface已携带camera transform时，仅逆转目标显示方向。 / CameraX PreviewTransformation: When Surface has a camera transform, it only reverses the direction of the target display.
            // Flutter引擎已应用SurfaceTexture矩阵，不能再让App旋转完整传感器角度。 / The Flutter engine has applied the SurfaceTexture matrix, and the App can no longer rotate the full sensor angle.
            val remaining = if (hasCameraTransform) (360 - targetRotation * 90) % 360 else rotationDegrees
            val applied = (rotationDegrees - remaining + 360) % 360
            return if (applied % 180 == 90) CitizenQrPreview(height, width, remaining)
                else CitizenQrPreview(width, height, remaining)
        }
    }
}

/** CameraX亮度平面只复制有界像素；长整型预检避免恶意行/像素跨度溢出。 / CameraX brightness plane only copies bounded pixels; long integer pre-check to avoid malicious line/pixel span overflow. */
internal object QrLuminance {
    fun copy(source: java.nio.ByteBuffer, width: Int, height: Int, rowStride: Int, pixelStride: Int): ByteArray {
        if (width !in 1..4096 || height !in 1..4096 || rowStride <= 0 || pixelStride <= 0 ||
            rowStride.toLong() < (width - 1L) * pixelStride + 1 ||
            (height - 1L) * rowStride + (width - 1L) * pixelStride + 1 > source.remaining().toLong()) {
            throw CitizenSdkException(CitizenSdkErrorCode.INTEGRITY, "相机亮度平面边界无效")
        }
        val input = source.duplicate()
        val base = input.position()
        return ByteArray(width * height).also { luminance ->
            for (y in 0 until height) for (x in 0 until width) {
                luminance[y * width + x] = input.get(base + y * rowStride + x * pixelStride)
            }
        }
    }
}

/** 相机只提供采集和Surface租约，不创建Activity、View、文字或确认按钮。 / The camera only provides capture and Surface leases, and does not create Activity, View, text or confirmation buttons. */
class CitizenSdkQrCapture internal constructor(
    private val sdk: CitizenSdk,
    private val activity: FragmentActivity,
    private val texture: SurfaceTexture,
    val purpose: CitizenQrScanPurpose,
    private val listener: Listener,
) : DefaultLifecycleObserver {
    interface Listener {
        fun onResult(result: CitizenQrScanResult)
        fun onError(error: CitizenSdkException)
        fun onPreview(width: Int, height: Int, rotationDegrees: Int)
        fun onProgress(progress: Int) = Unit
        fun onClosed() = Unit
    }

    private var transport:CitizenQrTransport? = null
    private val main = Handler(Looper.getMainLooper())
    private val executor = Executors.newSingleThreadExecutor { task -> Thread(task, "citizensdk-qr-frame") }
    private val revoked = AtomicBoolean(false)
    private val paused = AtomicBoolean(false)
    private val generation = java.util.concurrent.atomic.AtomicLong(0)
    private val opened = CompletableFuture<CitizenSdkQrCapture>()
    private val ended = CompletableFuture<Void>()
    val closed: CompletableFuture<Void> get() = ended
    private var provider: ProcessCameraProvider? = null
    private var preview: Preview? = null
    private var analysis: ImageAnalysis? = null
    private var camera: Camera? = null
    private var cameraObserver: androidx.lifecycle.Observer<androidx.camera.core.CameraState>? = null
    private var starting = false
    private var framesReturned = false
    private var surfaces = 0
    private var lastFrame = 0L
    private val displays = activity.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) = Unit
        override fun onDisplayRemoved(displayId: Int) = Unit
        override fun onDisplayChanged(displayId: Int) {
            if (revoked.get() || paused.get()) return
            val display = activity.window.decorView.display ?: return
            if (display.displayId == displayId) preview?.targetRotation = display.rotation
        }
    }
    var previewWidth: Int = 0
        private set
    var previewHeight: Int = 0
        private set
    var rotationDegrees: Int = 0
        private set
    private var permission = activity.activityResultRegistry.register(
        "citizensdk-camera-${UUID.randomUUID()}", ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (!revoked.get()) {
            if (granted) startCamera()
            else fail(CitizenSdkException(CitizenSdkErrorCode.PERMISSION_DENIED, "camera permission was denied"))
        }
    }

    internal fun open(): CompletableFuture<CitizenSdkQrCapture> {
        checkMain()
        activity.lifecycle.addObserver(this)
        displays.registerDisplayListener(displayListener, main)
        if (ContextCompat.checkSelfPermission(activity, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) startCamera()
        else permission.launch(Manifest.permission.CAMERA)
        return opened
    }

    fun pause(): CompletableFuture<Void> = onMain {
        generation.incrementAndGet()
        paused.set(true)
        analysis?.clearAnalyzer()
        val owned = listOfNotNull(preview, analysis)
        if (owned.isNotEmpty()) provider?.unbind(*owned.toTypedArray())
        clearCameraObserver()
        camera = null
    }
    fun resume(): CompletableFuture<Void> = onMain {
        generation.incrementAndGet()
        paused.set(false)
        startCamera()
    }
    fun setTorch(enabled: Boolean): CompletableFuture<Void> {
        val result = CompletableFuture<Void>()
        main.post {
            if (revoked.get()) { result.completeExceptionally(closedError()); return@post }
            val current = camera
            if (current == null || !current.cameraInfo.hasFlashUnit()) {
                result.completeExceptionally(CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera torch is unavailable"))
                return@post
            }
            val operation = current.cameraControl.enableTorch(enabled)
            operation.addListener({
                try { operation.get(); result.complete(null) }
                catch (_: Throwable) { result.completeExceptionally(CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera torch operation failed")) }
            }, ContextCompat.getMainExecutor(activity))
        }
        return result
    }

    /** 关闭等待本资源的帧和Surface归还，不关闭共享CameraProvider或其它消费者的用例。 / Turn off the frame and Surface waiting for the return of this resource, and do not turn off the use case of sharing CameraProvider or other consumers. */
    fun close(): CompletableFuture<Void> {
        if (revoked.compareAndSet(false, true)) {
            main.post {
                permission.unregister()
                displays.unregisterDisplayListener(displayListener)
                activity.lifecycle.removeObserver(this)
                opened.completeExceptionally(closedError())
                analysis?.clearAnalyzer()
                preview?.setSurfaceProvider(null)
                val owned = listOfNotNull(preview, analysis)
                if (owned.isNotEmpty()) provider?.unbind(*owned.toTypedArray())
                clearCameraObserver()
                camera = null; preview = null; analysis = null
                executor.shutdown()
                Thread({
                    while (!executor.awaitTermination(1, TimeUnit.SECONDS)) { /* 等待有界ZXing帧调用真实归还。 / Waiting for the real return of the bounded ZXing frame call. */ }
                    main.post { framesReturned = true; settle() }
                }, "citizensdk-qr-drain").start()
                settle()
            }
        }
        return ended
    }

    override fun onStop(owner: LifecycleOwner) {
        if (!opened.isDone) close() else pause()
    }
    override fun onDestroy(owner: LifecycleOwner) { close() }

    private fun startCamera() {
        checkMain()
        if (revoked.get() || paused.get() || starting || camera != null) return
        starting = true
        val pending = try { ProcessCameraProvider.getInstance(activity) }
        catch (error: Throwable) { starting = false; fail(cameraError(error)); return }
        pending.addListener({
            starting = false
            if (revoked.get()) { settle(); return@addListener }
            if (paused.get()) return@addListener
            try {
                val current = pending.get()
                val selector = when {
                    current.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA) -> CameraSelector.DEFAULT_BACK_CAMERA
                    current.hasCamera(CameraSelector.DEFAULT_FRONT_CAMERA) -> CameraSelector.DEFAULT_FRONT_CAMERA
                    else -> throw CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera is unavailable")
                }
                val frameGeneration = generation.get()
                val display = activity.window.decorView.display
                    ?: throw CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera display is unavailable")
                val output = Preview.Builder().setTargetRotation(display.rotation).build()
                output.setSurfaceProvider(ContextCompat.getMainExecutor(activity)) { request ->
                    if (revoked.get() || paused.get() || generation.get() != frameGeneration || preview !== output) request.willNotProvideSurface()
                    else {
                        val size = request.resolution
                        texture.setDefaultBufferSize(size.width, size.height)
                        request.setTransformationInfoListener(ContextCompat.getMainExecutor(activity)) { info ->
                            if (!revoked.get() && !paused.get() && generation.get() == frameGeneration && preview === output) {
                                try {
                                    val value = CitizenQrPreview.fromSurfaceTexture(size.width, size.height,
                                        info.rotationDegrees, output.targetRotation, info.hasCameraTransform())
                                    previewWidth = value.width; previewHeight = value.height; rotationDegrees = value.rotationDegrees
                                    listener.onPreview(previewWidth, previewHeight, rotationDegrees)
                                    opened.complete(this)
                                } catch (error: Throwable) { fail(cameraError(error)) }
                            }
                        }
                        val surface = Surface(texture)
                        surfaces += 1
                        request.provideSurface(surface, ContextCompat.getMainExecutor(activity)) {
                            surface.release()
                            surfaces -= 1
                            settle()
                        }
                    }
                }
                val input = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_YUV_420_888).build()
                provider = current; preview = output; analysis = input
                input.setAnalyzer(executor) { image -> analyze(image, frameGeneration) }
                val bound = current.bindToLifecycle(activity, selector, output, input)
                camera = bound
                val observer = androidx.lifecycle.Observer<androidx.camera.core.CameraState> { state ->
                    if (state.error != null && !revoked.get() && generation.get() == frameGeneration && camera === bound)
                        fail(CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera was disconnected"))
                }
                cameraObserver = observer
                bound.cameraInfo.cameraState.observe(activity, observer)
            } catch (error: Throwable) { fail(cameraError(error)) }
        }, ContextCompat.getMainExecutor(activity))
    }

    private fun clearCameraObserver() {
        cameraObserver?.let { camera?.cameraInfo?.cameraState?.removeObserver(it) }
        cameraObserver = null
    }

    private fun analyze(image: ImageProxy, capturedGeneration: Long) {
        try {
            if (revoked.get() || paused.get() || generation.get() != capturedGeneration) return
            val now = System.nanoTime()
            if (now >= lastFrame && now - lastFrame < 100_000_000) return
            lastFrame = now
            check(image.format == ImageFormat.YUV_420_888)
            val width = image.width; val height = image.height
            val plane = image.planes[0]
            val luminance = QrLuminance.copy(plane.buffer, width, height, plane.rowStride, plane.pixelStride)
            try {
                val decoder = transport ?: sdk.qrDecoder().also { transport = it }
                val document = sdk.qrDecodeLuminanceAll(luminance, width, height, width, firstOnly = true, transport = decoder, progress = { value -> main.post { if (!revoked.get()) listener.onProgress(value) } }).first()
                transport?.close();transport=null
                val result = CitizenQrScanResult.forPurpose(document, purpose)
                main.post {
                    if (!revoked.get() && !paused.get() && generation.get() == capturedGeneration) listener.onResult(result)
                }
            } finally { luminance.fill(0) }
        } catch (error: CitizenSdkException) {
            // 未识别到码不是错误；码型不符或无效内容报告后继续采集，不能提前结束资源。 / It is not an error if the code is not identified; the collection will continue after the code type does not match or the invalid content is reported, and the resource cannot be terminated in advance.
            if (error.code != CitizenSdkErrorCode.NOT_FOUND && error.code != CitizenSdkErrorCode.BUSY) main.post { if (!revoked.get() && !paused.get() && generation.get() == capturedGeneration) listener.onError(error) }
        } catch (error: Throwable) {
            main.post { if (!revoked.get() && !paused.get() && generation.get() == capturedGeneration) listener.onError(cameraError(error)) }
        } finally { image.close() }
    }

    private fun onMain(action: () -> Unit): CompletableFuture<Void> {
        val result = CompletableFuture<Void>()
        main.post {
            try {
                if (revoked.get()) throw closedError()
                action(); result.complete(null)
            } catch (error: Throwable) { result.completeExceptionally(error) }
        }
        return result
    }
    private fun fail(error: CitizenSdkException) {
        opened.completeExceptionally(error)
        if (!revoked.get()) listener.onError(error)
        close()
    }
    private fun settle() {
        checkMain()
        if (revoked.get() && !starting && framesReturned && surfaces == 0 && ended.complete(null)) { transport?.close();transport=null; listener.onClosed() }
    }
    private fun checkMain() = check(Looper.myLooper() == Looper.getMainLooper())
    private fun closedError() = CitizenSdkException(CitizenSdkErrorCode.CANCELLED, "camera capture is closed")
    private fun cameraError(error: Throwable) = error as? CitizenSdkException
        ?: CitizenSdkException(CitizenSdkErrorCode.UNAVAILABLE, "camera capture failed")
}
