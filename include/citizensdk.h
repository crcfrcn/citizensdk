// 声明统一公开C接口，定义实例、异步请求、结果及受控资源操作。 / Declare a unified public C interface, define instances, asynchronous requests, results and controlled resource operations.

#ifndef CITIZENSDK_H
#define CITIZENSDK_H

#include "citizensdk_types.h"
#include <stddef.h>

#if defined(_WIN32) && defined(CITIZENSDK_SHARED)
#if defined(CITIZENSDK_BUILDING)
#define CITIZENSDK_API __declspec(dllexport)
#else
#define CITIZENSDK_API __declspec(dllimport)
#endif
#else
#define CITIZENSDK_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

CITIZENSDK_API uint32_t citizensdk_abi_version(void);
CITIZENSDK_API uint32_t citizensdk_create_options_size(void);

/* 无状态账户编解码。解码仅在成功后写入非空输出，NULL 只校验。 / No-state account code and decode. Decoding is only written to non-empty output after success, and NULL only checks.
 * 编码输出为 UTF-8，无 NUL；空缓冲加零容量查询所需字节数。 / The encoding output is UTF-8, no NUL; empty buffer plus zero capacity query the number of bytes required. */
/* 国家预检与枚举不分配实例；成功后才写输出。 / Country preflight and enumeration allocate no instance and write output only after success. */
/* 宿主在预检后认领空间；租约持有至Core及回调完全关闭。 / The host claims space after preflight and retains the lease until Core and all callbacks have completely closed. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_storage_open(citizensdk_bytes_view_t,citizensdk_bytes_view_t,citizensdk_bytes_view_t,uint8_t,uint32_t,uint64_t*);
CITIZENSDK_API citizensdk_error_code_t citizensdk_storage_field(uint64_t,uint32_t,uint8_t*,uint64_t,uint64_t*);
CITIZENSDK_API citizensdk_error_code_t citizensdk_storage_info(uint64_t,uint8_t*,uint64_t,uint64_t*);
CITIZENSDK_API citizensdk_error_code_t citizensdk_storage_close(uint64_t);
CITIZENSDK_API citizensdk_error_code_t citizensdk_networks(uint8_t*,uint64_t,uint64_t*);
CITIZENSDK_API citizensdk_error_code_t citizensdk_validate_network(citizensdk_bytes_view_t,citizensdk_bytes_view_t,uint32_t,uint8_t*,uint64_t,uint64_t*);
CITIZENSDK_API citizensdk_error_code_t citizensdk_instance_scope(citizensdk_handle_t,uint8_t*,uint64_t,uint64_t*);
CITIZENSDK_API citizensdk_error_code_t citizensdk_cc58_prefix(citizensdk_bytes_view_t,citizensdk_bytes_view_t,uint16_t*);
CITIZENSDK_API citizensdk_error_code_t citizensdk_account_id_decode(
    citizensdk_bytes_view_t input, citizensdk_account_id_t *output);
CITIZENSDK_API citizensdk_error_code_t citizensdk_account_id_encode(
    const citizensdk_account_id_t *account, uint8_t *buffer, uint64_t capacity,
    uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_cc58_decode(
    citizensdk_bytes_view_t country_code, citizensdk_bytes_view_t network_config,
    citizensdk_bytes_view_t input, citizensdk_account_id_t *output);
CITIZENSDK_API citizensdk_error_code_t citizensdk_cc58_encode(
    citizensdk_bytes_view_t country_code, citizensdk_bytes_view_t network_config,
    const citizensdk_account_id_t *account, uint8_t *buffer, uint64_t capacity,
    uint64_t *out_required);

/* 纯粹的预飞行。 拒绝空/未知掩码，缺少链依赖项和 在主机创建任何设备资源之前，模块被排除在此构建版本之外。 / Pure preflight. Rejects empty/unknown masks, missing chain dependencies and
 * modules excluded from this build, before hosts create any device resources. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_validate_modules(uint32_t modules);

/* 各平台共用每实例唯一通道序号：先验外壳并调用一次，再解方法参数。 / Each platform shares the unique channel serial number of each instance: pre-test the shell and call it once, and then solve the method parameters.
 * 参数错误不回退已接纳序号；非法、重复、跳号、关闭及耗尽仍拒绝。 / Parameter errors do not return the accepted serial number; illegal, duplicate, jump, shutdown and exhaustion are still rejected.
 * 不分配Core request_id，不创建请求/结果，不触发业务、设备或网络操作。 / Do not assign Core request_id, do not create requests/results, and do not trigger business, device or network operations. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_accept_request_sequence(
    citizensdk_handle_t handle, uint64_t request_sequence);

/* 唯一Core创建入口。模块先校验，再复制链资产与实际SQLite/设备金库资源。 / The only Core creation entrance. Verify the module first, and then copy the chain assets and the actual SQLite/device vault resources.
 * 所有业务记录与SQL只由同一Rust实现处理；不存在业务仓储注入或后置装配。 / All business records and SQL are only processed by the same Rust implementation; there is no business warehousing injection or post-assembly.
 * 构造不执行需要UI线程完成的认证；回调上下文保持到成功destroy。 / The construction does not perform the authentication that requires the UI thread to complete; the callback context is maintained to the successful destroy. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_create(
    const citizensdk_create_options_t *options, uint32_t modules,
    const citizensdk_stores_v1_t *stores, citizensdk_handle_t *out_handle);

/* 同一实例只安装一次按值接收端；发送函数保有至detach或destroy完成。 / The same instance only installs the value-by-value receiver once; the sending function is kept to detach or destroy to complete.
 * invoke只同步调用当前线程的job。job内部以原类型化异步API接纳的请求，其完成 / Invoke only calls the job of the current thread synchronously. The request accepted by the original typed asynchronous API inside the job is completed.
 * 结果只交本接收端；平台认证请求仍归原回调。状态通知按值同步投影到两端， / The result is only submitted to the receiving end; the platform authentication request is still returned to the original callback. The status notification is synchronously projected to both ends according to the value,
 * 有结果句柄的流通知只归按值端。接纳、容量、取消和结果释放沿用原合同。 / The stream notification with the result handle is only attributed to the value end. The original contract is used for acceptance, capacity, cancellation and release of results. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_attach(citizensdk_handle_t handle,citizensdk_value_callback_t callback,citizensdk_post_t post,int64_t port);
/* 引擎卸载先撤销接收端，再取消其请求，并回收已交付给该接收端的结果。 / Engine uninstall cancels the receiver first, then cancels its request, and recovers the results that have been delivered to the receiver.
 * 消息成功入队不构成Dart接收确认；未完成请求仍等待真实终态。 / The successful entry of the message does not constitute a confirmation of Dart receipt; if the request is not completed, it is still waiting for the real end state.
 * 不撤销平台认证回调，不提前释放正在认证的秘密或清除耐久交易事实。 / Do not revoke the platform authentication callback, do not release the secrets being authenticated in advance or remove the fact of durable transactions. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_detach(citizensdk_handle_t handle);
CITIZENSDK_API citizensdk_error_code_t citizensdk_invoke(citizensdk_handle_t handle,citizensdk_call_t job,void *context);

/* 无状态sr25519验证：没有实例、钱包、金库或链。 足够的 帐户是32字节，签名准确为64字节，消息最多为16 MiB。 在OK上，out_valid是0或1；格式异常的编码返回INVALID_ARGUMENT。 错误时没有写入输出。 排除签名构建返回UNSUPPORTED。 / Stateless sr25519 verification: no instance, wallet, vault or chain. The
 * account is 32 bytes, signature exactly 64 bytes and message at most 16 MiB.
 * On OK out_valid is 0 or 1; malformed encodings return INVALID_ARGUMENT.
 * No output is written on error. Excluded signing builds return UNSUPPORTED. */
