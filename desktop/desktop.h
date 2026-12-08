#include "../core/abi.h"

// 声明宿主资源回调、异步操作和引用生命周期的C合同。 / Declare the C contract of host resource callback, asynchronous operation and reference lifecycle.

#ifndef CITIZENSDK_HOST_H
#define CITIZENSDK_HOST_H
#include <stdint.h>

#if defined(_WIN32) && defined(CITIZENSDK_HOST_BUILDING)
#define CITIZENSDK_HOST_API __declspec(dllexport)
#elif defined(_WIN32)
#define CITIZENSDK_HOST_API __declspec(dllimport)
#elif defined(__GNUC__)
#define CITIZENSDK_HOST_API __attribute__((visibility("default")))
#else
#define CITIZENSDK_HOST_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define CITIZENSDK_HOST_ABI_VERSION UINT32_C(3)

typedef uint64_t citizensdk_host_handle_t;

/* 无UI请求接纳桥：accept只投影已有Core函数；complete接管真实result并释放一次。 / No UI request acceptance bridge: accept only projects the existing Core function; complete takes over the real result and releases it once.
 * cancel只请求资源关闭，不完成请求。context由retain/release保有至终态与并发取消回调结束。 / Cancel only requests the resource to be closed and does not complete the request. The context is retained by retain/release until the end state and the end of the concurrent cancellation callback.
 * 所有回调不得抛异常；retain/release不得阻塞或反调Host。资源表仅使用当前ABI。 / All callbacks must not throw anomalies; retain/release must not block or reverse Host. The resource table only uses the current ABI.
 */
typedef struct citizensdk_host_request_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  void *context;
  citizensdk_error_code_t (*accept)(void *context, citizensdk_handle_t core,
                                    citizensdk_request_id_t *out_request_id);
  void (*complete)(void *context, citizensdk_request_id_t request_id,
                   citizensdk_result_handle_t result);
  void (*cancel)(void *context, citizensdk_handle_t core);
  void (*retain)(void *context);
  void (*release)(void *context);
} citizensdk_host_request_v1_t;
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_submit_request(
    citizensdk_host_handle_t host, const citizensdk_host_request_v1_t *request,
    citizensdk_request_id_t *out_request_id);

/* 非UI凭据绑定。request/cancel可在Host工作线程回调；宿主只派发UI， / Non-UI credentials binding. Request/cancel can be called back in the host working thread; the host only sends UI,
 * 不阻塞回调。context保留至Host销毁；配置只允许在create_sdk之前登记。 / Don't block the callback. The context is kept to Host destruction; the configuration is only allowed to register before create_sdk.
 * 回包借用12..1024个UTF-8字节；NULL/0表示用户取消，不表示认证成功。 / The return package borrows 12..1024 UTF-8 bytes; NULL/0 means that the user cancels, which does not mean that the authentication is successful. */
typedef struct citizensdk_credential_challenge_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t host_operation_id;
  uint32_t key_purpose; /* 1=create，2=unlock；不复用二维码purpose。 / 1=create, 2=unlock; do not reuse the QR code purpose. */
  uint32_t reserved;
} citizensdk_credential_challenge_v1_t;
typedef struct citizensdk_credential_provider_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  void *context;
  void (*request)(void *context,
                  const citizensdk_credential_challenge_v1_t *challenge);
  void (*cancel)(void *context, uint64_t host_operation_id);
  /* 生命周期回调不得等待UI或反调Host。retain/release成对保有context， / The lifecycle callback must not wait for UI or reverse Host. Retain/release in pairs to keep context,
   * idle只读报告提供者异步结果是否排空，取消通知不等于idle。 / idle is a read-only report of whether provider asynchronous results have drained; cancellation notification does not imply idle. */
  void (*retain)(void *context);
  void (*release)(void *context);
  uint8_t (*idle)(void *context);
} citizensdk_credential_provider_v1_t;
CITIZENSDK_HOST_API citizensdk_error_code_t
citizensdk_host_set_credential_provider(
    citizensdk_host_handle_t host,
    const citizensdk_credential_provider_v1_t *provider);
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_respond_credential(
    citizensdk_host_handle_t host, uint64_t host_operation_id,
    citizensdk_bytes_view_t credential);
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_cancel_credential(
    citizensdk_host_handle_t host, uint64_t host_operation_id);

/* 无UI采集资源接口：只有真实首帧才产生opened成功；新资源初始暂停。 / No UI collection resource interface: only the real first frame produces opened success; new resources are initially suspended.
 * 像素/文档只在回调期间借用；回调不得阻塞或抛异常，retain/release不得反调Host。 / Pixels/documents can only be borrowed during callbacks; callbacks must not be blocked or abnormal, and retain/release must not reverse Host.
 * 最后release发生在设备/回调排空和Host服务租约归还之后，不代表取消请求即完成。 / The final release occurs after devices/callbacks drain and the Host service lease returns; requesting cancellation alone does not complete it.
 */
