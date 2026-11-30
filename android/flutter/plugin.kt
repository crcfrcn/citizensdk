// 将Flutter方法和事件通道接入同一Android SDK实例。 / Connect the Flutter method and event channel to the same Android SDK instance.

package org.citizen.sdk

import androidx.fragment.app.FragmentActivity
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.embedding.engine.plugins.activity.ActivityAware
import io.flutter.embedding.engine.plugins.activity.ActivityPluginBinding
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/** Flutter仅注册v3数据通道及纹理，不注册SDK页面或窗口。 / Flutter only registers v3 data channels and textures, not SDK pages or windows. */
class CitizenSdkPlugin :
    FlutterPlugin,
    MethodChannel.MethodCallHandler,
    ActivityAware {
    private var methodChannel: MethodChannel? = null
    private var eventChannel: EventChannel? = null
    private var sessions: Sessions? = null
    private var activity: FragmentActivity? = null

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        check(sessions == null) { "CitizenSDK Flutter plugin is already attached" }
        val registry = Sessions(binding.applicationContext, binding.textureRegistry)
        sessions = registry
        methodChannel = MethodChannel(
            binding.binaryMessenger,
            Codec.METHOD_CHANNEL,
        ).also { it.setMethodCallHandler(this) }
        eventChannel = EventChannel(
            binding.binaryMessenger,
            Codec.EVENT_CHANNEL,
        ).also { it.setStreamHandler(registry) }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        methodChannel?.setMethodCallHandler(null)
        eventChannel?.setStreamHandler(null)
        methodChannel = null
        eventChannel = null

        val registry = sessions ?: return
        registry.detachFfi()
        activity?.let(registry::detachActivity)
        activity = null
        // 异步关闭先等待已受理工作完成，再执行带检查点持久化的停止，最后销毁。引擎分离绝不直接调用 destroy，也绝不把停止失败变成静默数据丢失。
        // The asynchronous close path first waits accepted work, then performs
        // checkpointed stop, then destroy. Engine detach never calls destroy
        // directly and never turns a stop failure into silent data loss.
        registry.onCancel(listOf(Codec.PROTOCOL_VERSION))
        ProcessOrphans.supervise(registry)
        sessions = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        val registry = sessions
        if (registry == null) {
            result.error(
                "citizensdk.invalidState",
                "CitizenSDK Flutter plugin is detached",
                Codec.errorDetails(
                    CitizenSdkErrorCode.INVALID_STATE,
                    "CitizenSDK Flutter plugin is detached",
                    null,
                    null,
                    call.method,
                ),
            )
            return
        }
        var envelope: Codec.Request.Empty? = null
        try {
            // 只解外壳并调用Core接纳，再解方法参数；参数拒绝也消耗这一准确序号。 / Only solve the shell and call Core acceptance, and then solve the method parameters; parameter rejection also consumes this accurate serial number.
            envelope = Codec.envelope(call.method, call.arguments)
            envelope?.let(registry::acceptRequestSequence)
            registry.dispatch(Codec.decode(call.method, call.arguments), result)
        } catch (error: CitizenSdkException) {
            result.error(
                "citizensdk.${Codec.errorName(error.code)}",
                "CitizenSDK request admission failed",
                Codec.errorDetails(error.code, "CitizenSDK request admission failed",
                    envelope?.sessionId, envelope?.requestSequence, call.method, error.stage),
            )
        } catch (failure: Codec.ContractFailure) {
            registry.diagnoseRejected(envelope, CitizenSdkErrorCode.fromValue(failure.errorCode), failure.stage)
            result.error(
                "citizensdk.${failure.stableName}",
                failure.message,
                Codec.errorDetails(
                    CitizenSdkErrorCode.fromValue(failure.errorCode),
                    failure.message,
                    failure.sessionId ?: envelope?.sessionId,
                    failure.requestSequence ?: envelope?.requestSequence,
                    call.method,
                    failure.stage,
                ),
            )
        } catch (_: Throwable) {
            result.error(
                "citizensdk.internal",
                "CitizenSDK Flutter request decoding failed",
                Codec.errorDetails(
                    CitizenSdkErrorCode.INTERNAL,
                    "CitizenSDK Flutter request decoding failed",
                    null,
                    null,
                    call.method,
                ),
            )
        }
    }

    override fun onAttachedToActivity(binding: ActivityPluginBinding) {
        val host = binding.activity as? FragmentActivity
        activity = host
        if (host != null) sessions?.attachActivity(host)
    }

    override fun onDetachedFromActivityForConfigChanges() = detachCurrentActivity()

    override fun onReattachedToActivityForConfigChanges(binding: ActivityPluginBinding) {
        // 配置更改仅替换 UI 主机。 会话，原生 实例、事件计数器和已接受的请求保持不变。
        // Configuration changes replace only the UI host. Sessions, native
        // instances, event counters and accepted requests remain intact.
        onAttachedToActivity(binding)
    }

    override fun onDetachedFromActivity() = detachCurrentActivity()

    private fun detachCurrentActivity() {
        val host = activity ?: return
        sessions?.detachActivity(host)
        activity = null
    }
}