/* 纯载荷编码：kind 1=消息摘要、2=二进制前缀、3=管理员激活、4=管理员解密、 / Pure load coding: kind 1 = message summary, 2 = binary prefix, 3 = administrator activation, 4 = administrator decryption,
 * 5=SCALE字符串、6=u64小端。fields_json最多4096字节，大载荷单独传入。 / 5=SCALE string, 6=u64 small end. Fields_json has a maximum of 4096 bytes, and the large load is transmitted separately.
 * 无实例、无设备认证；buffer=NULL/capacity=0仅查询长度，不输出秘密。 / No instance, no device authentication; buffer=NULL/capacity=0 only queries the length and does not output secrets. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_encode_signing_payload(
    uint32_t payload_kind, citizensdk_bytes_view_t fields_json,
    citizensdk_bytes_view_t payload_bytes, uint8_t *buffer, uint64_t capacity,
    uint64_t *out_required);

CITIZENSDK_API citizensdk_error_code_t citizensdk_verify_signature(
    const citizensdk_account_id_t *account_id,
    citizensdk_bytes_view_t signature, citizensdk_bytes_view_t message,
    uint8_t *out_valid);

/* 仅启用二维码能力的实例不会初始化钱包、金库、链或轻节点。所有二维码文本均为严格 UTF-8 的 QR_V1；使用 NULL/0 查询可变输出容量。图像编解码使用独立的 citizensdk_qr_image API，始终通过 ZXing-C++ 实现。解析返回 Core 扩展 JSON，包括 canonical_text 和 kind。有效期归 SDK 管理，平台不得自行解码 QR_V1 线上字段。 / QR-only instances initialize no wallet, vault, chain or light node. All QR
 * text is strict UTF-8 QR_V1; query variable output with NULL/0. The image
 * codec is the separate citizensdk_qr_image API and always uses ZXing-C++.
 * Parsing returns the Core's expanded JSON, including canonical_text and kind.
 * The SDK owns expiry time. No platform decodes QR_V1 wire fields itself.
 * QR_V1码型及用途允许集由Core唯一解释；冷导入只允许账户码， / QR_V1 code type and purpose allowed set is uniquely explained by Core; cold import only allows account code,
 * 用户与转账码型按各自用途保留；码型只允许1至5，用途只允许1至5、7、8。 / Users and transfer code types are reserved according to their respective purposes; code types are only allowed from 1 to 5, and only 1 to 5, 7 and 8 are allowed for purposes. */
/* 公开的纯文本 UR 传输。每个扫描器或播放器拥有并关闭自己的句柄。step 数据包包含状态、进度或动画标志及 UTF-8 字节。小于 -1 的负返回值表示所需容量，重试不会推进编解码器。零句柄读取共享显示配置；不暴露任何签名操作。 / Public text-only UR transport. Each scanner/player owns and closes its handle.
 * step packet: status, progress/animated, UTF-8 bytes. A negative result below -1
 * is the required capacity; retrying does not advance the encoder/decoder.
 * Handle zero reads the shared display profile. No signing operation is exposed. */
CITIZENSDK_API uint32_t citizensdk_qr_transport_open(uint32_t mode, const uint8_t *input, size_t length);
CITIZENSDK_API intptr_t citizensdk_qr_transport_step(uint32_t handle, const uint8_t *input, size_t length, uint8_t *output, size_t capacity);
CITIZENSDK_API void citizensdk_qr_transport_close(uint32_t handle);
/* 仅清除实例的图像/文本片段缓冲区，切勿签名会话。 / Clear only the instance's image/text fragment buffer, never signing sessions. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_reset_scan(citizensdk_handle_t handle);

CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_parse(
    citizensdk_handle_t handle, citizensdk_bytes_view_t text, uint32_t purpose,
    uint8_t *output, uint64_t output_capacity, uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_create_sign_request(
    citizensdk_handle_t handle, uint16_t action,
    const citizensdk_account_id_t *signer_account_id,
    citizensdk_bytes_view_t review_payload, uint64_t ttl_seconds,
    uint8_t *output, uint64_t output_capacity, uint64_t *out_required);
/* 审核需要QR+CHAIN和准备好的、明确启动的验证链。 它通过普通请求/结果生命周期产生QR_REVIEW。 / Review requires QR+CHAIN and a ready, explicitly started verified chain.
 * It yields QR_REVIEW through the ordinary request/result lifecycle. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_review_qr_sign_request(
    citizensdk_handle_t handle, citizensdk_bytes_view_t sign_request,
    citizensdk_request_id_t *out_request_id);
/* 宿主App展示Core审阅事实并取得明确确认后调用；SDK不提供审阅界面。 / The host App shows the Core review facts and calls after obtaining a clear confirmation; SDK does not provide a review interface.
 * The same
 * instance's immutable review result is single-use; QR+SIGNING+CHAIN required.
 * Keep review_result alive until this call returns. Cancellation drains real
 * device authentication before completion and never emits a late signature. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_sign_qr_request(
    citizensdk_handle_t handle, citizensdk_result_handle_t review_result,
    citizensdk_request_id_t *out_request_id);
/* 有界且不含秘密的 QR_REVIEW/QR_SIGNED 扩展 JSON。 / QR_REVIEW/QR_SIGNED expanded JSON, bounded and secret-free. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_copy_qr(
    citizensdk_result_handle_t result,
    uint8_t *output, uint64_t output_capacity, uint64_t *out_required);
/* 纯验证只需要QR。 仅在之后准确写入64字节 响应绑定到此实例的请求，并原子化地消耗它。 / Pure verification needs QR only. Writes exactly 64 bytes only after the
 * response binds to this instance's request and atomically consumes it. */