typedef struct citizensdk_qr_frame_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint32_t width;
  uint32_t height;
  uint32_t rotation_degrees;
  uint32_t reserved;
  uint64_t generation;
  citizensdk_bytes_view_t rgba;
  citizensdk_bytes_view_t luminance;
} citizensdk_qr_frame_v1_t;
typedef struct citizensdk_qr_capture_callbacks_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  void *context;
  void (*opened)(void *, uint64_t, citizensdk_error_code_t, uint32_t, uint32_t,
                 uint32_t);
  void (*frame)(void *, uint64_t, const citizensdk_qr_frame_v1_t *); /* 可空 / Can be empty */
  void (*document)(void *, uint64_t, uint64_t, citizensdk_bytes_view_t);
  void (*error)(void *, uint64_t, citizensdk_error_code_t);
  void (*control)(void *, uint64_t, uint64_t, citizensdk_error_code_t);
  void (*closed)(void *, uint64_t, citizensdk_error_code_t);
  void (*retain)(void *);
  void (*release)(void *);
} citizensdk_qr_capture_callbacks_v1_t;
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_open_qr_capture(
    citizensdk_host_handle_t host, uint32_t purpose,
    const citizensdk_qr_capture_callbacks_v1_t *callbacks,
    uint64_t *out_resource_id);
/* action: pause=1/resume=2/torch=3/close=4；operation_id非零严格递增。 / Action: pause=1/resume=2/torch=3/close=4; operation_id non-zero strict increment.
 * enabled只用于torch且为0/1，其他action必须为0；接纳后由回调交付真实终态。 / Enabled is only used for torch and is 0/1, and other actions must be 0; after acceptance, the real final state is delivered by the callback. */
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_control_qr_capture(
    citizensdk_host_handle_t host, uint64_t resource_id, uint64_t operation_id,
    uint32_t action, uint8_t enabled);
/* 有界同步图像能力；调用方不得在UI线程进行重解码。 / Bounded synchronization image ability; the caller shall not recode in the UI thread.
 * 输出为u32数量及逐项u32长度/Core文档UTF8，均小端；最多64项/每项64KiB。 / The output is u32 quantity and item-by-item u32 length/Core document UTF8, both of which are small; up to 64 items/64KiB per item.
 * NULL/0查询长度；失败不部分写输出；未知图像格式明确unsupported。 / NULL/0 query length; failure does not partially write output; unknown image format is clearly unsupported. */
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_decode_qr_image(
    citizensdk_host_handle_t host, citizensdk_bytes_view_t encoded_image,
    uint32_t purpose, uint8_t *buffer, uint64_t capacity,
    uint64_t *out_required);

typedef struct citizensdk_host_config_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_bytes_view_t storage_root_utf8;
  citizensdk_bytes_view_t country_code;
  citizensdk_bytes_view_t network_config;
  uint32_t isolated_storage;
  citizensdk_bytes_view_t application_id_utf8;
  void *parent;
} citizensdk_host_config_v1_t;

CITIZENSDK_HOST_API uint32_t citizensdk_host_abi_version(void);
CITIZENSDK_HOST_API uint32_t citizensdk_host_config_size(void);
/* Host ABI3只按显式模块创建实际资源；模块依赖由同一Rust Core校验。 / Host ABI3 only creates actual resources according to explicit modules; modules depend on verification by the same Rust Core. */
CITIZENSDK_HOST_API citizensdk_error_code_t
citizensdk_host_create(const citizensdk_host_config_v1_t *config,
                       uint32_t modules, citizensdk_host_handle_t *out_host);

/* 返回的 Core 实例归 Host 所有。应用可借此句柄调用根 C ABI，但不得替换事件回调或直接调用 citizensdk_destroy；销毁通过 Host 提交。 / The Host owns the returned Core instance. Applications may invoke the root
 * C ABI with this borrowed handle but must not replace its event callback or
 * call citizensdk_destroy directly. Destruction is committed through Host. */
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_create_sdk(
    citizensdk_host_handle_t host, citizensdk_handle_t *out_sdk);
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_sdk(
    citizensdk_host_handle_t host, citizensdk_handle_t *out_sdk);
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_set_event_callback(
    citizensdk_host_handle_t host, citizensdk_event_callback_t callback,
    void *context);
CITIZENSDK_HOST_API citizensdk_error_code_t
citizensdk_host_set_parent_window(citizensdk_host_handle_t host, void *parent);
CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_vault_availability(
    citizensdk_host_handle_t host,
    citizensdk_host_vault_availability_t *out_availability);

/* 仍有请求、结果、回调或资源时返回 BUSY。成功时先销毁 Core，再关闭存储、清零金库状态，并永久使宿主句柄失效。 / Fails with BUSY while requests, results, callbacks, or resources remain.
 * Success destroys Core first, closes stores, zeroizes vault state, and makes
 * the host handle permanently invalid. */
CITIZENSDK_HOST_API citizensdk_error_code_t
citizensdk_host_destroy(citizensdk_host_handle_t host);

/* 将原本不可达的 Host 转交进程级监督器。监督器按需请求带检查点的停止，并通过有界退避重试单向拆卸；调用方不得再次使用此句柄。 / Transfers an otherwise unreachable Host to the process supervisor. The
 * supervisor requests a checkpointed stop when needed and retries monotonic
 * teardown with bounded backoff. The caller must never use the handle again. */
CITIZENSDK_HOST_API citizensdk_error_code_t
citizensdk_host_abandon(citizensdk_host_handle_t host);

CITIZENSDK_HOST_API citizensdk_error_code_t citizensdk_host_last_error_copy(
    uint8_t *buffer, uint64_t capacity, uint64_t *out_required);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* CITIZENSDK_HOST_H */