/* 只验签同实例真实会话，不消费、不提交；后续消费仍复核全部条件。 / Only signature verification and instance real conversation, no consumption, no submission; follow-up consumption still reviews all conditions. */
CITIZENSDK_API int32_t citizensdk_qr_validate_sign_response(
    citizensdk_handle_t handle, citizensdk_bytes_view_t session_id,
    citizensdk_bytes_view_t sign_response);
CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_consume_sign_response_bytes(
    citizensdk_handle_t handle, citizensdk_bytes_view_t text, uint8_t *buffer, uint64_t capacity, uint64_t *required);

CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_consume_sign_response(
    citizensdk_handle_t handle, citizensdk_bytes_view_t sign_response,
    uint8_t *out_signature);
CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_cancel_sign_request(
    citizensdk_handle_t handle, citizensdk_bytes_view_t request_id,
    uint8_t *out_cancelled);
CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_encode_document(
    citizensdk_handle_t handle, citizensdk_bytes_view_t input_json,
    uint8_t *buffer, uint64_t capacity, uint64_t *out_required);
/* 原授权模板准备结果含reason及公开事实；不代表链上资格或签名授权成功。 / The preparation result of the original authorization template contains reason and public facts; it does not represent the success of on-chain qualification or signature authorization. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_prepare_account_authorization(
    citizensdk_handle_t handle, uint32_t action, citizensdk_bytes_view_t payload,
    citizensdk_bytes_view_t account_id_utf8, uint8_t *buffer, uint64_t capacity,
    uint64_t *out_required);

CITIZENSDK_API citizensdk_error_code_t citizensdk_qr_encode_account_id(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    uint8_t *output, uint64_t output_capacity, uint64_t *out_required);
/* 仍有请求或结果，或从实例自身回调调用时，Destroy 在拆卸前返回 BUSY，句柄保持可用。若有效句柄在拆卸开始后返回其他错误，则只允许继续拆卸：不得新建请求、更改回调或订阅，应重试 destroy。成功保证不再有后续回调。 / Destroy rejects outstanding requests/results and calls from the instance's
 * own callback with BUSY before teardown, leaving the handle usable. If a live
 * handle returns another error after teardown begins, it is teardown-only:
 * issue no new requests/callback changes/subscriptions and retry destroy.
 * Success guarantees no later callback. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_destroy(citizensdk_handle_t handle);

/* 回调由独立派发线程执行。替换时等待旧回调返回，已排队的旧代次事件绝不使用新 context。只有取消能力订阅并释放全部结果后才能清除回调。请求受理与回调控制线性化，冲突转换返回 BUSY。登记是提交点，即时状态通知按尽力交付，亦可同步查询。HISTORY_CHANGED (5) 是 SDK 自有交易执行监控发出的无载荷历史失效通知，应通过历史 API 读取最新快照。它只携带 sequence，request_id/result/capability_revision/reserved 均为零。移除 provider 前，stop 排空监控器、待处理宿主写入及自有订阅。事件指针只在回调期间有效。 / Callback execution uses one dedicated dispatch thread. Replacement waits
 * for an old callback to return; queued old-generation events never use the
 * new context. Clear only after capability unsubscription and after releasing
 * every result. Request acceptance and callback control are linearized; a
 * conflicting transition returns BUSY. Registration is the commit point and
 * its immediate state notifications are best-effort/queryable synchronously.
 * HISTORY_CHANGED (5) is a payloadless history invalidation from SDK-owned
 * transaction execution monitoring; read the history API for the latest snapshot.
 * It carries only sequence; request_id/result/capability_revision/reserved are
 * zero. Stop drains the monitor, pending host writes and owned subscriptions
 * before removing the provider. The event pointer is valid only during the callback. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_set_event_callback(
    citizensdk_handle_t handle, citizensdk_event_callback_t callback,
    void *context);

CITIZENSDK_API citizensdk_error_code_t citizensdk_get_capabilities(
    citizensdk_handle_t handle,
    citizensdk_capability_snapshot_t *out_snapshot);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_get_lifecycle(citizensdk_handle_t handle,
                         citizensdk_lifecycle_t *out_lifecycle);
/* 订阅和取消订阅通过有界事件路径发布并等待结束。从同实例回调内部调用任一个入口，会在更改监控状态前返回 BUSY；应在回调返回后执行控制调用。监控器安装或移除与回调控制、请求受理和 destroy 线性化；初始能力发布采用尽力交付。 / Subscribe and unsubscribe publish/join through the bounded event path.
 * Calling either from inside that instance's callback returns BUSY before
 * changing monitor state; perform the control call after callback return.
 * Monitor installation/removal is linearized with callback control, request
 * acceptance and destroy. Initial capability publication is best-effort. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_subscribe_capability_changes(citizensdk_handle_t handle);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_unsubscribe_capability_changes(citizensdk_handle_t handle);

/* 已受理异步请求恰好返回一个 REQUEST_COMPLETED 事件。回调可能与受理函数竞争并在其返回前执行；应按 event.request_id 路由，不得假设先观察到 out_request_id。受理时预留事件容量及唯一非零结果句柄；单调 ID 空间耗尽时，在返回请求 ID 之前失败。每个完成事件的 event.result 都必须检查并恰好释放一次。原始 extrinsic watch 与准备交易执行在受理后可取消；其他变更状态或原子请求的 cancel 返回 UNSUPPORTED，绝不虚假承诺回滚。执行取消采用协作方式：REQUEST_COMPLETED 等待已经进入的宿主 store/CAS 或金库操作真实返回。取消不等于撤回，也绝不清除持久 Pending/InBlock 或已证明的执行记录。 / Accepted asynchronous requests return exactly one REQUEST_COMPLETED event.
 * The callback may race with and run before the accepting function returns;
 * route by event.request_id and do not rely on out_request_id being observed
 * first. Acceptance pre-reserves its event capacity and unique nonzero result
 * handle; monotonic-space exhaustion fails before a request ID is returned.
 * Every completion event.result must be inspected and released once. Raw
 * extrinsic watch and prepared-transaction execution are cancellable after
 * acceptance; cancel on other state-mutating or atomic requests returns
 * UNSUPPORTED, so it never falsely promises rollback. Execution cancellation
 * is cooperative: REQUEST_COMPLETED waits for any already-entered
 * host store/CAS or vault operation to return. Cancellation is not withdrawal
 * and never clears a durable Pending/InBlock or proven execution record. */
/* 对于具有持久主机链存储的实例，启动恢复数据库 在提供商开始之前。 停止首先保留精确的修订快照； 持久性失败使取消订阅/服务/提供商未被触及。 足够的 仅会话存储使用显式导入/导出。 持久主机启动， 停止和导入使用独家请求允许：先前的请求必须完成， 以及后来的请求、控制和销毁返回BUSY直到完成。 / For instances with persistent host chain storage, start restores the database
 * before provider start. Stop first persists an exact revisioned snapshot;
 * persistence failure leaves unsubscribe/services/provider untouched. The
 * session-only store uses explicit import/export. Persistent host start,
 * stop and import use exclusive request admission: prior requests must finish,
 * and later requests, controls and destroy return BUSY through completion. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_start(citizensdk_handle_t handle,
                 citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_stop(citizensdk_handle_t handle,
                citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_cancel_request(citizensdk_handle_t handle,
                          citizensdk_request_id_t request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_refresh_capabilities(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);

CITIZENSDK_API citizensdk_error_code_t citizensdk_get_best_head(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_finalized_head(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
/* 一份类型化 smoldot 快照；以 is_usable 为权威。 / One typed smoldot snapshot; is_usable is authoritative. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_sync_status(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_finalized_block_at(
    citizensdk_handle_t handle, uint64_t number,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_resolve_finalized_block(
    citizensdk_handle_t handle, const uint8_t *hash_32, uint64_t number,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_block_header_at(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_block_body_at(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    citizensdk_request_id_t *out_request_id);
/* 协议级原始System.Events；仅完成块。 / Protocol-level raw System.Events; finalized blocks only. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_system_events_at(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    citizensdk_request_id_t *out_request_id);
/* 纯编解码。使用准确区块的 Runtime metadata，完整消费 System.Events。 / Pure coding and decoding. Use the Runtime metadata of accurate blocks to consume System.Events completely. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_decode_system_events(
    citizensdk_bytes_view_t metadata,
    citizensdk_bytes_view_t events,
    uint8_t *output,
    uint64_t capacity,
    uint64_t *out_required);

/* 完整 SCALE extrinsic 的 Blake2-256。 / Blake2-256 of complete SCALE extrinsic. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_hash_extrinsic(
    citizensdk_bytes_view_t extrinsic, uint8_t *out_hash_32);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_storage_at(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    citizensdk_bytes_view_t key, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_storage_batch_at(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    const citizensdk_bytes_view_t *keys, uint32_t key_count,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_storage_keys_paged(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *finalized_block,
    citizensdk_bytes_view_t prefix, uint8_t has_start_key,
    citizensdk_bytes_view_t start_key, uint32_t limit,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_call_runtime_api(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    citizensdk_bytes_view_t method, citizensdk_bytes_view_t arguments,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_runtime_context_at(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    citizensdk_request_id_t *out_request_id);

/* 类型化公开账户状态。nonce 是准确 best 块的 Runtime 状态，不是交易池租约。保留的费用快照可与 citizensdk_result_estimate_fee 复用，以遵循 SDK 的准确舍入语义。 / Typed public account state. Nonce is exact-best Runtime state, not a
 * transaction-pool lease. The retained fee snapshot can be reused with
 * citizensdk_result_estimate_fee for the SDK's exact rounding semantics. */
/* 发行包链身份：同步写入 32 字节；要求 chain 已编译且已选择，不要求启动/联网。 / Distribution packet chain identity: synchronously write 32 bytes; require that the chain has been compiled and selected, and does not require startup/networking.
 * out_genesis_hash 不可为 NULL；调用期间不得并发销毁实例。 / out_genesis_hash cannot be NULL; the destruction instance must not be sent at the same time during the call. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_genesis_hash(
    citizensdk_handle_t handle, uint8_t *out_genesis_hash);
/* 接受 0..1990 项，保留输入顺序和重复项，全部余额绑定同一 finalized 块。 / Accept 0..1990 items, keep the input order and duplicate items, and bind all balances to the same finalized block.
 * account_count 为 0 时 account_ids 可为 NULL；仍校验模块/生命周期，零存储读取。 / When account_count is 0, account_ids can be NULL; still check module/lifecycle, zero storage reading.
 * 非空数组在受理前复制；错误不产生部分余额。有限请求不支持取消，销毁前必须排空。 / Copy nonempty arrays before acceptance; errors produce no partial balances. Bounded requests cannot be cancelled and must drain before destruction. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_finalized_account_balances(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_ids,
    uint32_t account_count, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_get_finalized_account_balance(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_account_nonce(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_best_fee_snapshot(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);

/* 无UI同步校验：input_kind为PASSWORD或MNEMONIC；密码的word_count须为0， / No UI synchronous verification: input_kind is PASSWORD or MNEMONIC; the word_count of the password must be 0,
 * 助记词须为12/18/24。校验无效也返回OK与原因/位置；ABI参数错误返回错误码。 / The mnemonic phrase must be 12/18/24. Invalid verification also returns OK and reason/position; ABI parameter error returns the error code.
 * 输入最多1024字节，不保存或回显；position不适用时为UINT32_MAX。 / Input up to 1024 bytes, do not save or echo; UINT32_MAX when position is not applicable.
 * out_validation须预置完整struct_size/abi_version。 / Out_validation must be preset to complete struct_size/abi_version. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_validate_wallet_input(
    uint32_t input_kind, citizensdk_bytes_view_t input,
    citizensdk_wallet_word_count_t word_count,
    citizensdk_wallet_input_validation_v1_t *out_validation);

/* 前缀仅接受小写 ASCII，空前缀返回空。最多六个官方词表候选，以 LF 分隔， / The prefix only accepts lowercase ASCII, and the empty prefix returns empty. Up to six official word list candidates, separated by LF,
 * 无尾随 LF/NUL。NULL/0 查询字节数；容量不足仅写 out_required，不部分写。 / No tailing LF/NUL. NULL/0 query the number of bytes; if the capacity is insufficient, only write out_required, do not write in part.
 * 候选是公开词表内容，不是输入、助记词或规范化密码的回传。 / The candidate is the content of the public word list, not the input, mnemonic phrase or the return of the standardized password. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_word_suggestions(
    citizensdk_bytes_view_t prefix, uint8_t *buffer, uint64_t capacity,
    uint64_t *out_required);

/* 钱包秘密输入只在受理调用期间被借用，且立即复制到 Rust 清零缓冲区。它们是无 NUL 终止符的原始 UTF-8 字节；不返回 mini-secret、私钥或独立已签名 extrinsic。 / Wallet secret inputs are borrowed only for the accepting call and copied
 * immediately into Rust zeroizing buffers. They are raw UTF-8 bytes without a
 * NUL terminator. No mini-secret/private key or standalone signed extrinsic is
 * returned. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_wallet_profile(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
/* 统一且不含秘密的冷热账户目录。账户使用同一全局排列，首项是默认账户；本版本刻意不暴露未经授权的默认账户变更。 / Unified secret-free hot/cold catalog. Accounts use one global order and its
 * first item is the default account. This version deliberately exposes no
 * unauthorised default-account mutation. */
/* 同次已验证 finalized 范围；out_block 为 NULL 时只返回数量。 / The finalized range has been verified at the same time; when out_block is NULL, only the quantity is returned. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_finalized_block_range(
    citizensdk_handle_t handle, uint64_t start, uint64_t end,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_block_range(
    citizensdk_result_handle_t result, uint32_t index, uint32_t *out_count,
    citizensdk_block_ref_t *out_block);

/* 公开协议编码，不读链、不签名。 / Public protocol coding, no reading chain, no signature. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_chain_codec(
    citizensdk_bytes_view_t metadata, citizensdk_bytes_view_t request,
    uint8_t *output, uint64_t capacity, uint64_t *out_required);

CITIZENSDK_API citizensdk_error_code_t citizensdk_get_wallet_state(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
/* 保留同实例成功WalletState为独立拥有的结果引用，仍用result_release释放。 / Keep the successful WalletState of the same instance as an independent result reference, and still release it with result_release.
 * SDK销毁前须释放；不重读数据库、不接受宿主构造的原记录。 / SDK must be released before destruction; do not re-read the database and do not accept the original record constructed by the host. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_retain(
    citizensdk_handle_t handle, citizensdk_result_handle_t result,
    citizensdk_result_handle_t *out_retained_result);
/* 本次删除提交的公开账户标识，与同一结果中的 removed_account_count 对齐。 / The public account logo submitted for this deletion is aligned with the removed_account_count in the same result. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_get_removed_account(
    citizensdk_result_handle_t result, uint32_t index,
    citizensdk_account_id_t *out_account);
/* 同次异常事实；out_info预置完整size/version。文本field仅1=钱包名、2=地址。 / The same abnormal fact; out_info preset the complete size/version. Text field only 1 = wallet name, 2 = address.
 * NULL/0查询长度；短缓冲、错误类型、越界均不修改任何输出。 / NULL/0 query length; short buffer, error type, and cross-border do not modify any output. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_get_diagnostic_count(
    citizensdk_result_handle_t result, uint32_t *out_count);
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_get_diagnostic_at(
    citizensdk_result_handle_t result, uint32_t index,
    citizensdk_wallet_diagnostic_info_v1_t *out_info);
/* 只从同一快照的可信精确目标复制公开账户，错误或越界不改输出。 / Only copy the public account from the trusted and accurate target of the same snapshot, and the output will not be changed if there is an error or cross the boundary.
 * 不返回SecretRef或代际；该投影不是删除授权，实际操作仍复核原记录。 / Do not return to SecretRef or intergenerational; the projection does not delete the authorization, and the actual operation still reviews the original record. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_get_diagnostic_cleanup_account(
    citizensdk_result_handle_t result, uint32_t index, uint32_t account_index,
    citizensdk_account_id_t *out_account_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_copy_diagnostic_text(
    citizensdk_result_handle_t result, uint32_t index, uint32_t field,
    uint8_t *buffer, uint64_t capacity, uint64_t *out_required);
/* 接纳时复制该真实快照中的异常记录，执行时复核修订及原字段。 / Copy the abnormal record in the real snapshot when accepting, and review the revision and the original field when executing.
 * 释放inspection不取消已接纳请求；热验证仍需真实签名/验签及设备认证。 / Release inspection does not cancel the accepted request; hot verification still requires real signature/signature verification and device authentication.
 * 删除沿同一精确cleanup，不授权删除无法证明归属的秘密。 / Delete the same precise cleanup, and do not authorize the deletion of secrets that cannot prove ownership. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_repair_hot_wallet(
    citizensdk_handle_t handle, citizensdk_result_handle_t inspection,
    uint32_t wallet_index, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_rename_diagnostic_wallet(
    citizensdk_handle_t handle, citizensdk_result_handle_t inspection,
    uint32_t wallet_index, citizensdk_bytes_view_t name,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_delete_diagnostic_wallet(
    citizensdk_handle_t handle, citizensdk_result_handle_t inspection,
    uint32_t wallet_index, citizensdk_request_id_t *out_request_id);
/* 钱包级名称与付款选择共享目录CAS，不更改账户名、默认顺序或热当前账户。 / The wallet-level name and payment selection share the directory CAS, without changing the account name, default order or hot current account.
 * expected_revision不匹配返回Conflict；两操作均不触发签名或金库查询。 / Expected_revision does not match and returns Conflict; both operations do not trigger signatures or vault queries. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_set_active_wallet(
    citizensdk_handle_t handle, uint64_t expected_revision, uint32_t wallet_index,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_rename_wallet(
    citizensdk_handle_t handle, uint64_t expected_revision, uint32_t wallet_index,
    citizensdk_bytes_view_t name, citizensdk_request_id_t *out_request_id);
/* 只读取同一结果，不二次查库；无选择为present=0/index=0；无热钱包名为零长。 / Only read the same result and do not check the library twice; if there is no choice, present=0/index=0; the name of the non-hot wallet is zero length.
 * 全部输出先校验，失败不部分写入；copy_name支持buffer=NULL/capacity=0长度查询。 / All output is checked first, and the failure is not partially written; copy_name supports buffer=NULL/capacity=0 length query. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_get_active_wallet(
    citizensdk_result_handle_t result, uint8_t *out_present, uint32_t *out_wallet_index);
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_profile_copy_name(
    citizensdk_result_handle_t result, uint8_t *buffer, uint64_t capacity, uint64_t *out_required);


/* open只接纳资源；reveal在真实授权后最多交付一次。 / Open only accepts resources; Reveal can be delivered at most once after real authorization.
 * cancel撤销迟到交付；finish在宿主清屏/清理副本后请求关闭。 / Cancel late delivery; finish requests to close after the host clears the screen/cleans up the copy.
 * 普通request只有在finish及准备/认证/回调均排空后结束，不能提前释放context。 / Ordinary requests end only after finish and preparation/authentication/callbacks all drain; do not release context prematurely. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_private_key_open(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    const citizensdk_private_key_receiver_v1_t *receiver,
    uint64_t *out_secret_id, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_private_key_reveal(
    citizensdk_handle_t handle, uint64_t secret_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_private_key_cancel(
    citizensdk_handle_t handle, uint64_t secret_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_private_key_finish(
    citizensdk_handle_t handle, uint64_t secret_id);
/* 同一result中的初始化事实：EMPTY=0、READY=1、RECOVERING=2。 / Initialization facts in the same result: EMPTY=0, READY=1, RECOVERING=2.
 * cleanup_pending为0/1；错误不写输出，不扩长原wallet_state_info结构。 / Cleanup_pending is 0/1; the error does not write the output, and does not expand the original wallet_state_info structure. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_wallet_state_get_initialization(
    citizensdk_result_handle_t result, uint32_t *out_initialization_state,
    uint8_t *out_cleanup_pending);
CITIZENSDK_API citizensdk_error_code_t citizensdk_import_cold_account_id(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_bytes_view_t name, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_import_cold_account_cc58(
    citizensdk_handle_t handle, citizensdk_bytes_view_t cc58_address,
    citizensdk_bytes_view_t name, citizensdk_request_id_t *out_request_id);
/* 乐观并发与首项不变规则，使普通重排路径无法接受过期写入或改变默认账户。 / Optimistic concurrency and the unchanged-first-item rule close the ordinary
 * reorder path against stale writes and default-account changes. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_reorder_wallet_accounts_without_default_change(
    citizensdk_handle_t handle, uint64_t expected_revision,
    const citizensdk_account_id_t *account_ids, uint32_t account_count,
    citizensdk_request_id_t *out_request_id);
/* 独立于产品的签名。有效负载/域是不透明的位元组；操作是 仅由QR_V1携带，永远不会被Core解释或允许列出。 足够的 持久钱包目录选择热库签名或冷外部 会议。 TTL是1..300秒。 / Product-independent signing. payload/domain are opaque bytes; action is
 * carried only by QR_V1 and is never interpreted or allowlisted by Core. The
 * persisted wallet catalog selects hot Vault signing or a cold external
 * session. TTL is 1..300 seconds. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_begin_signing(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_bytes_view_t payload, citizensdk_signing_transform_t transform,
    citizensdk_bytes_view_t domain,
    citizensdk_external_signer_transport_t external_signer_transport,
    uint16_t opaque_action, uint64_t ttl_seconds,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_consume_external_signature(
    citizensdk_handle_t handle, citizensdk_bytes_view_t session_id,
    citizensdk_bytes_view_t response,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_cancel_signing_session(
    citizensdk_handle_t handle, citizensdk_bytes_view_t session_id,
    uint8_t *out_cancelled);
/* 默认账户变更属于 SDK 钱包变更，旧默认账户签署完整排列；调用方不能注入签名者、动作、载荷或原始默认账户 setter。冷模式复用既有独立 CitizenWallet 的 QR_V1 动作 12 适配器。 / Default-account changes are SDK wallet mutations. The old default signs the
 * full permutation; callers cannot inject the signer, action, payload or a raw
 * default setter. Cold mode uses the existing independent CitizenWallet's
 * QR_V1 action 12 adapter. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_begin_default_account_change(
    citizensdk_handle_t handle, uint64_t expected_revision,
    const citizensdk_account_id_t *account_ids, uint32_t account_count,
    uint64_t ttl_seconds, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_consume_default_account_change(
    citizensdk_handle_t handle, citizensdk_bytes_view_t session_id,
    citizensdk_bytes_view_t response,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_rename_account(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_bytes_view_t name, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_delete_account(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API uint32_t citizensdk_default_account_algorithm(void);

CITIZENSDK_API citizensdk_error_code_t citizensdk_prepare_wallet_creation(
    citizensdk_handle_t handle, citizensdk_wallet_word_count_t word_count,
    citizensdk_bytes_view_t password,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_prepared_wallet_copy_mnemonic(
    citizensdk_handle_t handle,
    citizensdk_prepared_wallet_handle_t prepared_wallet, uint8_t *buffer,
    uint64_t capacity, uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_prepared_wallet_release(
    citizensdk_handle_t handle,
    citizensdk_prepared_wallet_handle_t prepared_wallet);
CITIZENSDK_API citizensdk_error_code_t citizensdk_commit_wallet_creation(
    citizensdk_handle_t handle,
    citizensdk_prepared_wallet_handle_t prepared_wallet,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_import_wallet(
    citizensdk_handle_t handle, citizensdk_bytes_view_t mnemonic,
    citizensdk_bytes_view_t password,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_add_wallet_accounts(
    citizensdk_handle_t handle, citizensdk_bytes_view_t mnemonic,
    citizensdk_bytes_view_t password, const uint32_t *indices,
    uint32_t index_count, citizensdk_request_id_t *out_request_id);
/* 显式下一编号与指定追加均返回本次提交的WALLET_PROFILE，不能用空indices表示。 / Both the explicit next number and the specified addition return the WALLET_PROFILE submitted this time, which cannot be represented by empty indices. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_add_next_wallet_account(
    citizensdk_handle_t handle, citizensdk_bytes_view_t mnemonic,
    citizensdk_bytes_view_t password, citizensdk_request_id_t *out_request_id);
/* 按签名方式独立追加：0为当前构建默认值，1为经典，2为量子。 / Add independently according to the signature method: 0 is the default value of the current construction, 1 is the classic, and 2 is the quantum. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_add_wallet_accounts_with_algorithm(
    citizensdk_handle_t handle, citizensdk_bytes_view_t mnemonic,
    citizensdk_bytes_view_t password, const uint32_t *indices,
    uint32_t index_count, uint32_t algorithm, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_add_next_wallet_account_with_algorithm(
    citizensdk_handle_t handle, citizensdk_bytes_view_t mnemonic,
    citizensdk_bytes_view_t password, uint32_t algorithm, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_set_active_wallet_account(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_rename_wallet_account(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_bytes_view_t name,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_delete_wallet_account(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_delete_wallet(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
/* 签名删除在同一钱包代际内完成认证/签名/验签；不改变原delete擦除入口。 / Signature deletion completes authentication/signature/signature verification within the same wallet generation; do not change the original delete erase entrance. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_sign_and_delete_wallet(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_reconcile_wallet_cleanup(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_sign_wallet_payload(
    citizensdk_handle_t handle, const citizensdk_account_id_t *account_id,
    citizensdk_bytes_view_t message,
    citizensdk_request_id_t *out_request_id);

/* 独立于产品的交易准备。 call_data是一个完整的规范不透明的SCALE 1的RuntimeCall..1MiB。 核心读取最好的运行时和源nonce；呼叫者不能 提供nonce、era、tip、signer bytes、选项对象或应用程序操作。 / Product-independent transaction preparation. call_data is one complete canonical opaque SCALE
 * RuntimeCall of 1..1MiB. Core reads the exact best runtime and source nonce; callers cannot
 * provide nonce, era, tip, signer bytes, an options object, or an application action. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_prepare_transaction(
    citizensdk_handle_t handle,
    const citizensdk_account_id_t *source_account_id,
    citizensdk_bytes_view_t call_data,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_prepared_transaction_release(
    citizensdk_handle_t handle,
    citizensdk_prepared_transaction_handle_t prepared_transaction);
CITIZENSDK_API citizensdk_error_code_t citizensdk_execute_prepared_transaction(
    citizensdk_handle_t handle,
    citizensdk_prepared_transaction_handle_t prepared_transaction,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_transaction_execution_consume_qr_response(
    citizensdk_handle_t handle,
    const citizensdk_transaction_execution_id_t *execution_id,
    citizensdk_bytes_view_t response,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_transaction_execution_cancel(
    citizensdk_handle_t handle,
    const citizensdk_transaction_execution_id_t *execution_id);

/* 仅读取SDK提交的通用交易事实。 应用程序保持 目的地、数量、备注、方向和托盘/事件投影。 / Reads only SDK-submitted generic transaction facts. Applications keep
 * destination, amount, remark, direction and pallet/event projections. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_get_transaction_history(
    citizensdk_handle_t handle,
    const citizensdk_transaction_execution_id_t *before_execution_id,
    uint32_t limit, citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_sync_transaction_history(
    citizensdk_handle_t handle, citizensdk_request_id_t *out_request_id);

CITIZENSDK_API citizensdk_error_code_t citizensdk_submit_extrinsic(
    citizensdk_handle_t handle, citizensdk_bytes_view_t signed_extrinsic,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_watch_extrinsic(
    citizensdk_handle_t handle, citizensdk_bytes_view_t signed_extrinsic,
    citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_verify_transaction_at(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *block,
    citizensdk_bytes_view_t signed_extrinsic, const uint8_t *submitted_hash_32,
    citizensdk_request_id_t *out_request_id);

/* 配置宿主存储时，导出在完成前持久化同一稳定快照； / When configuring the host storage, the same stable snapshot is persistent before the export is completed;
 * 未配置宿主存储时，只返回当前会话的快照，不写入持久存储。 / When the host storage is not configured, only the snapshot of the current session is returned, not written to the persistent storage. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_export_state(citizensdk_handle_t handle,
                        citizensdk_request_id_t *out_request_id);
CITIZENSDK_API citizensdk_error_code_t citizensdk_import_state(
    citizensdk_handle_t handle, const citizensdk_block_ref_t *finalized,
    uint32_t format_version, citizensdk_bytes_view_t database,
    citizensdk_request_id_t *out_request_id);

CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_info(
    citizensdk_result_handle_t result, citizensdk_result_info_t *out_info);
/* 仅适用于已经就绪的失败结果；拒绝成功结果及已释放句柄。 / Available only for a ready failed result; success and released handles are rejected. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_failure_stage(
    citizensdk_result_handle_t result, citizensdk_failure_stage_t *out_stage);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_copy_error_message(citizensdk_result_handle_t result,
                                     uint8_t *buffer, uint64_t capacity,
                                     uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_block_ref(
    citizensdk_result_handle_t result, citizensdk_block_ref_t *out_block);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_sync_status(
    citizensdk_result_handle_t result,
    citizensdk_chain_sync_status_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_block_header(
    citizensdk_result_handle_t result, citizensdk_block_header_info_t *out_info,
    uint8_t *digest_buffer, uint64_t digest_capacity,
    uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_block_body_info(
    citizensdk_result_handle_t result, citizensdk_block_body_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_copy_block_body_extrinsic(
    citizensdk_result_handle_t result, uint32_t index, uint8_t *buffer,
    uint64_t capacity, uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_copy_storage(
    citizensdk_result_handle_t result, uint8_t *out_present, uint8_t *buffer,
    uint64_t capacity, uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_storage_batch_count(citizensdk_result_handle_t result,
                                          uint32_t *out_count);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_copy_storage_batch_item(citizensdk_result_handle_t result,
                                          uint32_t index,
                                          uint8_t *out_present,
                                          uint8_t *buffer, uint64_t capacity,
                                          uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_runtime_context(
    citizensdk_result_handle_t result,
    citizensdk_runtime_context_info_t *out_info, uint8_t *metadata_buffer,
    uint64_t metadata_capacity, uint64_t *out_required);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_hash(citizensdk_result_handle_t result,
                           uint8_t *out_hash_32);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_execution(
    citizensdk_result_handle_t result, citizensdk_execution_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_watch_event(
    citizensdk_result_handle_t result, citizensdk_watch_event_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_exported_state(
    citizensdk_result_handle_t result,
    citizensdk_exported_state_info_t *out_info, uint8_t *database_buffer,
    uint64_t database_capacity, uint64_t *out_required);

CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_account_balance(
    citizensdk_result_handle_t result,
    citizensdk_account_balance_info_t *out_info);
/* 仅接受 ACCOUNT_BALANCES 结果；越界、错误结果或 ABI 前缀无效时不修改输出。 / Only ACCOUNT_BALANCES results are accepted; do not modify the output when the boundary is crossed, wrong results or the ABI prefix is invalid. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_account_balance_count(
    citizensdk_result_handle_t result, uint32_t *out_count);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_account_balance_at(
    citizensdk_result_handle_t result, uint32_t index,
    citizensdk_account_balance_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_account_nonce(
    citizensdk_result_handle_t result,
    citizensdk_account_nonce_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_fee_snapshot(
    citizensdk_result_handle_t result,
    citizensdk_fee_snapshot_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_estimate_fee(
    citizensdk_result_handle_t result, citizensdk_u128_t amount_fen,
    citizensdk_u128_t *out_estimated_fee_fen,
    citizensdk_u128_t *out_minimum_self_pay_fen);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_wallet_profile(
    citizensdk_result_handle_t result,
    citizensdk_wallet_profile_info_t *out_info);
/* 配置文件获取器也接受WALLET_STATE，并投射其可选的热 简介；国家账户获取者保持全球热/冷秩序。 / The profile getter also accepts WALLET_STATE and projects its optional hot
 * profile; state-account getters preserve the global hot/cold order. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_wallet_state(
    citizensdk_result_handle_t result,
    citizensdk_wallet_state_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_wallet_state_account(
    citizensdk_result_handle_t result, uint32_t index,
    citizensdk_wallet_state_account_info_t *out_info, uint8_t *cc58_buffer,
    uint64_t cc58_capacity, uint64_t *out_cc58_required,
    uint8_t *name_buffer, uint64_t name_capacity,
    uint64_t *out_name_required);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_signing_outcome(
    citizensdk_result_handle_t result,
    citizensdk_signing_outcome_info_t *out_info, uint8_t *signature_buffer,
    uint64_t signature_capacity, uint64_t *out_signature_required,
    uint8_t *session_id_buffer, uint64_t session_id_capacity,
    uint64_t *out_session_id_required, uint8_t *transport_request_buffer,
    uint64_t transport_request_capacity,
    uint64_t *out_transport_request_required);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_default_account_change(
    citizensdk_result_handle_t result,
    citizensdk_default_account_change_info_t *out_info,
    uint8_t *session_id_buffer, uint64_t session_id_capacity,
    uint64_t *out_session_id_required, uint8_t *transport_request_buffer,
    uint64_t transport_request_capacity,
    uint64_t *out_transport_request_required);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_wallet_account_count(citizensdk_result_handle_t result,
                                           uint32_t *out_count);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_wallet_account(
    citizensdk_result_handle_t result, uint32_t index,
    citizensdk_wallet_account_info_t *out_info, uint8_t *cc58_buffer,
    uint64_t cc58_capacity, uint64_t *out_cc58_required,
    uint8_t *name_buffer, uint64_t name_capacity,
    uint64_t *out_name_required);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_signature_bytes(
    citizensdk_result_handle_t result, uint8_t *buffer, uint64_t capacity, uint64_t *required);

CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_signature(
    citizensdk_result_handle_t result, uint8_t *out_signature_64);
CITIZENSDK_API citizensdk_error_code_t citizensdk_result_get_prepared_wallet(
    citizensdk_result_handle_t result,
    citizensdk_prepared_wallet_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_prepared_transaction(
    citizensdk_result_handle_t result,
    citizensdk_prepared_transaction_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_transaction_execution(
    citizensdk_result_handle_t result,
    citizensdk_transaction_execution_info_t *out_info,
    uint8_t *session_id_buffer, uint64_t session_id_capacity,
    uint64_t *out_session_id_required, uint8_t *transport_request_buffer,
    uint64_t transport_request_capacity,
    uint64_t *out_transport_request_required, uint8_t *reason_buffer,
    uint64_t reason_capacity, uint64_t *out_reason_required);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_transaction_history_page(
    citizensdk_result_handle_t result,
    citizensdk_transaction_history_page_info_t *out_info);
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_get_transaction_history_record(
    citizensdk_result_handle_t result, uint32_t index,
    citizensdk_transaction_history_record_info_t *out_info,
    uint8_t *reason_buffer, uint64_t reason_capacity,
    uint64_t *out_reason_required);

/* 重复释放稳定返回 INVALID_HANDLE，而不是未定义行为。 / Double release is a stable INVALID_HANDLE error, not undefined behavior. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_result_release(citizensdk_result_handle_t result);

/* 同步呼叫诊断。 查询buffer=NULL/capacity=0返回OK 在写out_required之后。 复制的UTF-8字节不是NUL终止的。 / Synchronous-call diagnostic. Query with buffer=NULL/capacity=0 returns OK
 * after writing out_required. Copied UTF-8 bytes are not NUL-terminated. */
CITIZENSDK_API citizensdk_error_code_t
citizensdk_last_error_copy(uint8_t *buffer, uint64_t capacity,
                           uint64_t *out_required);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* CITIZENSDK_H */
