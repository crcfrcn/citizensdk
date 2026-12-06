// 定义公开C接口和宿主存储所需的值、枚举及固定布局。 / Define the values, enumerations and fixed layouts required for public C interfaces and host storage.

#ifndef CITIZENSDK_TYPES_H
#define CITIZENSDK_TYPES_H

#include <stdint.h>
#include <stdbool.h>

/* 本头文件是CitizenSDK跨语言公共C ABI类型、常量、结构布局与所有权合同的唯一真源。 / This header file is the only true source of CitizensDK cross-language public C ABI types, constants, structural layouts and ownership contracts. */

/* 公开数值常量直接使用带类型的字面量，使 C、C++ 和 Swift 都消费同一组导出 ABI 名称，无需各平台另建投影。 / Public numeric constants use direct typed literals so C, C++ and Swift all
 * consume the same exported ABI names without platform-specific projections. */

#define CITIZENSDK_ABI_VERSION 4U
#define CITIZENSDK_CAPABILITY_COUNT 10U

/* 不可变的实例模块选择。 交易和历史需要链条。 钱包可以在内部重复使用加密货币，而不启用公共签名API。 / Immutable instance module selection. Transactions and history require chain.
 * Wallet may reuse crypto internally without enabling the public signing API. */
#define CITIZENSDK_MODULE_WALLET 1U
#define CITIZENSDK_MODULE_SIGNING 2U
#define CITIZENSDK_MODULE_CHAIN 4U
#define CITIZENSDK_MODULE_TRANSACTIONS 8U
#define CITIZENSDK_MODULE_HISTORY 16U
#define CITIZENSDK_MODULE_QR 32U
#define CITIZENSDK_MODULE_FULL 63U

typedef uint64_t citizensdk_handle_t;
typedef uint64_t citizensdk_request_id_t;
typedef uint64_t citizensdk_result_handle_t;
typedef uint64_t citizensdk_prepared_wallet_handle_t;
typedef uint64_t citizensdk_prepared_transaction_handle_t;
typedef struct citizensdk_transaction_execution_id {
  uint8_t bytes[16];
} citizensdk_transaction_execution_id_t;

typedef int32_t citizensdk_error_code_t;
#define CITIZENSDK_OK 0
#define CITIZENSDK_ERROR_INVALID_ARGUMENT 1
#define CITIZENSDK_ERROR_INVALID_HANDLE 2
#define CITIZENSDK_ERROR_INVALID_STATE 3
#define CITIZENSDK_ERROR_UNSUPPORTED 4
#define CITIZENSDK_ERROR_UNAVAILABLE 5
#define CITIZENSDK_ERROR_NOT_READY 6
#define CITIZENSDK_ERROR_NOT_FOUND 7
#define CITIZENSDK_ERROR_CONFLICT 8
#define CITIZENSDK_ERROR_INTEGRITY 9
#define CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED 10
#define CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED 11
#define CITIZENSDK_ERROR_KEY_INVALIDATED 12
#define CITIZENSDK_ERROR_PERMISSION_DENIED 13
#define CITIZENSDK_ERROR_STORAGE 14
#define CITIZENSDK_ERROR_NETWORK 15
#define CITIZENSDK_ERROR_DECODE 16
#define CITIZENSDK_ERROR_TIMEOUT 17
#define CITIZENSDK_ERROR_BUSY 18
#define CITIZENSDK_ERROR_QUEUE_FULL 19
#define CITIZENSDK_ERROR_INTERNAL 20
#define CITIZENSDK_ERROR_PANIC 21
#define CITIZENSDK_ERROR_CANCELLED 22

typedef uint32_t citizensdk_failure_stage_t;
#define CITIZENSDK_FAILURE_STAGE_ADMISSION 1U
#define CITIZENSDK_FAILURE_STAGE_VALIDATION 2U
#define CITIZENSDK_FAILURE_STAGE_AUTHENTICATION 3U
#define CITIZENSDK_FAILURE_STAGE_PERSISTENCE 4U
#define CITIZENSDK_FAILURE_STAGE_PROVIDER 5U
#define CITIZENSDK_FAILURE_STAGE_VERIFICATION 6U
#define CITIZENSDK_FAILURE_STAGE_CANCELLATION 7U
#define CITIZENSDK_FAILURE_STAGE_TEARDOWN 8U

typedef uint32_t citizensdk_lifecycle_t;
#define CITIZENSDK_LIFECYCLE_CREATED 1U
#define CITIZENSDK_LIFECYCLE_IMPORTING_STATE 2U
#define CITIZENSDK_LIFECYCLE_STARTING 3U
#define CITIZENSDK_LIFECYCLE_RUNNING 4U
#define CITIZENSDK_LIFECYCLE_START_FAILED 5U
#define CITIZENSDK_LIFECYCLE_STOPPED 6U
#define CITIZENSDK_LIFECYCLE_DISPOSED 7U

typedef uint32_t citizensdk_finality_t;
#define CITIZENSDK_FINALITY_BEST 1U
#define CITIZENSDK_FINALITY_FINALIZED 2U

typedef uint32_t citizensdk_capability_name_t;
#define CITIZENSDK_CAPABILITY_CHAIN_READ 1U
#define CITIZENSDK_CAPABILITY_TRANSACTION_BUILD 2U
#define CITIZENSDK_CAPABILITY_TRANSACTION_SUBMIT 3U
#define CITIZENSDK_CAPABILITY_TRANSACTION_VERIFY 4U
#define CITIZENSDK_CAPABILITY_WALLET_PROFILE 5U
#define CITIZENSDK_CAPABILITY_LOCAL_SIGNING 6U
#define CITIZENSDK_CAPABILITY_HARDWARE_VAULT 7U
#define CITIZENSDK_CAPABILITY_USER_AUTHENTICATION 8U
#define CITIZENSDK_CAPABILITY_HISTORY 9U
#define CITIZENSDK_CAPABILITY_BACKGROUND_SYNC 10U

typedef uint32_t citizensdk_capability_reason_t;
#define CITIZENSDK_CAPABILITY_REASON_NONE 0U
#define CITIZENSDK_CAPABILITY_REASON_BUILD_UNSUPPORTED 1U
#define CITIZENSDK_CAPABILITY_REASON_DEVICE_UNAVAILABLE 2U
#define CITIZENSDK_CAPABILITY_REASON_HOST_DISABLED 3U
#define CITIZENSDK_CAPABILITY_REASON_ENGINE_NOT_RUNNING 4U
#define CITIZENSDK_CAPABILITY_REASON_DEPENDENCY_NOT_READY 5U
#define CITIZENSDK_CAPABILITY_REASON_USER_AUTHENTICATION_REQUIRED 6U
#define CITIZENSDK_CAPABILITY_REASON_VAULT_LOCKED 7U
#define CITIZENSDK_CAPABILITY_REASON_CHAIN_STARTING 8U
#define CITIZENSDK_CAPABILITY_REASON_CHAIN_UNSYNCED 9U
#define CITIZENSDK_CAPABILITY_REASON_STORAGE_UNAVAILABLE 10U

typedef uint32_t citizensdk_event_type_t;
#define CITIZENSDK_EVENT_REQUEST_COMPLETED 1U
#define CITIZENSDK_EVENT_WATCH_UPDATE 2U
#define CITIZENSDK_EVENT_CAPABILITIES_CHANGED 3U
#define CITIZENSDK_EVENT_LIFECYCLE_CHANGED 4U
/* 无有效载荷无效；request_id/结果/capability_revision/保留为零。 / Payloadless invalidation; request_id/result/capability_revision/reserved are zero. */
#define CITIZENSDK_EVENT_HISTORY_CHANGED 5U
/* 经过验证的最终块更改；结果是接收器拥有的BLOCK_REF。 / Verified finalized block change; result is a BLOCK_REF owned by the receiver. */
#define CITIZENSDK_EVENT_FINALIZED_BLOCK_CHANGED 6U
/* 无payload钱包失效通知；sequence以外的请求/result/revision/reserved均为零。 / No payload wallet invalidation notification; requests other than sequence /result/revision/reserved are all zero. */
#define CITIZENSDK_EVENT_WALLET_CHANGED 7U

typedef uint32_t citizensdk_result_kind_t;
#define CITIZENSDK_RESULT_EMPTY 0U
#define CITIZENSDK_RESULT_BLOCK_REF 1U
#define CITIZENSDK_RESULT_STORAGE_VALUE 2U
#define CITIZENSDK_RESULT_STORAGE_BATCH 3U
#define CITIZENSDK_RESULT_RUNTIME_CONTEXT 4U
#define CITIZENSDK_RESULT_EXTRINSIC_HASH 5U
#define CITIZENSDK_RESULT_EXECUTION_CONCLUSION 6U
#define CITIZENSDK_RESULT_WATCH_EVENT 7U
#define CITIZENSDK_RESULT_EXPORTED_STATE 8U
#define CITIZENSDK_RESULT_ACCOUNT_BALANCE 9U
#define CITIZENSDK_RESULT_ACCOUNT_NONCE 10U
#define CITIZENSDK_RESULT_FEE_SNAPSHOT 11U
#define CITIZENSDK_RESULT_WALLET_PROFILE 12U
/* 原ABI数值保留且不复用；现行追加只产生完整WalletProfile结果。 / The original ABI value is retained and not reused; the current addition only produces the complete WalletProfile result. */
#define CITIZENSDK_RESULT_WALLET_ACCOUNTS 13U
#define CITIZENSDK_RESULT_SIGNATURE 14U
#define CITIZENSDK_RESULT_PREPARED_WALLET 15U
/* 结果类型16永久未使用。 / Result kind 16 is permanently unused. */
#define CITIZENSDK_RESULT_TRANSACTION_HISTORY_PAGE 17U
#define CITIZENSDK_RESULT_ACCOUNT_BALANCES 18U
#define CITIZENSDK_RESULT_QR_REVIEW 19U
#define CITIZENSDK_RESULT_QR_SIGNED 20U
#define CITIZENSDK_RESULT_WALLET_STATE 21U
#define CITIZENSDK_RESULT_SIGNING_OUTCOME 22U
#define CITIZENSDK_RESULT_DEFAULT_ACCOUNT_CHANGE 23U
#define CITIZENSDK_RESULT_CHAIN_SYNC_STATUS 24U
#define CITIZENSDK_RESULT_BLOCK_HEADER 25U
#define CITIZENSDK_RESULT_BLOCK_BODY 26U
#define CITIZENSDK_RESULT_PREPARED_TRANSACTION 27U
#define CITIZENSDK_RESULT_TRANSACTION_EXECUTION 28U
#define CITIZENSDK_RESULT_BLOCK_RANGE 29U

typedef uint32_t citizensdk_transaction_execution_status_t;
#define CITIZENSDK_TRANSACTION_EXECUTION_EXTERNAL_PENDING 1U
#define CITIZENSDK_TRANSACTION_EXECUTION_FINALIZED_SUCCESS 2U
#define CITIZENSDK_TRANSACTION_EXECUTION_FINALIZED_FAILED 3U
#define CITIZENSDK_TRANSACTION_EXECUTION_POOL_REJECTED 4U

typedef uint32_t citizensdk_signing_transform_t;
#define CITIZENSDK_SIGNING_TRANSFORM_RAW 1U
#define CITIZENSDK_SIGNING_TRANSFORM_SUBSTRATE_PAYLOAD 2U
#define CITIZENSDK_SIGNING_TRANSFORM_BLAKE2_DOMAIN 3U

typedef uint32_t citizensdk_external_signer_transport_t;
#define CITIZENSDK_EXTERNAL_SIGNER_NONE 0U
#define CITIZENSDK_EXTERNAL_SIGNER_QR_V1 1U

typedef uint32_t citizensdk_signing_outcome_status_t;
#define CITIZENSDK_SIGNING_COMPLETED 1U
#define CITIZENSDK_SIGNING_EXTERNAL_PENDING 2U

typedef uint32_t citizensdk_wallet_word_count_t;
#define CITIZENSDK_WALLET_WORDS_12 12U
#define CITIZENSDK_WALLET_WORDS_18 18U
#define CITIZENSDK_WALLET_WORDS_24 24U

typedef uint32_t citizensdk_wallet_origin_t;
#define CITIZENSDK_WALLET_ORIGIN_CREATED 1U
#define CITIZENSDK_WALLET_ORIGIN_IMPORTED 2U

typedef uint32_t citizensdk_wallet_sign_mode_t;
#define CITIZENSDK_WALLET_SIGN_HOT 1U
#define CITIZENSDK_WALLET_SIGN_COLD 2U

typedef uint32_t citizensdk_transaction_history_status_t;
#define CITIZENSDK_TRANSACTION_HISTORY_PENDING 1U
#define CITIZENSDK_TRANSACTION_HISTORY_IN_BLOCK 2U
#define CITIZENSDK_TRANSACTION_HISTORY_POOL_REJECTED 3U
#define CITIZENSDK_TRANSACTION_HISTORY_FINALIZED_SUCCESS 4U
#define CITIZENSDK_TRANSACTION_HISTORY_FINALIZED_FAILED 5U

typedef uint32_t citizensdk_watch_status_t;
#define CITIZENSDK_WATCH_READY 1U
#define CITIZENSDK_WATCH_BROADCAST 2U
#define CITIZENSDK_WATCH_FUTURE 3U
#define CITIZENSDK_WATCH_IN_BLOCK 4U
#define CITIZENSDK_WATCH_FINALIZED 5U
#define CITIZENSDK_WATCH_RETRACTED 6U
#define CITIZENSDK_WATCH_FINALITY_TIMEOUT 7U
#define CITIZENSDK_WATCH_DROPPED 8U
#define CITIZENSDK_WATCH_INVALID 9U
#define CITIZENSDK_WATCH_USURPED 10U

typedef uint32_t citizensdk_execution_status_t;
#define CITIZENSDK_EXECUTION_SUCCESS 1U
#define CITIZENSDK_EXECUTION_FAILED 2U
#define CITIZENSDK_EXECUTION_UNVERIFIED 3U

/* UNVERIFIED的execution_info.reason_or_dispatch_variant中的值。 / Values in execution_info.reason_or_dispatch_variant for UNVERIFIED. */
typedef uint32_t citizensdk_unverified_reason_t;
#define CITIZENSDK_UNVERIFIED_TARGET_BLOCK_UNAVAILABLE 1U
#define CITIZENSDK_UNVERIFIED_RUNTIME_CONTEXT_UNAVAILABLE 2U
#define CITIZENSDK_UNVERIFIED_METADATA_DECODE_FAILED 3U
#define CITIZENSDK_UNVERIFIED_BLOCK_BODY_UNAVAILABLE 4U
#define CITIZENSDK_UNVERIFIED_EXTRINSIC_HASH_MISMATCH 5U
#define CITIZENSDK_UNVERIFIED_EXTRINSIC_NOT_FOUND 6U
#define CITIZENSDK_UNVERIFIED_MULTIPLE_EXTRINSIC_MATCHES 7U
#define CITIZENSDK_UNVERIFIED_SYSTEM_EVENTS_UNAVAILABLE 8U
#define CITIZENSDK_UNVERIFIED_SYSTEM_EVENTS_MALFORMED 9U
#define CITIZENSDK_UNVERIFIED_OUTCOME_EVENT_MISSING 10U
#define CITIZENSDK_UNVERIFIED_OUTCOME_EVENT_AMBIGUOUS 11U
#define CITIZENSDK_UNVERIFIED_PROVIDER_FAILURE 12U

/* CitizenChain的当前基板DispatchError判别物，返回 FAILED的reason_or_dispatch_variant。 / CitizenChain's current Substrate DispatchError discriminants, returned in
 * reason_or_dispatch_variant for FAILED. */
typedef uint32_t citizensdk_dispatch_error_variant_t;
#define CITIZENSDK_DISPATCH_ERROR_OTHER 0U
#define CITIZENSDK_DISPATCH_ERROR_CANNOT_LOOKUP 1U
#define CITIZENSDK_DISPATCH_ERROR_BAD_ORIGIN 2U
#define CITIZENSDK_DISPATCH_ERROR_MODULE 3U
#define CITIZENSDK_DISPATCH_ERROR_CONSUMER_REMAINING 4U
#define CITIZENSDK_DISPATCH_ERROR_NO_PROVIDERS 5U
#define CITIZENSDK_DISPATCH_ERROR_TOO_MANY_CONSUMERS 6U
#define CITIZENSDK_DISPATCH_ERROR_TOKEN 7U
#define CITIZENSDK_DISPATCH_ERROR_ARITHMETIC 8U
#define CITIZENSDK_DISPATCH_ERROR_TRANSACTIONAL 9U
#define CITIZENSDK_DISPATCH_ERROR_EXHAUSTED 10U
#define CITIZENSDK_DISPATCH_ERROR_CORRUPTION 11U
#define CITIZENSDK_DISPATCH_ERROR_UNAVAILABLE 12U
#define CITIZENSDK_DISPATCH_ERROR_ROOT_NOT_ALLOWED 13U

typedef struct citizensdk_bytes_view {
  const uint8_t *data;
  uint64_t len;
} citizensdk_bytes_view_t;

/* 数值高*2^64 +低。 这不是字节字符串编码。 / Numeric value is high * 2^64 + low. This is not a byte-string encoding. */
typedef struct citizensdk_u128 {
  uint64_t low;
  uint64_t high;
} citizensdk_u128_t;

typedef struct citizensdk_account_id {
  uint8_t bytes[32];
} citizensdk_account_id_t;

#define CITIZENSDK_HOST_DEK_BYTES 32ULL

/* Rust拥有的可变存储器仅由库unwrap_dek使用。 / Rust-owned mutable memory used only by vault unwrap_dek. */
typedef struct citizensdk_mutable_bytes_view {
  uint8_t *data;
  uint64_t len;
} citizensdk_mutable_bytes_view_t;

typedef uint32_t citizensdk_host_vault_availability_t;
#define CITIZENSDK_HOST_VAULT_AVAILABLE 1U
#define CITIZENSDK_HOST_VAULT_NO_STRONG_USER_AUTHENTICATION 2U
#define CITIZENSDK_HOST_VAULT_UNSUPPORTED 3U
#define CITIZENSDK_HOST_VAULT_UNAVAILABLE 4U

typedef uint32_t citizensdk_host_bytes_kind_t;
#define CITIZENSDK_HOST_BYTES_WRAPPED_DEK 1U

typedef struct citizensdk_host_id128 {
  uint8_t bytes[16];
} citizensdk_host_id128_t;

typedef struct citizensdk_host_wallet_key_ref_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint32_t wallet_index;
  uint32_t reserved;
  citizensdk_host_id128_t generation;
} citizensdk_host_wallet_key_ref_v1_t;

typedef struct citizensdk_host_status_result_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t host_operation_id;
  citizensdk_error_code_t error_code;
  uint32_t reserved;
} citizensdk_host_status_result_v1_t;

typedef struct citizensdk_host_bool_result_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t host_operation_id;
  citizensdk_error_code_t error_code;
  uint8_t value;
  uint8_t reserved[7];
} citizensdk_host_bool_result_v1_t;

typedef struct citizensdk_host_vault_availability_result_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t host_operation_id;
  citizensdk_error_code_t error_code;
  citizensdk_host_vault_availability_t availability;
} citizensdk_host_vault_availability_result_v1_t;

/* 此字节完成仅适用于非明文包装的DEK。 / This byte completion is only for a non-plaintext wrapped DEK. */
typedef struct citizensdk_host_bytes_result_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t host_operation_id;
  citizensdk_error_code_t error_code;
  citizensdk_host_bytes_kind_t kind;
  citizensdk_bytes_view_t bytes;
} citizensdk_host_bytes_result_v1_t;

typedef void (*citizensdk_host_status_completion_v1_t)(
    void *sdk_context, const citizensdk_host_status_result_v1_t *result);
typedef void (*citizensdk_host_bool_completion_v1_t)(
    void *sdk_context, const citizensdk_host_bool_result_v1_t *result);
typedef void (*citizensdk_host_vault_availability_completion_v1_t)(
    void *sdk_context,
    const citizensdk_host_vault_availability_result_v1_t *result);
typedef void (*citizensdk_host_bytes_completion_v1_t)(
    void *sdk_context, const citizensdk_host_bytes_result_v1_t *result);

typedef citizensdk_error_code_t (*citizensdk_host_vault_availability_v1_t)(
    void *host_context, uint64_t host_operation_id, void *sdk_context,
    citizensdk_host_vault_availability_completion_v1_t completion);
typedef citizensdk_error_code_t
    (*citizensdk_host_vault_ensure_wallet_kek_v1_t)(
        void *host_context, uint64_t host_operation_id,
        citizensdk_host_wallet_key_ref_v1_t wallet_key,
        citizensdk_host_id128_t provisioning_operation_id, void *sdk_context,
        citizensdk_host_status_completion_v1_t completion);
typedef citizensdk_error_code_t (*citizensdk_host_vault_has_wallet_kek_v1_t)(
    void *host_context, uint64_t host_operation_id,
    citizensdk_host_wallet_key_ref_v1_t wallet_key, void *sdk_context,
    citizensdk_host_bool_completion_v1_t completion);
/* plaintext_dek是一个精确的Rust拥有的32字节视图。 在接受时，它仍然 有效，直到第一次完成；当被拒绝时，它在此回调时过期 返回。 主机绝不能将其保留在该边界之外。 / plaintext_dek is an exact Rust-owned 32-byte view. On acceptance it remains
 * valid until the first completion; on rejection it expires when this callback
 * returns. The host must never retain it beyond that boundary. */
typedef citizensdk_error_code_t (*citizensdk_host_vault_wrap_dek_v1_t)(
    void *host_context, uint64_t host_operation_id,
    citizensdk_host_wallet_key_ref_v1_t wallet_key,
    citizensdk_host_id128_t provisioning_operation_id,
    citizensdk_bytes_view_t plaintext_dek, void *sdk_context,
    citizensdk_host_bytes_completion_v1_t completion);
/* plaintext_dek_out是Rust拥有的可变存储器，独家借用 通过接受的操作，直到其第一次完成。 / plaintext_dek_out is exact Rust-owned mutable memory, exclusively borrowed
 * by the accepted operation until its first completion. */
typedef citizensdk_error_code_t (*citizensdk_host_vault_unwrap_dek_v1_t)(
    void *host_context, uint64_t host_operation_id,
    citizensdk_host_wallet_key_ref_v1_t wallet_key,
    citizensdk_bytes_view_t wrapped_dek,
    citizensdk_mutable_bytes_view_t plaintext_dek_out, void *sdk_context,
    citizensdk_host_status_completion_v1_t completion);
typedef citizensdk_error_code_t
    (*citizensdk_host_vault_retire_wallet_kek_v1_t)(
        void *host_context, uint64_t host_operation_id,
        citizensdk_host_wallet_key_ref_v1_t wallet_key,
        citizensdk_host_id128_t cleanup_operation_id, void *sdk_context,
        citizensdk_host_status_completion_v1_t completion);

/* 本次整批追加独立认证；不接收秘密，不解封账户，不缓存成功。 / This batch of additional independent authentication; do not receive secrets, do not unblock the account, do not cache success. */
typedef citizensdk_error_code_t (*citizensdk_host_vault_authorize_add_accounts_v1_t)(
    void *host_context, uint64_t host_operation_id,
    citizensdk_host_wallet_key_ref_v1_t wallet_key,
    citizensdk_host_id128_t provisioning_operation_id, void *sdk_context,
    citizensdk_host_status_completion_v1_t completion);

typedef citizensdk_error_code_t (*citizensdk_host_vault_has_any_wallet_key_v1_t)(
    void *context, uint64_t host_operation_id, uint32_t wallet_index,
    void *sdk_context, citizensdk_host_bool_completion_v1_t completion);
typedef struct citizensdk_host_secret_vault_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  void *context;
  citizensdk_host_vault_availability_v1_t availability;
  citizensdk_host_vault_ensure_wallet_kek_v1_t ensure_wallet_kek;
  citizensdk_host_vault_has_wallet_kek_v1_t has_wallet_kek;
  citizensdk_host_vault_wrap_dek_v1_t wrap_dek;
  citizensdk_host_vault_unwrap_dek_v1_t unwrap_dek;
  citizensdk_host_vault_retire_wallet_kek_v1_t retire_wallet_kek;
  citizensdk_host_vault_authorize_add_accounts_v1_t authorize_add_accounts;
  citizensdk_host_vault_has_any_wallet_key_v1_t has_any_wallet_key;
} citizensdk_host_secret_vault_v1_t;

/* 同步SQLite资源接口。0=NULL,1=i64,2=UTF-8,3=BLOB；reserved必须为0。 / Synchronize the SQLite resource interface. 0=NULL,1=i64,2=UTF-8,3=BLOB; reserved must be 0.
 * SQL与单元格仅借用于当前调用；回调不得保留指针、切换线程或提前返回。 / SQL and cells are only borrowed for the current call; callbacks are not allowed to keep pointers, switch threads or return in advance.
 * run持有数据库资源/平台锁和当前线程会话，恰好同步调用job一次；事务内固定同一连接。 / run holds the database resource, platform lock, and current-thread session, synchronously invoking job exactly once with one fixed connection per transaction.
 * begin使用IMMEDIATE事务；end在COMMIT之前核验文件安全，提交后无可失败检查。 / begin uses an IMMEDIATE transaction; end checks file security before COMMIT, with no fallible checks after commit.
 * query的max_bytes是单条上限，max_rows是扫描上限；逐条调用row且原样返回非零值。 / The max_bytes of query is the upper limit of a single bar, and max_rows is the upper limit of scanning; call row one by one and return the non-zero value as it is.
 * Rust在普通查询中另守总字节预算；内部扫描以22停止当前游标，不产生异步取消。 / Rust keeps the total byte budget in ordinary queries; internal scanning stops the current cursor with 22 without asynchronous cancellation.
 * job返回时若事务仍未结束，关闭/退休连接并拒绝后续job，禁止自动重开。 / If a transaction remains open when job returns, close/retire the connection and reject subsequent jobs, without automatically reopening it.
 * context保持到成功destroy；SQL、schema、记录域和CAS策略由Rust拥有。 / Context is maintained to successful destroy; SQL, schema, record domain and CAS policy are owned by Rust. */
typedef struct citizensdk_sql_value {
  uint32_t kind; uint32_t reserved; int64_t integer; citizensdk_bytes_view_t bytes;
} citizensdk_sql_value_t;
typedef citizensdk_error_code_t (*citizensdk_store_job_t)(void *job_context);
typedef citizensdk_error_code_t (*citizensdk_store_row_t)(void *row_context, const citizensdk_sql_value_t *values, uint64_t count);
typedef struct citizensdk_store_v1 {
  uint32_t struct_size; uint32_t abi_version; void *context;
  citizensdk_error_code_t (*run)(void *, citizensdk_store_job_t, void *);
  citizensdk_error_code_t (*execute)(void *, citizensdk_bytes_view_t, const citizensdk_sql_value_t *, uint64_t, uint64_t *);
  citizensdk_error_code_t (*query)(void *, citizensdk_bytes_view_t, const citizensdk_sql_value_t *, uint64_t, uint64_t, uint64_t, citizensdk_store_row_t, void *);
  citizensdk_error_code_t (*begin)(void *);
  citizensdk_error_code_t (*end)(void *, uint8_t commit);
  citizensdk_error_code_t (*wal)(void *);
} citizensdk_store_v1_t;

/* 同一次装配的公共/安全SQLite资源及设备金库；不保留另一套业务状态。 / Public/secure SQLite resources and equipment vaults assembled at the same time; do not retain another set of business status. */
typedef struct citizensdk_stores_v1 {
 uint32_t struct_size; uint32_t abi_version;
 const citizensdk_store_v1_t *public_store;
 const citizensdk_store_v1_t *secure_store;
 const citizensdk_host_secret_vault_v1_t *secret_vault;
 citizensdk_bytes_view_t scope;
} citizensdk_stores_v1_t;




typedef struct citizensdk_create_options {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_bytes_view_t country_code;
  citizensdk_bytes_view_t network_config;
  citizensdk_bytes_view_t system_name;
  citizensdk_bytes_view_t system_version;
} citizensdk_create_options_t;

typedef struct citizensdk_block_ref {
  uint32_t struct_size;
  uint32_t abi_version;
  uint8_t hash[32];
  uint64_t number;
  citizensdk_finality_t finality;
  uint32_t reserved;
} citizensdk_block_ref_t;

typedef struct citizensdk_capability_status {
  citizensdk_capability_name_t name;
  citizensdk_capability_reason_t reason;
  uint8_t supported;
  uint8_t available;
  uint8_t enabled;
  uint8_t ready;
  uint8_t reserved[4];
} citizensdk_capability_status_t;

typedef struct citizensdk_capability_snapshot {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t revision;
  uint32_t count;
  uint32_t reserved;
  citizensdk_capability_status_t statuses[CITIZENSDK_CAPABILITY_COUNT];
} citizensdk_capability_snapshot_t;

typedef struct citizensdk_event {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_event_type_t event_type;
  uint32_t reserved;
  uint64_t sequence;
  citizensdk_request_id_t request_id;
  citizensdk_result_handle_t result;
  uint64_t capability_revision;
} citizensdk_event_t;

/* 按值异步接收：event_type/sequence/request_id/result/capability_revision。 / Receive asynchronously by value: event_type/sequence/request_id/result/capability_revision.
 * 只复制整数，result仍归接收方释放；发送函数存活至detach或destroy完成。 / Only the integer is copied, and the result is still released by the recipient; the sending function survives until detach or destroy is completed.
 * 不传栈指针、秘密或可变缓冲。 / Do not pass the stack pointer, secret or variable buffer. */
typedef void (*citizensdk_event_callback_t)(void *context,
                                            const citizensdk_event_t *event);

typedef struct citizensdk_result_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_error_code_t error_code;
  citizensdk_result_kind_t kind;
  uint64_t payload_len;
  uint64_t error_message_len;
} citizensdk_result_info_t;

typedef struct citizensdk_runtime_context_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_block_ref_t block;
  uint32_t spec_version;
  uint32_t transaction_version;
  uint64_t metadata_len;
} citizensdk_runtime_context_info_t;

/* 来自打字光客户端的同一即时快照。 消费者必须使用 直接is_usable，而不是从其他领域重建准备情况。 / One same-instant snapshot from the typed light client. Consumers must use
 * is_usable directly instead of reconstructing readiness from other fields. */
typedef struct citizensdk_chain_sync_status_info {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t peer_count;
  uint8_t is_syncing;
  uint8_t is_usable;
  uint8_t reserved[6];
  citizensdk_block_ref_t best;
  citizensdk_block_ref_t finalized;
} citizensdk_chain_sync_status_info_t;

/* 摘要被单独复制为完整的SCALE摘要字节。 / digest is copied separately as complete SCALE Digest bytes. */
typedef struct citizensdk_block_header_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_block_ref_t block;
  uint8_t parent_hash[32];
  uint8_t state_root[32];
  uint8_t extrinsics_root[32];
  uint64_t digest_len;
} citizensdk_block_header_info_t;

/* 外在顺序仍然是不透明的SCALE字节，并且一次复制一个项目。 / Extrinsics remain ordered opaque SCALE bytes and are copied one item at a time. */
typedef struct citizensdk_block_body_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_block_ref_t block;
  uint32_t extrinsic_count;
  uint32_t reserved;
  uint64_t total_bytes;
} citizensdk_block_body_info_t;

typedef struct citizensdk_watch_event_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_watch_status_t status;
  uint32_t peer_count;
  uint8_t has_block;
  uint8_t has_replacement_hash;
  uint8_t reserved[6];
  citizensdk_block_ref_t block;
  uint8_t replacement_hash[32];
} citizensdk_watch_event_info_t;

typedef struct citizensdk_execution_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_execution_status_t status;
  uint32_t reason_or_dispatch_variant;
  uint8_t has_block;
  uint8_t has_extrinsic_index;
  uint8_t has_module;
  uint8_t reserved[5];
  citizensdk_block_ref_t block;
  uint32_t extrinsic_index;
  uint8_t pallet_index;
  uint8_t error_index;
  uint8_t reserved_tail[2];
} citizensdk_execution_info_t;

typedef struct citizensdk_exported_state_info {
  uint32_t struct_size;
  uint32_t abi_version;
  uint32_t format_version;
  uint32_t reserved;
  citizensdk_block_ref_t finalized;
  uint64_t database_len;
} citizensdk_exported_state_info_t;

typedef struct citizensdk_account_balance_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_block_ref_t block;
  citizensdk_account_id_t account_id;
  citizensdk_u128_t free_fen;
  citizensdk_u128_t reserved_fen;
  citizensdk_u128_t total_fen;
} citizensdk_account_balance_info_t;

typedef struct citizensdk_account_nonce_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_block_ref_t best_block;
  citizensdk_account_id_t account_id;
  uint64_t nonce;
} citizensdk_account_nonce_info_t;

typedef struct citizensdk_fee_snapshot_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_block_ref_t best_block;
  uint32_t fee_rate_parts;
  uint32_t reserved;
  citizensdk_u128_t minimum_fee_fen;
  citizensdk_u128_t existential_deposit_fen;
  citizensdk_u128_t FLAT_FEE;
} citizensdk_fee_snapshot_info_t;

typedef struct citizensdk_wallet_profile_info {
  uint32_t struct_size;
  uint32_t abi_version;
  uint32_t present;
  citizensdk_wallet_origin_t origin;
  uint32_t wallet_index;
  uint32_t account_count;
  uint64_t created_at_millis;
  citizensdk_account_id_t master_account_id;
  citizensdk_account_id_t active_account_id;
} citizensdk_wallet_profile_info_t;

typedef struct citizensdk_wallet_account_info {
  uint32_t struct_size;
  uint32_t abi_version;
  uint32_t index;
  uint32_t is_active;
  citizensdk_account_id_t account_id;
  uint64_t created_at_millis;
  uint64_t cc58_address_len;
  uint64_t name_len;
} citizensdk_wallet_account_info_t;

/* 无UI输入原因；位置仅用于词表外单词，不返回任何原始敏感输入。 / No UI input reason; the position is only used for words outside the word list, and does not return any original sensitive input. */
#define CITIZENSDK_WALLET_INPUT_PASSWORD 1U
#define CITIZENSDK_WALLET_INPUT_MNEMONIC 2U
#define CITIZENSDK_WALLET_INPUT_VALID 0U
#define CITIZENSDK_WALLET_INPUT_TOO_LONG 1U
#define CITIZENSDK_WALLET_INPUT_WORD_COUNT 2U
#define CITIZENSDK_WALLET_INPUT_UNKNOWN_WORD 3U
#define CITIZENSDK_WALLET_INPUT_CHECKSUM 4U
#define CITIZENSDK_WALLET_INPUT_PASSWORD_FORMAT 5U
#define CITIZENSDK_WALLET_INPUT_MNEMONIC_FORMAT 6U
#define CITIZENSDK_WALLET_INPUT_PASSWORD_LENGTH 7U
#define CITIZENSDK_WALLET_INPUT_PASSWORD_NORMALIZATION 8U
#define CITIZENSDK_WALLET_INITIALIZATION_EMPTY 0U
#define CITIZENSDK_WALLET_INITIALIZATION_READY 1U
#define CITIZENSDK_WALLET_INITIALIZATION_RECOVERING 2U
typedef struct citizensdk_wallet_input_validation_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint32_t reason;
  uint32_t position;
} citizensdk_wallet_input_validation_v1_t;

/* 显式私钥查看的无UI接收者；receive仅同步借用32字节，context存续到request真实终态。 / The explicit private key view of the no-UI receiver; receive only borrows 32 bytes synchronously, and the context survives to the real end state of the request.
 * settled是阶段通知而非生命周期结束；回调不能等待UI线程或反调Core。 / Settled is a stage notification, not the end of lifecycle; the callback cannot wait for the UI thread or reverse Core.
 * authorizing只关联真实设备操作，不代替设备授权或直接交付私钥。 / Authorizing is only associated with real device operation, and does not replace device authorization or directly deliver private key. */
typedef struct citizensdk_private_key_receiver_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  void *context;
  int32_t (*receive)(void *context, uint64_t secret_id, citizensdk_bytes_view_t private_key);
  void (*settled)(void *context, uint64_t secret_id, int32_t error_code);
  int32_t (*authorizing)(void *context, uint64_t secret_id, uint64_t host_operation_id);
} citizensdk_private_key_receiver_v1_t;

/* 统一且不含秘密的账户目录。首个账户是默认账户；此 ABI 刻意不提供未经授权的默认账户 setter。 / Unified secret-free account catalog. Its first account is the default; this
 * ABI intentionally has no unauthorised default-account setter. */
typedef struct citizensdk_wallet_state_info {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t revision;
  uint32_t account_count;
  uint32_t has_default_account;
  citizensdk_account_id_t default_account_id;
  uint32_t removed_account_count;
} citizensdk_wallet_state_info_t;

/* 同次快照中的只读异常事实，不可用于普通签名；原因1=模式、2=身份、3=结构。 / The read-only abnormal fact in the same snapshot cannot be used for ordinary signatures; reason 1 = mode, 2 = identity, 3 = structure.
 * has_cc58_address=0表示原记录不能提供唯一地址，不以空串伪造地址。 / has_cc58_address=0 means that the original record cannot provide a unique address, and the address is not forged with an empty string. */
typedef struct citizensdk_wallet_diagnostic_info_v1 {
  uint32_t struct_size;
  uint32_t abi_version;
  uint32_t wallet_index;
  uint32_t diagnostic_reason;
  uint32_t has_cc58_address;
  uint32_t sign_mode; /* 0=原文无已知值；1=hot、2=cold，仅展示事实。 / 0 = no known value in the original text; 1 = hot, 2 = cold, only showing the facts. */
  citizensdk_account_id_t account_id;
  uint64_t wallet_name_len;
  uint64_t cc58_address_len;
  uint32_t cleanup_account_count; /* 0=无可信目标，非空最多19890605项；实际分配仍受记录字节边界约束。 / 0 means no trusted targets; a nonempty set contains at most 19890605 entries. Actual allocation remains constrained by the record byte limit. */
  uint32_t delete_wallet_wide_key;
} citizensdk_wallet_diagnostic_info_v1_t;

typedef struct citizensdk_wallet_state_account_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_wallet_sign_mode_t sign_mode;
  uint32_t wallet_index;
  uint32_t has_account_index;
  uint32_t account_index;
  uint32_t is_default;
  uint32_t reserved;
  citizensdk_account_id_t account_id;
  uint64_t created_at_millis;
  uint64_t cc58_address_len;
  uint64_t name_len;
} citizensdk_wallet_state_account_info_t;

typedef struct citizensdk_signing_outcome_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_signing_outcome_status_t status;
  citizensdk_external_signer_transport_t transport;
  citizensdk_account_id_t account_id;
  uint8_t payload_hash[32];
  uint64_t expires_at;
  uint64_t signature_len;
  uint64_t session_id_len;
  uint64_t transport_request_len;
} citizensdk_signing_outcome_info_t;

typedef struct citizensdk_default_account_change_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_signing_outcome_status_t status;
  citizensdk_external_signer_transport_t transport;
  citizensdk_account_id_t current_default_account_id;
  uint8_t payload_hash[32];
  uint64_t expires_at;
  uint64_t committed_revision;
  uint64_t session_id_len;
  uint64_t transport_request_len;
} citizensdk_default_account_change_info_t;

typedef struct citizensdk_prepared_wallet_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_prepared_wallet_handle_t prepared_wallet;
} citizensdk_prepared_wallet_info_t;

/* 仅安全摘要。 签名人信息和外在模板保留在 Core 中。 / Safe summary only. The signer message and extrinsic template remain inside Core. */
typedef struct citizensdk_prepared_transaction_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_prepared_transaction_handle_t prepared_transaction;
  uint8_t preparation_id[16];
  citizensdk_account_id_t source_account_id;
  uint8_t call_data_hash[32];
  citizensdk_block_ref_t best_block;
  uint32_t runtime_spec_number;
  uint32_t transaction_format_number;
  uint64_t nonce;
} citizensdk_prepared_transaction_info_t;

/* 要么是有界的现有QR_V1请求，要么是经过准确验证的终端。 / Either a bounded existing QR_V1 request or an accurately verified terminal. */
typedef struct citizensdk_transaction_execution_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_transaction_execution_status_t status;
  citizensdk_external_signer_transport_t transport;
  uint8_t execution_id[16];
  citizensdk_account_id_t source_account_id;
  uint8_t call_data_hash[32];
  uint8_t transaction_hash[32];
  uint64_t expires_at;
  uint32_t has_block;
  uint32_t has_extrinsic_index;
  uint32_t has_dispatch_failure;
  uint32_t has_module_failure;
  uint32_t has_replacement_hash;
  uint32_t dispatch_variant;
  uint32_t pallet_index;
  uint32_t error_index;
  citizensdk_block_ref_t block;
  uint32_t extrinsic_index;
  uint8_t replacement_hash[32];
  uint64_t session_id_len;
  uint64_t transport_request_len;
  uint64_t pool_rejection_reason_len;
} citizensdk_transaction_execution_info_t;

/* CitizenSDK本身提交的交易的确定性页面。 / Deterministic page over transactions submitted by CitizenSDK itself. */
typedef struct citizensdk_transaction_history_page_info {
  uint32_t struct_size;
  uint32_t abi_version;
  uint64_t revision;
  uint32_t record_count;
  uint32_t has_next_before_execution_id;
  citizensdk_transaction_execution_id_t next_before_execution_id;
} citizensdk_transaction_history_page_info_t;

/* 独立于产品的公共投影。 callData，签名外在，非和 目的地/金额/备注等应用程序含义永远不会暴露。 / Product-independent public projection. callData, signed extrinsic, nonce and
 * application meanings such as destination/amount/remark are never exposed. */
typedef struct citizensdk_transaction_history_record_info {
  uint32_t struct_size;
  uint32_t abi_version;
  citizensdk_transaction_execution_id_t execution_id;
  citizensdk_account_id_t source_account_id;
  uint8_t call_data_hash[32];
  uint8_t transaction_hash[32];
  citizensdk_transaction_history_status_t status;
  uint32_t has_block;
  citizensdk_block_ref_t block;
  uint32_t has_execution;
  uint32_t has_replacement_hash;
  citizensdk_execution_info_t execution;
  uint8_t replacement_hash[32];
  uint64_t created_at_millis;
  uint64_t updated_at_millis;
  uint64_t pool_rejection_reason_len;
} citizensdk_transaction_history_record_info_t;

#endif /* CITIZENSDK_TYPES_H */

// 声明统一公开C接口，定义实例、异步请求、结果及受控资源操作。 / Declare a unified public C interface, define instances, asynchronous requests, results and controlled resource operations.

#ifndef CITIZENSDK_H
#define CITIZENSDK_H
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

/* 唯一Core创建入口。模块先校验，再复制链资产与实际SQLite/设备金库资源。 / The only Core creation entrance. Verify the module first, and then copy the chain assets and the actual SQLite/device vault resources.
 * 所有业务记录与SQL只由同一Rust实现处理；不存在业务仓储注入或后置装配。 / All business records and SQL are only processed by the same Rust implementation; there is no business warehousing injection or post-assembly.
 * 构造不执行需要UI线程完成的认证；回调上下文保持到成功destroy。 / The construction does not perform the authentication that requires the UI thread to complete; the callback context is maintained to the successful destroy. */
CITIZENSDK_API citizensdk_error_code_t citizensdk_create(
    const citizensdk_create_options_t *options, uint32_t modules,
    const citizensdk_stores_v1_t *stores, citizensdk_handle_t *out_handle);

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

// 声明二维码图像编解码的C接口及输入跨度和字节输出合同。 / Declare the C interface and input span and byte output contract for QR code image coding and decoding.

#ifndef CITIZENSDK_QR_H
#define CITIZENSDK_QR_H

#include <stddef.h>
#include <stdint.h>

#if defined(__GNUC__) || defined(__clang__)
#define CITIZENSDK_QR_API __attribute__((visibility("default")))
#else
#define CITIZENSDK_QR_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/** 固定32位C ABI状态；避免C enum底层类型由编译器决定。 / Fix the 32-bit C ABI state; avoid the underlying type of C enum being determined by the compiler. */
typedef int32_t citizensdk_qr_image_status_t;
#define CITIZENSDK_QR_IMAGE_OK 0
#define CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT 1
#define CITIZENSDK_QR_IMAGE_CAPACITY_EXCEEDED 2
#define CITIZENSDK_QR_IMAGE_NO_CODE 3
#define CITIZENSDK_QR_IMAGE_MULTIPLE_CODES 4
#define CITIZENSDK_QR_IMAGE_INVALID_UTF8 5
#define CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL 6
#define CITIZENSDK_QR_IMAGE_LIBRARY_ERROR 7

/**
 * 从单平面 8 位亮度图像识别唯一 QR Code Model 2。 / Identify the unique QR Code Model 2 from the single-plane 8-bit brightness image.
 *
 * `row_stride` 可以大于 `width`，但不得越过 `data_size`。输出不附加 NUL 终止字节； / `row_stride` can be greater than `width`, but must not cross `data_size`. The output does not attach NUL termination bytes;
 * 原文中的嵌入 NUL 由准确长度保留。失败时清零输出长度，不改写输出缓冲。 / Preserve embedded NUL bytes in the original text through exact lengths. On failure, set the output length to zero without modifying the output buffer.
 * `output == NULL && output_capacity == 0` 可先查询 `output_size`。 / `output == NULL && output_capacity == 0` can query `output_size` first.
 */
CITIZENSDK_QR_API citizensdk_qr_image_status_t
citizensdk_qr_image_decode_luminance(
    const uint8_t *data, size_t data_size, uint32_t width, uint32_t height,
    uint32_t row_stride, uint8_t *output, size_t output_capacity,
    size_t *output_size);

/** SDK内部多码结果：小端u32数量，随后逐个小端u32字节长度和UTF-8原文。 / SDK internal multi-code results: the number of small-end u32, followed by the small-end u32 byte length and the original text of UTF-8.
 * 最多64个码，每码最多2331字节；不暴露图像库对象或添加QR_V1字段。 / Up to 64 codes, up to 2331 bytes per code; do not expose image library objects or add QR_V1 fields.
 * 参数/输出所有权与单码入口相同，未识别返回NO_CODE，失败不部分写输出。 / The ownership of the parameter/output is the same as that of the single code entrance. If it is not recognized, NO_CODE will be returned. If it fails, the output will not be partially written. */
CITIZENSDK_QR_API citizensdk_qr_image_status_t
citizensdk_qr_image_decode_luminance_all(
    const uint8_t *data, size_t data_size, uint32_t width, uint32_t height,
    uint32_t row_stride, uint8_t *output, size_t output_capacity,
    size_t *output_size);

/**
 * 把 UTF-8 文本编码为纠错等级 M、含 quiet zone 的 QR Code Model 2 亮度图。 / Encode the UTF-8 text into a QR Code Model 2 brightness map with error correction level M and quiet zone.
 *
 * `scale` 固定允许 1..16。成功时像素为 8 位灰度；查询调用仍返回最终宽、高和字节数。 / `scale` fixed permission 1..16. When successful, the pixel is 8-bit grayscale; the query call still returns the final width, height and number of bytes.
 */
CITIZENSDK_QR_API citizensdk_qr_image_status_t
citizensdk_qr_image_encode_text(
    const uint8_t *text, size_t text_size, uint32_t scale, uint8_t *output,
    size_t output_capacity, uint32_t *output_width, uint32_t *output_height,
    size_t *output_size);

/** 返回实际链接的 ZXing-C++ 版本，只用于版本核验。 / Return the ZXing-C++ version of the actual link, which is only for version verification. */
CITIZENSDK_QR_API const char *citizensdk_qr_image_zxing_version(void);



#ifdef __cplusplus
}
#endif

#undef CITIZENSDK_QR_API

#endif
#ifdef __cplusplus
extern "C" {
#endif
int32_t citizensdk_store_generation(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,uint8_t*);
int32_t citizensdk_store_generations(const citizensdk_store_v1_t*,const citizensdk_host_wallet_key_ref_v1_t*,uint64_t,uint64_t*);
int32_t citizensdk_store_object(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,const citizensdk_bytes_view_t*,const citizensdk_mutable_bytes_view_t*,uint64_t*,uint8_t*);
#ifdef __cplusplus
}
#endif
// 声明Android JNI宿主资源、数据库上下文和Core回调桥接。 / Declare Android JNI host resources, database context and Core callback bridge.

#ifndef ANDROID_HOST_HPP
#define ANDROID_HOST_HPP

// 管理 Android JNI 宿主与 Core 实例的生命周期、准备资源和异步回调登记。 / Manage the lifecycle, prepare resources and asynchronous callback registration of Android JNI host and Core instances.
#include <jni.h>

#include <atomic>
#include <cstdint>
#include <mutex>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace citizen::sdk::jni {

// JNI仅借用同一Host资源；不登记第二套句柄或状态。 / JNI only borrows the same Host resource; does not register the second set of handles or status.
struct DatabaseContext {
  JavaVM *vm;
  jobject host;
  bool secure;
};
jboolean store_generation(JNIEnv *, jclass, jobject, jint, jint, jbyteArray,
                          jbyteArray);
jbyteArray store_generations(JNIEnv *, jclass, jobject);
class Host final {
public:
  Host(JavaVM *vm, JNIEnv *env, jobject host_services);
  ~Host();
  Host(const Host &) = delete;
  Host &operator=(const Host &) = delete;

  bool create(JNIEnv *env, const std::vector<uint8_t> &country,
              const std::vector<uint8_t> &network,
              const std::vector<uint8_t> &scope, uint32_t modules);
  bool bind(JNIEnv *env, jobject native_owner);
  bool destroy(JNIEnv *env);

  citizensdk_handle_t handle() const { return handle_; }
  jobject host_services() const { return host_services_; }
  JavaVM *vm() const { return vm_; }

  void remember_prepared(uint64_t token,
                         citizensdk_prepared_wallet_handle_t handle);
  bool prepared(uint64_t token, citizensdk_prepared_wallet_handle_t *out) const;
  bool forget_prepared(uint64_t token,
                       citizensdk_prepared_wallet_handle_t *out);

  void remember_vault_status(uint64_t operation_id, void *sdk_context,
                             citizensdk_host_status_completion_v1_t completion);
  bool reject_vault_status(uint64_t operation_id);
  void complete_vault_status(uint64_t operation_id, int32_t error_code);

  int32_t release_completion(uint64_t result, bool keep);
  void dispatch_event(const citizensdk_event_t &event);
  bool has_qr_review(uint64_t result) const;
  int32_t inspect_wallets(citizensdk_request_id_t *out);
  bool has_wallet_inspection(uint64_t result) const;
  int32_t release_wallet_inspection(uint64_t result);
  void release_qr_review(uint64_t result);

private:
  struct PendingVaultStatus {
    void *sdk_context;
    citizensdk_host_status_completion_v1_t completion;
  };

  JavaVM *vm_;
  jobject host_services_;
  jobject native_owner_ = nullptr;
  citizensdk_handle_t handle_ = 0;
  bool callback_bound_ = false;
  bool capability_subscribed_ = false;
  citizensdk_store_v1_t database_{};
  DatabaseContext public_context_{};
  DatabaseContext secure_context_{};
  citizensdk_store_v1_t secure_database_{};
  citizensdk_host_secret_vault_v1_t vault_{};

  mutable std::mutex prepared_mutex_;
  std::unordered_map<uint64_t, citizensdk_prepared_wallet_handle_t> prepared_;
  std::mutex vault_status_mutex_;
  std::unordered_map<uint64_t, PendingVaultStatus> vault_status_operations_;
  mutable std::mutex qr_mutex_;
  std::unordered_set<uint64_t> qr_reviews_;
  mutable std::mutex inspection_mutex_;
  std::unordered_set<uint64_t> inspection_requests_;
  std::unordered_set<uint64_t> wallet_inspections_;
};

} // namespace citizen::sdk::jni

#endif // ANDROID_HOST_HPP
// 声明JNI实现共用的宿主桥接及参数转换辅助接口。 / It is declared that JNI implements the shared host bridging and parameter conversion auxiliary interface.

#ifndef JNI_HPP
#define JNI_HPP

#include <jni.h>

#include <cstdint>
#include <string>
#include <vector>

namespace citizen::sdk::jni {

void throw_sdk(JNIEnv *env, citizensdk_error_code_t code,
               const char *fallback_message);
bool take_bytes(JNIEnv *env, jbyteArray source, std::vector<uint8_t> *out);
bool take_ints(JNIEnv *env, jintArray source, std::vector<uint32_t> *out);
jbyteArray to_byte_array(JNIEnv *env, const std::vector<uint8_t> &bytes);

class Host;
jobject read_result(JNIEnv *, Host *, uint64_t);
jobject read_capabilities(JNIEnv *, uint64_t);

} // namespace citizen::sdk::jni

#endif // JNI_HPP

// 将Core宿主回调接入JVM数据库和金库，管理线程附着及请求资源。 / Connect Core host callbacks to the JVM database and vault, managing thread attachment and request resources.

#include <cstring>
#include <limits>
#include <utility>

namespace citizen::sdk::jni {
namespace {

constexpr int32_t kOk = CITIZENSDK_OK;
constexpr int32_t kInternal = CITIZENSDK_ERROR_INTERNAL;

struct ScopedEnv {
  JavaVM *vm;
  JNIEnv *env = nullptr;
  bool attached = false;

  explicit ScopedEnv(JavaVM *value) : vm(value) {
    const jint state =
        vm->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6);
    if (state == JNI_EDETACHED &&
        vm->AttachCurrentThread(&env, nullptr) == JNI_OK) {
      attached = true;
    }
  }
  ~ScopedEnv() {
    if (attached)
      vm->DetachCurrentThread();
  }
};

citizensdk_bytes_view_t view(const std::vector<uint8_t> &bytes) {
  return {bytes.empty() ? nullptr : bytes.data(),
          static_cast<uint64_t>(bytes.size())};
}

jbyteArray java_bytes(JNIEnv *env, const uint8_t *data, size_t length) {
  if (length > static_cast<size_t>(std::numeric_limits<jsize>::max()))
    return nullptr;
  jbyteArray result = env->NewByteArray(static_cast<jsize>(length));
  if (result != nullptr && length != 0) {
    env->SetByteArrayRegion(result, 0, static_cast<jsize>(length),
                            reinterpret_cast<const jbyte *>(data));
  }
  return result;
}

jbyteArray java_id(JNIEnv *env, const citizensdk_host_id128_t &id) {
  return java_bytes(env, id.bytes, sizeof(id.bytes));
}

int32_t exception_code(JNIEnv *env) {
  if (!env->ExceptionCheck())
    return kInternal;
  jthrowable failure = env->ExceptionOccurred();
  env->ExceptionClear();
  int32_t code = kInternal;
  jclass sqlite_error =
      env->FindClass("android/database/sqlite/SQLiteException");
  if (sqlite_error && env->IsInstanceOf(failure, sqlite_error)) {
    env->DeleteLocalRef(sqlite_error);
    env->DeleteLocalRef(failure);
    return CITIZENSDK_ERROR_STORAGE;
  }
  if (sqlite_error)
    env->DeleteLocalRef(sqlite_error);
  if (env->ExceptionCheck())
    env->ExceptionClear();
  // 密文Core投影抛公开SDK异常，设备金库抛VaultFailure；共享错误提取，绝不把异常映射成OK。 / The ciphertext Core wrapper throws public SDK exceptions, while the device vault throws VaultFailure; share error extraction and never map an exception to OK.
  const char *classes[] = {
      "org/citizen/sdk/Vault$VaultFailure",
      "org/citizen/sdk/CitizenSdkException"};
  for (const char *name : classes) {
    jclass type = env->FindClass(name);
    const bool match =
        !env->ExceptionCheck() && type && env->IsInstanceOf(failure, type);
    if (match) {
      jmethodID getter = env->GetMethodID(
          type, "getCode", "()Lorg/citizen/sdk/CitizenSdkErrorCode;");
      jobject value = getter ? env->CallObjectMethod(failure, getter) : nullptr;
      if (!env->ExceptionCheck() && value) {
        jclass value_type = env->GetObjectClass(value);
        jmethodID number = value_type
                               ? env->GetMethodID(value_type, "getValue", "()I")
                               : nullptr;
        if (number)
          code = env->CallIntMethod(value, number);
        if (value_type)
          env->DeleteLocalRef(value_type);
        env->DeleteLocalRef(value);
      }
    }
    if (env->ExceptionCheck()) {
      env->ExceptionClear();
      code = kInternal;
    }
    if (type)
      env->DeleteLocalRef(type);
    if (match)
      break;
  }
  if (failure)
    env->DeleteLocalRef(failure);
  return code >= 1 && code <= CITIZENSDK_ERROR_CANCELLED ? code : kInternal;
}

void complete_status(uint64_t operation_id, void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion,
                     int32_t code) {
  if (completion == nullptr)
    return;
  citizensdk_host_status_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = code;
  completion(sdk_context, &result);
}

void complete_bool(uint64_t operation_id, void *sdk_context,
                   citizensdk_host_bool_completion_v1_t completion,
                   int32_t code, bool value) {
  if (completion == nullptr)
    return;
  citizensdk_host_bool_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = code;
  result.value = code == kOk && value ? 1 : 0;
  completion(sdk_context, &result);
}

int32_t vault_availability(
    void *context, uint64_t operation_id, void *sdk_context,
    citizensdk_host_vault_availability_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, "vaultAvailability", "()I");
  jint availability = id == nullptr
                          ? CITIZENSDK_HOST_VAULT_UNAVAILABLE
                          : env->CallIntMethod(bridge->host_services(), id);
  env->DeleteLocalRef(type);
  if (env->ExceptionCheck())
    return exception_code(env);
  citizensdk_host_vault_availability_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = kOk;
  result.availability = static_cast<uint32_t>(availability);
  completion(sdk_context, &result);
  return kOk;
}

int32_t vault_status_call(Host *bridge, const char *method,
                          uint64_t operation_id,
                          citizensdk_host_wallet_key_ref_v1_t wallet,
                          citizensdk_host_id128_t operation, void *sdk_context,
                          citizensdk_host_status_completion_v1_t completion) {
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, method, "(I[B[B)I");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray operation_id_bytes = java_id(env, operation);
  jint code =
      id == nullptr || generation == nullptr || operation_id_bytes == nullptr
          ? kInternal
          : env->CallIntMethod(bridge->host_services(), id,
                               static_cast<jint>(wallet.wallet_index),
                               generation, operation_id_bytes);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (operation_id_bytes != nullptr)
    env->DeleteLocalRef(operation_id_bytes);
  if (env->ExceptionCheck())
    return exception_code(env);
  complete_status(operation_id, sdk_context, completion, code);
  return kOk;
}

int32_t vault_ensure(void *context, uint64_t operation_id,
                     citizensdk_host_wallet_key_ref_v1_t wallet,
                     citizensdk_host_id128_t provisioning, void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion) {
  return vault_status_call(static_cast<Host *>(context),
                           "ensureWalletKek", operation_id, wallet,
                           provisioning, sdk_context, completion);
}

int32_t vault_has(void *context, uint64_t operation_id,
                  citizensdk_host_wallet_key_ref_v1_t wallet, void *sdk_context,
                  citizensdk_host_bool_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, "hasWalletKek", "(I[B)Z");
  jbyteArray generation = java_id(env, wallet.generation);
  jboolean value =
      id == nullptr || generation == nullptr
          ? JNI_FALSE
          : env->CallBooleanMethod(bridge->host_services(), id,
                                   static_cast<jint>(wallet.wallet_index),
                                   generation);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (env->ExceptionCheck())
    return exception_code(env);
  complete_bool(operation_id, sdk_context, completion, kOk, value == JNI_TRUE);
  return kOk;
}

int32_t wallet_key_presence(void *context, uint64_t operation_id,
                            uint32_t wallet_index, void *sdk_context,
                            citizensdk_host_bool_completion_v1_t completion) {
  if (!context || !completion)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  auto *bridge = static_cast<Host *>(context);
  ScopedEnv scoped(bridge->vm());
  if (!scoped.env)
    return kInternal;
  auto *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  if (!type)
    return exception_code(env);
  jmethodID method = env->GetMethodID(type, "hasAnyWalletKey", "(I)Z");
  if (!method) {
    env->DeleteLocalRef(type);
    return exception_code(env);
  }
  const auto present = env->CallBooleanMethod(bridge->host_services(), method,
                                              static_cast<jint>(wallet_index));
  env->DeleteLocalRef(type);
  if (env->ExceptionCheck())
    return exception_code(env);
  complete_bool(operation_id, sdk_context, completion, kOk,
                present == JNI_TRUE);
  return kOk;
}

int32_t vault_wrap(void *context, uint64_t operation_id,
                   citizensdk_host_wallet_key_ref_v1_t wallet,
                   citizensdk_host_id128_t provisioning,
                   citizensdk_bytes_view_t plaintext_dek, void *sdk_context,
                   citizensdk_host_bytes_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  if (plaintext_dek.data == nullptr ||
      plaintext_dek.len != CITIZENSDK_HOST_DEK_BYTES) {
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id =
      env->GetMethodID(type, "wrapDek", "(I[B[BLjava/nio/ByteBuffer;)[B");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray operation = java_id(env, provisioning);
  jobject direct =
      env->NewDirectByteBuffer(const_cast<uint8_t *>(plaintext_dek.data),
                               static_cast<jlong>(plaintext_dek.len));
  jbyteArray wrapped = id == nullptr || generation == nullptr ||
                               operation == nullptr || direct == nullptr
                           ? nullptr
                           : static_cast<jbyteArray>(env->CallObjectMethod(
                                 bridge->host_services(), id,
                                 static_cast<jint>(wallet.wallet_index),
                                 generation, operation, direct));
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (operation != nullptr)
    env->DeleteLocalRef(operation);
  if (direct != nullptr)
    env->DeleteLocalRef(direct);
  if (env->ExceptionCheck() || wrapped == nullptr) {
    if (wrapped != nullptr)
      env->DeleteLocalRef(wrapped);
    return exception_code(env);
  }
  jbyte *raw = env->GetByteArrayElements(wrapped, nullptr);
  if (raw == nullptr) {
    env->DeleteLocalRef(wrapped);
    return kInternal;
  }
  citizensdk_host_bytes_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = kOk;
  result.kind = CITIZENSDK_HOST_BYTES_WRAPPED_DEK;
  result.bytes = {reinterpret_cast<const uint8_t *>(raw),
                  static_cast<uint64_t>(env->GetArrayLength(wrapped))};
  completion(sdk_context, &result);
  env->ReleaseByteArrayElements(wrapped, raw, JNI_ABORT);
  env->DeleteLocalRef(wrapped);
  return kOk;
}

int32_t vault_unwrap(void *context, uint64_t operation_id,
                     citizensdk_host_wallet_key_ref_v1_t wallet,
                     citizensdk_bytes_view_t wrapped_dek,
                     citizensdk_mutable_bytes_view_t plaintext_dek_out,
                     void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  if (wrapped_dek.data == nullptr || wrapped_dek.len == 0 ||
      plaintext_dek_out.data == nullptr ||
      plaintext_dek_out.len != CITIZENSDK_HOST_DEK_BYTES) {
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  bridge->remember_vault_status(operation_id, sdk_context, completion);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr) {
    bridge->reject_vault_status(operation_id);
    return kInternal;
  }
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id =
      env->GetMethodID(type, "unwrapDek", "(JJI[B[BLjava/nio/ByteBuffer;)I");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray wrapped =
      java_bytes(env, wrapped_dek.data, static_cast<size_t>(wrapped_dek.len));
  jobject direct = env->NewDirectByteBuffer(
      plaintext_dek_out.data, static_cast<jlong>(plaintext_dek_out.len));
  jint code = id == nullptr || generation == nullptr || wrapped == nullptr ||
                      direct == nullptr
                  ? kInternal
                  : env->CallIntMethod(
                        bridge->host_services(), id,
                        static_cast<jlong>(reinterpret_cast<intptr_t>(bridge)),
                        static_cast<jlong>(operation_id),
                        static_cast<jint>(wallet.wallet_index), generation,
                        wrapped, direct);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (wrapped != nullptr)
    env->DeleteLocalRef(wrapped);
  if (direct != nullptr)
    env->DeleteLocalRef(direct);
  if (env->ExceptionCheck())
    code = exception_code(env);
  if (code != kOk)
    bridge->reject_vault_status(operation_id);
  return code;
}

// 独立认证没有秘密缓冲；仍由同一操作注册表保持SDK完成回调的生命周期。 / Independent authentication has no secret buffer; the same operation registry still maintains the SDK to complete the callback lifecycle.
int32_t vault_authorize_add_accounts(
    void *context, uint64_t operation_id,
    citizensdk_host_wallet_key_ref_v1_t wallet,
    citizensdk_host_id128_t provisioning, void *sdk_context,
    citizensdk_host_status_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  bridge->remember_vault_status(operation_id, sdk_context, completion);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr) {
    bridge->reject_vault_status(operation_id);
    return kInternal;
  }
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, "authorizeAddAccounts", "(JJI[B[B)I");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray operation = java_id(env, provisioning);
  jint code =
      id == nullptr || generation == nullptr || operation == nullptr
          ? kInternal
          : env->CallIntMethod(
                bridge->host_services(), id,
                static_cast<jlong>(reinterpret_cast<intptr_t>(bridge)),
                static_cast<jlong>(operation_id),
                static_cast<jint>(wallet.wallet_index), generation, operation);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (operation != nullptr)
    env->DeleteLocalRef(operation);
  if (env->ExceptionCheck())
    code = exception_code(env);
  if (code != kOk)
    bridge->reject_vault_status(operation_id);
  return code;
}

int32_t vault_retire(void *context, uint64_t operation_id,
                     citizensdk_host_wallet_key_ref_v1_t wallet,
                     citizensdk_host_id128_t cleanup, void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion) {
  return vault_status_call(static_cast<Host *>(context),
                           "retireWalletKek", operation_id, wallet, cleanup,
                           sdk_context, completion);
}

// 外层run保持JVM附着和Kotlin连接锁，所有嵌套SQL在同一Rust请求线程完成。 / The outer run maintains JVM attachment and Kotlin connection lock, and all nested SQL are completed in the same Rust request thread.
struct DatabaseFrame {
  ScopedEnv scoped;
  bool valid;
  explicit DatabaseFrame(DatabaseContext *db)
      : scoped(db->vm),
        valid(scoped.env && scoped.env->PushLocalFrame(128) == JNI_OK) {}
  ~DatabaseFrame() {
    if (valid)
      scoped.env->PopLocalFrame(nullptr);
  }
};
jmethodID database_method(JNIEnv *env, DatabaseContext *db, const char *name,
                          const char *signature) {
  jclass type = env->GetObjectClass(db->host);
  if (!type)
    return nullptr;
  auto id = env->GetMethodID(type, name, signature);
  env->DeleteLocalRef(type);
  return id;
}
jstring database_text(JNIEnv *env, const uint8_t *bytes, uint64_t size) {
  if (size > 33554432 || (size && !bytes))
    return nullptr;
  jclass type = env->FindClass("java/lang/String");
  if (!type)
    return nullptr;
  auto ctor = env->GetMethodID(type, "<init>", "([BLjava/lang/String;)V");
  auto data = java_bytes(env, bytes, static_cast<size_t>(size));
  auto charset = env->NewStringUTF("UTF-8");
  auto value =
      ctor && data && charset
          ? static_cast<jstring>(env->NewObject(type, ctor, data, charset))
          : nullptr;
  if (data)
    env->DeleteLocalRef(data);
  if (charset)
    env->DeleteLocalRef(charset);
  env->DeleteLocalRef(type);
  return value;
}
jobjectArray database_values(JNIEnv *env, const citizensdk_sql_value_t *values,
                             uint64_t count) {
  if (count > 16 || (count && !values))
    return nullptr;
  jclass object = env->FindClass("java/lang/Object"),
         number = env->FindClass("java/lang/Long");
  if (!object || !number)
    return nullptr;
  auto ctor = env->GetMethodID(number, "<init>", "(J)V");
  auto result = env->NewObjectArray(static_cast<jsize>(count), object, nullptr);
  if (!ctor || !result)
    return nullptr;
  for (uint64_t i = 0; i < count; ++i) {
    const auto &cell = values[i];
    if (cell.reserved)
      return nullptr;
    jobject value = nullptr;
    switch (cell.kind) {
    case 0:
      break;
    case 1:
      value = env->NewObject(number, ctor, static_cast<jlong>(cell.integer));
      break;
    case 2:
      value = database_text(env, cell.bytes.data, cell.bytes.len);
      break;
    case 3:
      if (cell.bytes.len > 33554432 || (cell.bytes.len && !cell.bytes.data))
        return nullptr;
      value =
          java_bytes(env, cell.bytes.data, static_cast<size_t>(cell.bytes.len));
      break;
    default:
      return nullptr;
    }
    if ((cell.kind != 0 && !value) || env->ExceptionCheck())
      return nullptr;
    env->SetObjectArrayElement(result, static_cast<jsize>(i), value);
    if (value)
      env->DeleteLocalRef(value);
  }
  return result;
}
int32_t database_status(DatabaseContext *db, JNIEnv *env, const char *name) {
  auto id = database_method(env, db, name, "(Z)I");
  if (!id)
    return exception_code(env);
  const auto code =
      env->CallIntMethod(db->host, id, db->secure ? JNI_TRUE : JNI_FALSE);
  return env->ExceptionCheck() ? exception_code(env) : code;
}
int32_t database_run(void *context, citizensdk_store_job_t job,
                     void *job_context) noexcept {
  try {
    if (!context || !job)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto lock_id = database_method(env, db, "databaseLock", "(Z)I"),
         unlock_id = database_method(env, db, "databaseUnlock", "(Z)I");
    if (!lock_id || !unlock_id || env->ExceptionCheck())
      return exception_code(env);
    auto code = env->CallIntMethod(db->host, lock_id,
                                   db->secure ? JNI_TRUE : JNI_FALSE);
    if (env->ExceptionCheck())
      return exception_code(env);
    if (code != kOk)
      return code;
    code = job(job_context);
    auto unlock = env->CallIntMethod(db->host, unlock_id,
                                     db->secure ? JNI_TRUE : JNI_FALSE);
    if (env->ExceptionCheck())
      unlock = exception_code(env);
    return code == kOk ? unlock : code;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_execute(void *context, citizensdk_bytes_view_t sql,
                         const citizensdk_sql_value_t *values, uint64_t count,
                         uint64_t *changes) noexcept {
  try {
    if (!context || !changes || sql.len > 65536)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto text = database_text(env, sql.data, sql.len);
    auto args = database_values(env, values, count);
    auto id = database_method(env, db, "databaseExecute",
                              "(ZLjava/lang/String;[Ljava/lang/Object;)J");
    if (!text || !args || !id)
      return exception_code(env);
    auto value = env->CallLongMethod(
        db->host, id, db->secure ? JNI_TRUE : JNI_FALSE, text, args);
    if (env->ExceptionCheck())
      return exception_code(env);
    if (value < 0)
      return CITIZENSDK_ERROR_STORAGE;
    *changes = static_cast<uint64_t>(value);
    return kOk;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_query(void *context, citizensdk_bytes_view_t sql,
                       const citizensdk_sql_value_t *values, uint64_t count,
                       uint64_t maximum, uint64_t budget,
                       citizensdk_store_row_t receive,
                       void *row_context) noexcept {
  try {
    if (!context || !receive || sql.len > 65536 || maximum > 65537 ||
        budget > 33554432)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto text = database_text(env, sql.data, sql.len);
    auto args = database_values(env, values, count);
    auto method = database_method(
        env, db, "databaseCursor",
        "(ZLjava/lang/String;[Ljava/lang/Object;)Landroid/database/Cursor;");
    jclass cursor_type = env->FindClass("android/database/Cursor"),
           string_type = env->FindClass("java/lang/String");
    if (!text || !args || !method || !cursor_type || !string_type)
      return exception_code(env);
    // 取得游标前解析所有方法，包括close，任何退出都必须释放游标。 / All methods are resolved before obtaining the cursor, including close, and any exit must release the cursor.
    auto columns_id = env->GetMethodID(cursor_type, "getColumnCount", "()I"),
         next_id = env->GetMethodID(cursor_type, "moveToNext", "()Z"),
         type_id = env->GetMethodID(cursor_type, "getType", "(I)I"),
         integer_id = env->GetMethodID(cursor_type, "getLong", "(I)J"),
         text_id = env->GetMethodID(cursor_type, "getString",
                                    "(I)Ljava/lang/String;"),
         blob_id = env->GetMethodID(cursor_type, "getBlob", "(I)[B"),
         close_id = env->GetMethodID(cursor_type, "close", "()V"),
         bytes_id = env->GetMethodID(string_type, "getBytes",
                                     "(Ljava/lang/String;)[B");
    auto charset = env->NewStringUTF("UTF-8");
    if (!columns_id || !next_id || !type_id || !integer_id || !text_id ||
        !blob_id || !close_id || !bytes_id || !charset || env->ExceptionCheck())
      return exception_code(env);
    auto cursor = env->CallObjectMethod(
        db->host, method, db->secure ? JNI_TRUE : JNI_FALSE, text, args);
    if (env->ExceptionCheck())
      return exception_code(env);
    if (!cursor)
      return kInternal;
    int32_t result = kInternal;
    {
      struct Close {
        JNIEnv *env;
        jobject cursor;
        jmethodID id;
        int32_t &code;
        ~Close() {
          env->CallVoidMethod(cursor, id);
          if (env->ExceptionCheck()) {
            const auto failure = exception_code(env);
            if (code == kOk)
              code = failure;
          }
        }
      } close{env, cursor, close_id, result};
      try {
        result = [&]() -> int32_t {
          const auto n = env->CallIntMethod(cursor, columns_id);
          if (env->ExceptionCheck())
            return exception_code(env);
          if (n < 0 || n > 64)
            return CITIZENSDK_ERROR_STORAGE;
          uint64_t rows = 0;
          while (true) {
            const auto next = env->CallBooleanMethod(cursor, next_id);
            if (env->ExceptionCheck())
              return exception_code(env);
            if (next != JNI_TRUE)
              break;
            if (++rows > maximum)
              return CITIZENSDK_ERROR_STORAGE;
            if (env->PushLocalFrame(128) != JNI_OK)
              return exception_code(env);
            struct Pop {
              JNIEnv *env;
              ~Pop() { env->PopLocalFrame(nullptr); }
            } pop{env};
            uint64_t remaining = budget;
            std::vector<citizensdk_sql_value_t> cells(static_cast<size_t>(n));
            std::vector<std::vector<uint8_t>> bytes(static_cast<size_t>(n));
            for (jint column = 0; column < n; ++column) {
              auto &cell = cells[static_cast<size_t>(column)];
              const auto kind = env->CallIntMethod(cursor, type_id, column);
              if (env->ExceptionCheck())
                return exception_code(env);
              if (kind == 0)
                cell.kind = 0;
              else if (kind == 1) {
                cell.kind = 1;
                cell.integer = env->CallLongMethod(cursor, integer_id, column);
              } else {
                jbyteArray data = nullptr;
                if (kind == 3) {
                  cell.kind = 2;
                  auto value = env->CallObjectMethod(cursor, text_id, column);
                  if (env->ExceptionCheck())
                    return exception_code(env);
                  if (!value)
                    return CITIZENSDK_ERROR_STORAGE;
                  data = static_cast<jbyteArray>(
                      env->CallObjectMethod(value, bytes_id, charset));
                } else if (kind == 4) {
                  cell.kind = 3;
                  data = static_cast<jbyteArray>(
                      env->CallObjectMethod(cursor, blob_id, column));
                } else
                  return CITIZENSDK_ERROR_STORAGE;
                if (env->ExceptionCheck())
                  return exception_code(env);
                if (!data)
                  return CITIZENSDK_ERROR_STORAGE;
                const auto length = env->GetArrayLength(data);
                if (length < 0 || static_cast<uint64_t>(length) > remaining)
                  return CITIZENSDK_ERROR_STORAGE;
                remaining -= static_cast<uint64_t>(length);
                auto &copy = bytes[static_cast<size_t>(column)];
                copy.resize(static_cast<size_t>(length));
                if (length)
                  env->GetByteArrayRegion(
                      data, 0, length, reinterpret_cast<jbyte *>(copy.data()));
                cell.bytes = view(copy);
              }
              if (env->ExceptionCheck())
                return exception_code(env);
            }
            const auto code = receive(row_context, cells.data(), cells.size());
            if (code != kOk)
              return code;
          }
          return kOk;
        }();
      } catch (...) {
        result = kInternal;
      }
    }
    return result;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_begin(void *context) noexcept {
  try {
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    return frame.valid ? database_status(db, frame.scoped.env, "databaseBegin")
                       : kInternal;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_end(void *context, uint8_t commit) noexcept {
  try {
    if (commit > 1)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto id = database_method(env, db, "databaseEnd", "(ZZ)I");
    if (!id)
      return exception_code(env);
    const auto result =
        env->CallIntMethod(db->host, id, db->secure ? JNI_TRUE : JNI_FALSE,
                           commit ? JNI_TRUE : JNI_FALSE);
    return env->ExceptionCheck() ? exception_code(env) : result;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_wal(void *context) noexcept {
  try {
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    return frame.valid ? database_status(db, frame.scoped.env, "databaseWal")
                       : kInternal;
  } catch (...) {
    return kInternal;
  }
}
citizensdk_store_v1_t database_config(DatabaseContext &db) {
  return {sizeof(citizensdk_store_v1_t),
          CITIZENSDK_ABI_VERSION,
          &db,
          database_run,
          database_execute,
          database_query,
          database_begin,
          database_end,
          database_wal};
}
bool id_bytes(JNIEnv *env, jbyteArray value, void *out, jsize length) {
  if (!value || env->GetArrayLength(value) != length)
    return false;
  env->GetByteArrayRegion(value, 0, length, static_cast<jbyte *>(out));
  return !env->ExceptionCheck();
}

void event_callback(void *context, const citizensdk_event_t *event) {
  if (context != nullptr && event != nullptr) {
    static_cast<Host *>(context)->dispatch_event(*event);
  }
}

} // namespace

jboolean store_generation(JNIEnv *env, jclass, jobject host, jint action,
                          jint index, jbyteArray generation,
                          jbyteArray operation) {
  try {
    DatabaseContext db{};
    env->GetJavaVM(&db.vm);
    db.host = host;
    db.secure = true;
    auto resource = database_config(db);
    citizensdk_host_wallet_key_ref_v1_t key{};
    key.struct_size = sizeof(key);
    key.abi_version = CITIZENSDK_ABI_VERSION;
    key.wallet_index = static_cast<uint32_t>(index);
    citizensdk_host_id128_t op{};
    uint8_t value = 0;
    if (!id_bytes(env, generation, key.generation.bytes, 16) ||
        !id_bytes(env, operation, op.bytes, 16)) {
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "vault identity length differs");
      return JNI_FALSE;
    }
    const auto code = citizensdk_store_generation(
        &resource, static_cast<uint32_t>(action), &key, &op, &value);
    if (code != kOk) {
      throw_sdk(env, code, "Rust vault state failed");
      return JNI_FALSE;
    }
    return value ? JNI_TRUE : JNI_FALSE;
  } catch (...) {
    throw_sdk(env, kInternal, "vault state failed");
    return JNI_FALSE;
  }
}
jbyteArray store_generations(JNIEnv *env, jclass, jobject host) {
  try {
    DatabaseContext db{};
    env->GetJavaVM(&db.vm);
    db.host = host;
    db.secure = true;
    auto resource = database_config(db);
    std::vector<citizensdk_host_wallet_key_ref_v1_t> keys(65536);
    uint64_t count = 0;
    const auto code = citizensdk_store_generations(&resource, keys.data(),
                                                   keys.size(), &count);
    if (code != kOk) {
      throw_sdk(env, code, "Rust vault enumeration failed");
      return nullptr;
    }
    if (count > keys.size()) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "vault count differs");
      return nullptr;
    }
    std::vector<uint8_t> bytes;
    bytes.reserve(static_cast<size_t>(count) * 20);
    for (size_t i = 0; i < static_cast<size_t>(count); ++i) {
      auto index = keys[i].wallet_index;
      for (unsigned shift = 0; shift < 32; shift += 8)
        bytes.push_back(static_cast<uint8_t>(index >> shift));
      bytes.insert(bytes.end(), std::begin(keys[i].generation.bytes),
                   std::end(keys[i].generation.bytes));
    }
    return java_bytes(env, bytes.data(), bytes.size());
  } catch (...) {
    throw_sdk(env, kInternal, "vault enumeration failed");
    return nullptr;
  }
}

Host::Host(JavaVM *vm, JNIEnv *env,
                                           jobject host_services)
    : vm_(vm), host_services_(env->NewGlobalRef(host_services)) {
  public_context_ = {vm_, host_services_, false};
  secure_context_ = {vm_, host_services_, true};
  database_ = database_config(public_context_);
  secure_database_ = database_config(secure_context_);

  vault_.struct_size = sizeof(vault_);
  vault_.abi_version = CITIZENSDK_ABI_VERSION;
  vault_.context = this;
  vault_.availability = vault_availability;
  vault_.ensure_wallet_kek = vault_ensure;
  vault_.has_wallet_kek = vault_has;
  vault_.wrap_dek = vault_wrap;
  vault_.unwrap_dek = vault_unwrap;
  vault_.retire_wallet_kek = vault_retire;
  vault_.authorize_add_accounts = vault_authorize_add_accounts;
  vault_.has_any_wallet_key = wallet_key_presence;
}

Host::~Host() {
  ScopedEnv scoped(vm_);
  if (scoped.env != nullptr) {
    if (native_owner_ != nullptr)
      scoped.env->DeleteGlobalRef(native_owner_);
    if (host_services_ != nullptr)
      scoped.env->DeleteGlobalRef(host_services_);
  }
}

bool Host::create(JNIEnv *env,
                                  const std::vector<uint8_t> &country,
                                  const std::vector<uint8_t> &network,
                                  const std::vector<uint8_t> &scope,
                                  uint32_t modules) {
  citizensdk_create_options_t options{};
  options.struct_size = sizeof(options);
  options.abi_version = CITIZENSDK_ABI_VERSION;
  options.country_code = view(country);
  options.network_config = view(network);
  static constexpr uint8_t kName[] = "CitizenSDK";
  static constexpr uint8_t kVersion[] = "1.0.0";
  options.system_name = {kName, sizeof(kName) - 1};
  options.system_version = {kVersion, sizeof(kVersion) - 1};
  // 只投影所选资源组；模块依赖和编译能力统一由 Rust 校验。 / Only the selected resource group is projected; module dependency and compilation ability are verified by Rust.
  const bool secrets =
      (modules & (CITIZENSDK_MODULE_WALLET | CITIZENSDK_MODULE_SIGNING)) != 0;
  const bool public_database =
      (modules & (CITIZENSDK_MODULE_CHAIN | CITIZENSDK_MODULE_HISTORY)) != 0;
  const citizensdk_stores_v1_t stores{
      sizeof(citizensdk_stores_v1_t), CITIZENSDK_ABI_VERSION,
      public_database ? &database_ : nullptr,
      secrets ? &secure_database_ : nullptr, secrets ? &vault_ : nullptr, view(scope)};
  int32_t code = citizensdk_create(&options, modules, &stores, &handle_);
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK Core creation failed");
    return false;
  }
  return true;
}

bool Host::bind(JNIEnv *env, jobject native_owner) {
  if (native_owner_ != nullptr) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_STATE,
              "CitizenSDK native callback is already bound");
    return false;
  }
  native_owner_ = env->NewGlobalRef(native_owner);
  if (native_owner_ == nullptr)
    return false;
  int32_t code = citizensdk_set_event_callback(handle_, event_callback, this);
  callback_bound_ = code == kOk;
  if (code == kOk) {
    code = citizensdk_subscribe_capability_changes(handle_);
    capability_subscribed_ = code == kOk;
  }
  if (code != kOk) {
    if (callback_bound_ &&
        citizensdk_set_event_callback(handle_, nullptr, nullptr) == kOk) {
      callback_bound_ = false;
    }
    if (!callback_bound_) {
      env->DeleteGlobalRef(native_owner_);
      native_owner_ = nullptr;
    }
    throw_sdk(env, code, "CitizenSDK callback binding failed");
    return false;
  }
  return true;
}

bool Host::destroy(JNIEnv *env) {
  {
    std::lock_guard<std::mutex> lock(inspection_mutex_);
    if (!inspection_requests_.empty()) {
      throw_sdk(env, CITIZENSDK_ERROR_BUSY, "钱包检查请求尚未排空");
      return false;
    }
    // SDK关闭也回收未被上层领取的检查结果，避免丢失页面引用后永久BUSY。 / SDK shutdown also recovers the inspection results that have not been received by the upper layer to avoid permanent BUSY after losing the page reference.
    for (auto it = wallet_inspections_.begin();
         it != wallet_inspections_.end();) {
      const auto code = citizensdk_result_release(*it);
      if (code != kOk) {
        throw_sdk(env, code, "钱包检查资源释放失败");
        return false;
      }
      it = wallet_inspections_.erase(it);
    }
  }
  {
    std::lock_guard<std::mutex> lock(qr_mutex_);
    if (!qr_reviews_.empty()) {
      throw_sdk(env, CITIZENSDK_ERROR_BUSY,
                "CitizenSDK QR review is still owned by its window");
      return false;
    }
  }
  {
    std::lock_guard<std::mutex> lock(vault_status_mutex_);
    if (!vault_status_operations_.empty()) {
      throw_sdk(env, CITIZENSDK_ERROR_BUSY,
                "CitizenSDK hardware authentication is still pending");
      return false;
    }
  }
  while (true) {
    uint64_t token = 0;
    citizensdk_prepared_wallet_handle_t prepared = 0;
    {
      std::lock_guard<std::mutex> lock(prepared_mutex_);
      if (prepared_.empty())
        break;
      token = prepared_.begin()->first;
      prepared = prepared_.begin()->second;
    }
    const int32_t code = citizensdk_prepared_wallet_release(handle_, prepared);
    if (code != kOk) {
      throw_sdk(env, code, "CitizenSDK prepared wallet is busy");
      return false;
    }
    std::lock_guard<std::mutex> lock(prepared_mutex_);
    const auto found = prepared_.find(token);
    if (found != prepared_.end() && found->second == prepared) {
      prepared_.erase(found);
    }
  }
  if (native_owner_ != nullptr) {
    if (capability_subscribed_) {
      const int32_t code = citizensdk_unsubscribe_capability_changes(handle_);
      if (code != kOk) {
        throw_sdk(env, code, "CitizenSDK capability monitor is busy");
        return false;
      }
      capability_subscribed_ = false;
    }
    if (callback_bound_) {
      const int32_t code =
          citizensdk_set_event_callback(handle_, nullptr, nullptr);
      if (code != kOk) {
        throw_sdk(env, code, "CitizenSDK callback could not be cleared");
        return false;
      }
      callback_bound_ = false;
    }
  }
  const int32_t code = citizensdk_destroy(handle_);
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK destruction failed");
    return false;
  }
  handle_ = 0;
  if (native_owner_ != nullptr) {
    env->DeleteGlobalRef(native_owner_);
    native_owner_ = nullptr;
  }
  return true;
}

void Host::remember_prepared(
    uint64_t token, citizensdk_prepared_wallet_handle_t handle) {
  std::lock_guard<std::mutex> lock(prepared_mutex_);
  prepared_.emplace(token, handle);
}

bool Host::prepared(
    uint64_t token, citizensdk_prepared_wallet_handle_t *out) const {
  std::lock_guard<std::mutex> lock(prepared_mutex_);
  const auto found = prepared_.find(token);
  if (found == prepared_.end())
    return false;
  *out = found->second;
  return true;
}

bool Host::forget_prepared(
    uint64_t token, citizensdk_prepared_wallet_handle_t *out) {
  std::lock_guard<std::mutex> lock(prepared_mutex_);
  const auto found = prepared_.find(token);
  if (found == prepared_.end())
    return false;
  *out = found->second;
  prepared_.erase(found);
  return true;
}

void Host::remember_vault_status(
    uint64_t operation_id, void *sdk_context,
    citizensdk_host_status_completion_v1_t completion) {
  std::lock_guard<std::mutex> lock(vault_status_mutex_);
  vault_status_operations_.emplace(operation_id,
                                   PendingVaultStatus{sdk_context, completion});
}

bool Host::reject_vault_status(uint64_t operation_id) {
  std::lock_guard<std::mutex> lock(vault_status_mutex_);
  return vault_status_operations_.erase(operation_id) == 1;
}

void Host::complete_vault_status(uint64_t operation_id,
                                                 int32_t error_code) {
  PendingVaultStatus pending{};
  {
    std::lock_guard<std::mutex> lock(vault_status_mutex_);
    const auto found = vault_status_operations_.find(operation_id);
    if (found == vault_status_operations_.end())
      return;
    pending = found->second;
    vault_status_operations_.erase(found);
  }
  complete_status(operation_id, pending.sdk_context, pending.completion,
                  error_code);
}

int32_t Host::inspect_wallets(citizensdk_request_id_t *out) {
  // 与真实请求接纳共锁，完成回调不能早于标记登记；不分配第二请求编号。 / It is locked with the real request acceptance, and the completion of the callback cannot be registered earlier than the mark registration; the second request number is not assigned.
  std::lock_guard<std::mutex> lock(inspection_mutex_);
  if (inspection_requests_.size() + wallet_inspections_.size() >= 64)
    return CITIZENSDK_ERROR_QUEUE_FULL;
  const auto code = citizensdk_get_wallet_state(handle_, out);
  if (code == kOk)
    inspection_requests_.insert(*out);
  return code;
}

bool Host::has_wallet_inspection(uint64_t result) const {
  std::lock_guard<std::mutex> lock(inspection_mutex_);
  return wallet_inspections_.count(result) != 0;
}

int32_t Host::release_wallet_inspection(uint64_t result) {
  std::lock_guard<std::mutex> lock(inspection_mutex_);
  if (wallet_inspections_.count(result) == 0)
    return CITIZENSDK_ERROR_NOT_FOUND;
  const auto code = citizensdk_result_release(result);
  if (code == kOk)
    wallet_inspections_.erase(result);
  return code;
}

bool Host::has_qr_review(uint64_t result) const {
  std::lock_guard<std::mutex> lock(qr_mutex_);
  return qr_reviews_.count(result) != 0;
}

void Host::release_qr_review(uint64_t result) {
  bool owned;
  {
    std::lock_guard<std::mutex> lock(qr_mutex_);
    owned = qr_reviews_.erase(result) != 0;
  }
  if (owned)
    citizensdk_result_release(result);
}

int32_t Host::release_completion(uint64_t result, bool keep) {
  if (has_qr_review(result)) {
    if (!keep)
      release_qr_review(result);
    return kOk;
  }
  if (has_wallet_inspection(result)) {
    return keep ? kOk : release_wallet_inspection(result);
  }
  citizensdk_result_info_t info{};
  info.struct_size = sizeof(info);
  info.abi_version = CITIZENSDK_ABI_VERSION;
  const auto status = citizensdk_result_get_info(result, &info);
  if (status != kOk)
    return status;
  if (!keep && info.error_code == kOk &&
      info.kind == CITIZENSDK_RESULT_PREPARED_WALLET) {
    citizensdk_prepared_wallet_info_t value{};
    value.struct_size = sizeof(value);
    value.abi_version = CITIZENSDK_ABI_VERSION;
    if (citizensdk_result_get_prepared_wallet(result, &value) == kOk) {
      citizensdk_prepared_wallet_handle_t owned{};
      forget_prepared(value.prepared_wallet, &owned);
      (void)citizensdk_prepared_wallet_release(handle_, value.prepared_wallet);
    }
  }
  if (!keep && info.error_code == kOk &&
      info.kind == CITIZENSDK_RESULT_PREPARED_TRANSACTION) {
    citizensdk_prepared_transaction_info_t value{};
    value.struct_size = sizeof(value);
    value.abi_version = CITIZENSDK_ABI_VERSION;
    if (citizensdk_result_get_prepared_transaction(result, &value) == kOk)
      (void)citizensdk_prepared_transaction_release(handle_,
                                                    value.prepared_transaction);
  }
  return citizensdk_result_release(result);
}

void Host::dispatch_event(const citizensdk_event_t &event) {
  if (native_owner_ == nullptr)
    return;
  ScopedEnv scoped(vm_);
  if (scoped.env == nullptr)
    return;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(native_owner_);
  if (event.event_type == CITIZENSDK_EVENT_REQUEST_COMPLETED) {
    citizensdk_result_info_t info{};
    info.struct_size = sizeof(info);
    info.abi_version = CITIZENSDK_ABI_VERSION;
    const auto status = citizensdk_result_get_info(event.result, &info);
    {
      std::lock_guard<std::mutex> lock(inspection_mutex_);
      const bool requested = inspection_requests_.erase(event.request_id) != 0;
      if (requested && status == kOk && info.error_code == kOk &&
          info.kind == CITIZENSDK_RESULT_WALLET_STATE)
        wallet_inspections_.insert(event.result);
    }
    if (status == kOk && info.error_code == kOk &&
        info.kind == CITIZENSDK_RESULT_QR_REVIEW) {
      std::lock_guard<std::mutex> lock(qr_mutex_);
      qr_reviews_.insert(event.result);
    }
    auto method = env->GetMethodID(type, "onNativeRequestCompleted", "(JJ)Z");
    const auto accepted =
        method ? env->CallBooleanMethod(native_owner_, method,
                                        static_cast<jlong>(event.request_id),
                                        static_cast<jlong>(event.result))
               : JNI_FALSE;
    if (accepted != JNI_TRUE || env->ExceptionCheck())
      release_completion(event.result, false);
  } else if (event.event_type == CITIZENSDK_EVENT_WATCH_UPDATE) {
    citizensdk_result_release(event.result);
  } else if (event.event_type == CITIZENSDK_EVENT_CAPABILITIES_CHANGED) {
    auto method = env->GetMethodID(type, "onNativeCapabilities", "(J)V");
    if (method)
      env->CallVoidMethod(native_owner_, method,
                          static_cast<jlong>(event.sequence));
  } else if (event.event_type == CITIZENSDK_EVENT_HISTORY_CHANGED &&
             event.request_id == 0 && event.result == 0 &&
             event.capability_revision == 0 && event.reserved == 0) {
    jmethodID method = env->GetMethodID(type, "onNativeHistoryChanged", "(J)V");
    if (method != nullptr)
      env->CallVoidMethod(native_owner_, method,
                          static_cast<jlong>(event.sequence));
  } else if (event.event_type == CITIZENSDK_EVENT_WALLET_CHANGED &&
             event.request_id == 0 && event.result == 0 &&
             event.capability_revision == 0 && event.reserved == 0) {
    jmethodID method = env->GetMethodID(type, "onNativeWalletChanged", "(J)V");
    if (method != nullptr)
      env->CallVoidMethod(native_owner_, method,
                          static_cast<jlong>(event.sequence));
  } else if (event.event_type == CITIZENSDK_EVENT_FINALIZED_BLOCK_CHANGED) {
    jboolean accepted = JNI_FALSE;
    if (event.request_id == 0 && event.result &&
        event.capability_revision == 0 && event.reserved == 0) {
      auto method =
          env->GetMethodID(type, "onNativeFinalizedBlockChanged", "(JJ)Z");
      if (method)
        accepted = env->CallBooleanMethod(native_owner_, method,
                                          static_cast<jlong>(event.sequence),
                                          static_cast<jlong>(event.result));
    }
    if (event.result && (accepted != JNI_TRUE || env->ExceptionCheck()))
      release_completion(event.result, false);
  } else if (event.event_type == CITIZENSDK_EVENT_LIFECYCLE_CHANGED) {
    citizensdk_lifecycle_t lifecycle = 0;
    if (citizensdk_get_lifecycle(handle_, &lifecycle) == kOk) {
      jmethodID method = env->GetMethodID(type, "onNativeLifecycle", "(JI)V");
      if (method != nullptr) {
        env->CallVoidMethod(native_owner_, method,
                            static_cast<jlong>(event.sequence),
                            static_cast<jint>(lifecycle));
      }
    }
  }
  if (env->ExceptionCheck())
    env->ExceptionClear();
  env->DeleteLocalRef(type);
}

} // namespace citizen::sdk::jni

// Core结果直接构造实际Kotlin模型；不产生第二份二进制业务协议。 / Core results directly construct the actual Kotlin model; it does not generate a second binary business protocol.
#include <array>
#include <climits>
#include <limits>
#include <string>
#include <vector>

namespace citizen::sdk::jni {
namespace {
struct JavaFailure {};
void checked(JNIEnv *env) {
  if (env->ExceptionCheck())
    throw JavaFailure{};
}
void require(JNIEnv *env, int32_t code) {
  if (code != CITIZENSDK_OK) {
    throw_sdk(env, code, "Core结果读取失败");
    throw JavaFailure{};
  }
}
template <class T> T output() {
  T value{};
  value.struct_size = sizeof(T);
  value.abi_version = CITIZENSDK_ABI_VERSION;
  return value;
}
jclass type(JNIEnv *env, const char *name) {
  auto value = env->FindClass(name);
  checked(env);
  if (!value)
    throw JavaFailure{};
  return value;
}
template <class... A>
jobject model(JNIEnv *env, const char *name, const char *signature, A... args) {
  auto clazz = type(env, (std::string("org/citizen/sdk/") + name).c_str());
  const auto init = env->GetMethodID(clazz, "<init>", signature);
  checked(env);
  auto value = env->NewObject(clazz, init, args...);
  env->DeleteLocalRef(clazz);
  checked(env);
  return value;
}
jstring decimal(JNIEnv *env, uint64_t value) {
  auto out = env->NewStringUTF(std::to_string(value).c_str());
  checked(env);
  return out;
}
jbyteArray bytes(JNIEnv *env, const uint8_t *data, uint64_t length) {
  if (length > INT_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core字节长度超界");
    throw JavaFailure{};
  }
  auto value = env->NewByteArray(static_cast<jsize>(length));
  checked(env);
  if (length)
    env->SetByteArrayRegion(value, 0, static_cast<jsize>(length),
                            reinterpret_cast<const jbyte *>(data));
  checked(env);
  return value;
}
jstring text(JNIEnv *env, const uint8_t *data, uint64_t length) {
  // Java String(byte[], UTF_8)正确处理NUL和非BMP字符，不把UTF-8误当modified / Java String(byte[], UTF_8) correctly handles NUL and non-BMP characters, and does not mistake UTF-8 for modified.
  // UTF-8。
  auto encoded = bytes(env, data, length);
  auto charset = type(env, "java/nio/charset/StandardCharsets");
  auto key =
      env->GetStaticFieldID(charset, "UTF_8", "Ljava/nio/charset/Charset;");
  checked(env);
  auto utf8 = env->GetStaticObjectField(charset, key);
  auto clazz = type(env, "java/lang/String");
  auto init =
      env->GetMethodID(clazz, "<init>", "([BLjava/nio/charset/Charset;)V");
  checked(env);
  auto value = static_cast<jstring>(env->NewObject(clazz, init, encoded, utf8));
  env->DeleteLocalRef(encoded);
  env->DeleteLocalRef(utf8);
  env->DeleteLocalRef(charset);
  env->DeleteLocalRef(clazz);
  checked(env);
  return value;
}
jstring text(JNIEnv *env, const std::vector<uint8_t> &value) {
  return text(env, value.data(), value.size());
}
jstring hex(JNIEnv *env, const uint8_t *data, size_t length) {
  constexpr char digits[] = "0123456789abcdef";
  std::string value = "0x";
  value.reserve(2 + length * 2);
  for (size_t i = 0; i < length; ++i) {
    value += digits[data[i] >> 4];
    value += digits[data[i] & 15];
  }
  auto result = env->NewStringUTF(value.c_str());
  checked(env);
  return result;
}
jobject number(JNIEnv *env, uint64_t value) {
  auto clazz = type(env, "java/lang/Long");
  auto method = env->GetStaticMethodID(clazz, "valueOf", "(J)Ljava/lang/Long;");
  checked(env);
  auto result =
      env->CallStaticObjectMethod(clazz, method, static_cast<jlong>(value));
  env->DeleteLocalRef(clazz);
  checked(env);
  return result;
}
jobject enumeration(JNIEnv *env, const char *name, uint32_t value,
                    uint32_t first = 1) {
  auto full = std::string("org/citizen/sdk/") + name;
  auto clazz = type(env, full.c_str());
  const auto signature = std::string("()[L") + full + ";";
  auto method = env->GetStaticMethodID(clazz, "values", signature.c_str());
  checked(env);
  auto all =
      static_cast<jobjectArray>(env->CallStaticObjectMethod(clazz, method));
  checked(env);
  auto count = env->GetArrayLength(all);
  if (value < first || value - first >= static_cast<uint32_t>(count)) {
    env->DeleteLocalRef(all);
    env->DeleteLocalRef(clazz);
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core枚举值超界");
    throw JavaFailure{};
  }
  auto result =
      env->GetObjectArrayElement(all, static_cast<jsize>(value - first));
  env->DeleteLocalRef(all);
  env->DeleteLocalRef(clazz);
  checked(env);
  return result;
}
struct List {
  JNIEnv *env;
  jobject value;
  jmethodID add;
  explicit List(JNIEnv *environment, uint32_t capacity) : env(environment) {
    if (capacity > INT_MAX) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core列表长度超界");
      throw JavaFailure{};
    }
    auto clazz = type(env, "java/util/ArrayList");
    auto init = env->GetMethodID(clazz, "<init>", "(I)V");
    add = env->GetMethodID(clazz, "add", "(Ljava/lang/Object;)Z");
    checked(env);
    value = env->NewObject(clazz, init, static_cast<jint>(capacity));
    env->DeleteLocalRef(clazz);
    checked(env);
  }
  void push(jobject item) {
    env->CallBooleanMethod(value, add, item);
    checked(env);
  }
};
struct Local {
  JNIEnv *env;
  explicit Local(JNIEnv *value) : env(value) {
    if (env->PushLocalFrame(64) < 0)
      throw JavaFailure{};
  }
  ~Local() { env->PopLocalFrame(nullptr); }
};
template <class Call>
std::vector<uint8_t> copy(JNIEnv *env, Call call,
                          uint64_t maximum = 64U * 1024U * 1024U) {
  uint64_t size = 0;
  require(env, call(nullptr, 0, &size));
  if (size > maximum || size > INT_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core缓冲长度超界");
    throw JavaFailure{};
  }
  std::vector<uint8_t> value(static_cast<size_t>(size));
  require(env, call(value.empty() ? nullptr : value.data(), size, &size));
  if (size != value.size()) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core缓冲长度变化");
    throw JavaFailure{};
  }
  return value;
}
jobject block(JNIEnv *env, const citizensdk_block_ref_t &value) {
  return model(env, "CitizenBlockRef",
               "([BLjava/lang/String;Lorg/citizen/sdk/CitizenFinality;)V",
               bytes(env, value.hash, 32), decimal(env, value.number),
               enumeration(env, "CitizenFinality", value.finality));
}
jobject amount(JNIEnv *env, const citizensdk_u128_t &value) {
  std::array<uint8_t, 16> magnitude{};
  for (size_t i = 0; i < 8; ++i) {
    magnitude[15 - i] = static_cast<uint8_t>(value.low >> (i * 8));
    magnitude[7 - i] = static_cast<uint8_t>(value.high >> (i * 8));
  }
  auto clazz = type(env, "java/math/BigInteger");
  auto init = env->GetMethodID(clazz, "<init>", "(I[B)V");
  auto method = env->GetMethodID(clazz, "toString", "()Ljava/lang/String;");
  checked(env);
  auto integer = env->NewObject(clazz, init, 1,
                                bytes(env, magnitude.data(), magnitude.size()));
  checked(env);
  auto decimalValue =
      static_cast<jstring>(env->CallObjectMethod(integer, method));
  checked(env);
  auto result =
      model(env, "CitizenU128", "(Ljava/lang/String;)V", decimalValue);
  env->DeleteLocalRef(clazz);
  env->DeleteLocalRef(integer);
  return result;
}
jobject balance(JNIEnv *env, const citizensdk_account_balance_info_t &value) {
  return model(
      env, "CitizenAccountBalance",
      "(Lorg/citizen/sdk/CitizenBlockRef;[BLorg/citizen/sdk/CitizenU128;Lorg/"
      "citizen/sdk/CitizenU128;Lorg/citizen/sdk/CitizenU128;)V",
      block(env, value.block), bytes(env, value.account_id.bytes, 32),
      amount(env, value.free_fen), amount(env, value.reserved_fen),
      amount(env, value.total_fen));
}
jobject execution(JNIEnv *env, const citizensdk_execution_info_t &value) {
  return model(
      env, "CitizenExecution",
      "(Lorg/citizen/sdk/CitizenExecutionStatus;JLorg/citizen/sdk/"
      "CitizenBlockRef;Ljava/lang/Long;Ljava/lang/Long;Ljava/lang/Long;)V",
      enumeration(env, "CitizenExecutionStatus", value.status),
      static_cast<jlong>(value.reason_or_dispatch_variant),
      value.has_block ? block(env, value.block) : nullptr,
      value.has_extrinsic_index ? number(env, value.extrinsic_index) : nullptr,
      value.has_module ? number(env, value.pallet_index) : nullptr,
      value.has_module ? number(env, value.error_index) : nullptr);
}
jobject profile(JNIEnv *env, uint64_t result) {
  auto info = output<citizensdk_wallet_profile_info_t>();
  require(env, citizensdk_result_get_wallet_profile(result, &info));
  if (!info.present)
    return nullptr;
  List accounts(env, info.account_count);
  for (uint32_t i = 0; i < info.account_count; ++i) {
    Local local(env);
    auto value = output<citizensdk_wallet_account_info_t>();
    uint64_t addressSize = 0, nameSize = 0;
    require(env, citizensdk_result_get_wallet_account(result, i, &value,
                                                      nullptr, 0, &addressSize,
                                                      nullptr, 0, &nameSize));
    if (addressSize > 128 || nameSize > 120) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core账户文本超界");
      throw JavaFailure{};
    }
    std::vector<uint8_t> address(static_cast<size_t>(addressSize)),
        name(static_cast<size_t>(nameSize));
    require(env, citizensdk_result_get_wallet_account(
                     result, i, &value, address.data(), addressSize,
                     &addressSize, name.data(), nameSize, &nameSize));
    accounts.push(model(
        env, "CitizenWalletAccount",
        "(J[BLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
        static_cast<jlong>(value.index), bytes(env, value.account_id.bytes, 32),
        text(env, address), name.empty() ? nullptr : text(env, name),
        decimal(env, value.created_at_millis),
        static_cast<jboolean>(value.is_active)));
  }
  auto name = copy(
      env,
      [&](auto b, auto n, auto r) {
        return citizensdk_wallet_profile_copy_name(result, b, n, r);
      },
      120);
  return model(env, "CitizenWalletProfile",
               "(Lorg/citizen/sdk/CitizenWalletOrigin;JLjava/lang/"
               "String;[B[BLjava/util/List;Ljava/lang/String;)V",
               enumeration(env, "CitizenWalletOrigin", info.origin),
               static_cast<jlong>(info.wallet_index),
               decimal(env, info.created_at_millis),
               bytes(env, info.master_account_id.bytes, 32),
               bytes(env, info.active_account_id.bytes, 32), accounts.value,
               text(env, name));
}
jobject wallet(JNIEnv *env, uint64_t result) {
  auto info = output<citizensdk_wallet_state_info_t>();
  require(env, citizensdk_result_get_wallet_state(result, &info));
  List accounts(env, info.account_count);
  for (uint32_t i = 0; i < info.account_count; ++i) {
    Local local(env);
    auto value = output<citizensdk_wallet_state_account_info_t>();
    uint64_t addressSize = 0, nameSize = 0;
    require(env, citizensdk_result_get_wallet_state_account(
                     result, i, &value, nullptr, 0, &addressSize, nullptr, 0,
                     &nameSize));
    if (addressSize > 128 || nameSize > 120) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core账户文本超界");
      throw JavaFailure{};
    }
    std::vector<uint8_t> address(static_cast<size_t>(addressSize)),
        name(static_cast<size_t>(nameSize));
    require(env, citizensdk_result_get_wallet_state_account(
                     result, i, &value, address.data(), addressSize,
                     &addressSize, name.data(), nameSize, &nameSize));
    accounts.push(model(
        env, "CitizenWalletStateAccount",
        "(Lorg/citizen/sdk/CitizenWalletSignMode;JLjava/lang/Long;[BLjava/lang/"
        "String;Ljava/lang/String;Ljava/lang/String;Z)V",
        enumeration(env, "CitizenWalletSignMode", value.sign_mode),
        static_cast<jlong>(value.wallet_index),
        value.has_account_index ? number(env, value.account_index) : nullptr,
        bytes(env, value.account_id.bytes, 32), text(env, address),
        text(env, name), decimal(env, value.created_at_millis),
        static_cast<jboolean>(value.is_default)));
  }
  uint32_t initialization = 0, count = 0, selected = 0;
  uint8_t pending = 0, present = 0;
  require(env, citizensdk_wallet_state_get_initialization(
                   result, &initialization, &pending));
  require(env, citizensdk_wallet_state_get_active_wallet(result, &present,
                                                         &selected));
  require(env, citizensdk_wallet_state_get_diagnostic_count(result, &count));
  List diagnostics(env, count);
  for (uint32_t i = 0; i < count; ++i) {
    Local local(env);
    auto value = output<citizensdk_wallet_diagnostic_info_v1_t>();
    require(env, citizensdk_wallet_state_get_diagnostic_at(result, i, &value));
    auto name = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_wallet_state_copy_diagnostic_text(result, i, 1, b,
                                                              n, r);
        },
        120);
    std::vector<uint8_t> address;
    if (value.has_cc58_address)
      address = copy(
          env,
          [&](auto b, auto n, auto r) {
            return citizensdk_wallet_state_copy_diagnostic_text(result, i, 2, b,
                                                                n, r);
          },
          128);
    jobject cleanup = nullptr;
    if (value.cleanup_account_count || value.delete_wallet_wide_key) {
      List identities(env, value.cleanup_account_count);
      for (uint32_t j = 0; j < value.cleanup_account_count; ++j) {
        Local item(env);
        citizensdk_account_id_t id{};
        require(env, citizensdk_wallet_state_get_diagnostic_cleanup_account(
                         result, i, j, &id));
        identities.push(bytes(env, id.bytes, 32));
      }
      cleanup = model(env, "CitizenWalletCleanupTargets",
                      "(Ljava/util/List;Z)V", identities.value,
                      static_cast<jboolean>(value.delete_wallet_wide_key));
    }
    diagnostics.push(model(
        env, "CitizenWalletDiagnostic",
        "(JLjava/lang/String;[BLjava/lang/String;ILorg/citizen/sdk/"
        "CitizenWalletSignMode;Lorg/citizen/sdk/CitizenWalletCleanupTargets;)V",
        static_cast<jlong>(value.wallet_index), text(env, name),
        bytes(env, value.account_id.bytes, 32),
        value.has_cc58_address ? text(env, address) : nullptr,
        static_cast<jint>(value.diagnostic_reason),
        value.sign_mode
            ? enumeration(env, "CitizenWalletSignMode", value.sign_mode)
            : nullptr,
        cleanup));
  }
  List removed(env, info.removed_account_count);
  for (uint32_t i = 0; i < info.removed_account_count; ++i) {
    Local local(env);
    citizensdk_account_id_t id{};
    require(env, citizensdk_wallet_state_get_removed_account(result, i, &id));
    removed.push(bytes(env, id.bytes, 32));
  }
  return model(env, "CitizenWalletState",
               "(Ljava/lang/String;Lorg/citizen/sdk/CitizenWalletProfile;Ljava/"
               "util/List;IZLjava/lang/Long;Ljava/util/List;Ljava/util/List;)V",
               decimal(env, info.revision), profile(env, result),
               accounts.value, static_cast<jint>(initialization),
               static_cast<jboolean>(pending),
               present ? number(env, selected) : nullptr, diagnostics.value, removed.value);
}
jobject signing(JNIEnv *env, uint64_t result, bool change) {
  uint32_t status = 0, transport = 0;
  uint64_t expires = 0, revision = 0;
  const uint8_t *account = nullptr;
  const uint8_t *hash = nullptr;
  auto normal = output<citizensdk_signing_outcome_info_t>();
  auto next = output<citizensdk_default_account_change_info_t>();
  uint64_t signatureSize = 0, sessionSize = 0, requestSize = 0;
  if (change) {
    require(env, citizensdk_result_get_default_account_change(
                     result, &next, nullptr, 0, &sessionSize, nullptr, 0,
                     &requestSize));
    status = next.status;
    transport = next.transport;
    expires = next.expires_at;
    revision = next.committed_revision;
    account = next.current_default_account_id.bytes;
    hash = next.payload_hash;
  } else {
    require(env, citizensdk_result_get_signing_outcome(
                     result, &normal, nullptr, 0, &signatureSize, nullptr, 0,
                     &sessionSize, nullptr, 0, &requestSize));
    status = normal.status;
    transport = normal.transport;
    expires = normal.expires_at;
    account = normal.account_id.bytes;
    hash = normal.payload_hash;
  }
  if (signatureSize > 5261 || sessionSize > 128 || requestSize > 2331) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core签名文本超界");
    throw JavaFailure{};
  }
  std::vector<uint8_t> signature(static_cast<size_t>(signatureSize)),
      session(static_cast<size_t>(sessionSize)),
      request(static_cast<size_t>(requestSize));
  if (change)
    require(env, citizensdk_result_get_default_account_change(
                     result, &next, session.data(), sessionSize, &sessionSize,
                     request.data(), requestSize, &requestSize));
  else
    require(env, citizensdk_result_get_signing_outcome(
                     result, &normal, signature.data(), signatureSize,
                     &signatureSize, session.data(), sessionSize, &sessionSize,
                     request.data(), requestSize, &requestSize));
  auto id = bytes(env, account, 32), digest = bytes(env, hash, 32);
  const char *prefix =
      change ? "CitizenDefaultAccountChangeOutcome$" : "CitizenSigningOutcome$";
  if (status == CITIZENSDK_SIGNING_COMPLETED) {
    if (change)
      return model(env, (std::string(prefix) + "Completed").c_str(),
                   "([B[BLjava/lang/String;)V", id, digest,
                   decimal(env, revision));
    return model(env, (std::string(prefix) + "Completed").c_str(),
                 "([B[BLorg/citizen/sdk/CitizenSignature;)V", id, digest,
                 model(env, "CitizenSignature", "([B)V",
                       bytes(env, signature.data(), signature.size())));
  }
  return model(env, (std::string(prefix) + "ExternalPending").c_str(),
               "([B[BLorg/citizen/sdk/CitizenExternalSignerTransport;Ljava/"
               "lang/String;Ljava/lang/String;Ljava/lang/String;)V",
               id, digest,
               enumeration(env, "CitizenExternalSignerTransport", transport),
               decimal(env, expires), text(env, session), text(env, request));
}
jobject history(JNIEnv *env, uint64_t result) {
  auto page = output<citizensdk_transaction_history_page_info_t>();
  require(env, citizensdk_result_get_transaction_history_page(result, &page));
  List records(env, page.record_count);
  for (uint32_t i = 0; i < page.record_count; ++i) {
    Local local(env);
    auto item = output<citizensdk_transaction_history_record_info_t>();
    auto reason = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_result_get_transaction_history_record(
              result, i, &item, b, n, r);
        },
        4096);
    records.push(model(
        env, "CitizenTransactionHistoryRecord",
        "([B[B[B[BLorg/citizen/sdk/CitizenTransactionHistoryStatus;Lorg/"
        "citizen/sdk/CitizenBlockRef;Lorg/citizen/sdk/CitizenExecution;[BLjava/"
        "lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        bytes(env, item.execution_id.bytes, 16),
        bytes(env, item.source_account_id.bytes, 32),
        bytes(env, item.call_data_hash, 32),
        bytes(env, item.transaction_hash, 32),
        enumeration(env, "CitizenTransactionHistoryStatus", item.status),
        item.has_block ? block(env, item.block) : nullptr,
        item.has_execution ? execution(env, item.execution) : nullptr,
        item.has_replacement_hash ? bytes(env, item.replacement_hash, 32)
                                  : nullptr,
        decimal(env, item.created_at_millis),
        decimal(env, item.updated_at_millis),
        reason.empty() ? nullptr : text(env, reason)));
  }
  return model(env, "CitizenTransactionHistoryPage",
               "(Ljava/lang/String;Ljava/util/List;[B)V",
               decimal(env, page.revision), records.value,
               page.has_next_before_execution_id
                   ? bytes(env, page.next_before_execution_id.bytes, 16)
                   : nullptr);
}
jobject transaction(JNIEnv *env, uint64_t result) {
  auto value = output<citizensdk_transaction_execution_info_t>();
  uint64_t sessionSize = 0, requestSize = 0, reasonSize = 0;
  require(env, citizensdk_result_get_transaction_execution(
                   result, &value, nullptr, 0, &sessionSize, nullptr, 0,
                   &requestSize, nullptr, 0, &reasonSize));
  if (sessionSize > 128 || requestSize > 2331 || reasonSize > 4096) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core交易文本超界");
    throw JavaFailure{};
  }
  std::vector<uint8_t> session(static_cast<size_t>(sessionSize)),
      request(static_cast<size_t>(requestSize)),
      reason(static_cast<size_t>(reasonSize));
  require(env, citizensdk_result_get_transaction_execution(
                   result, &value, session.data(), sessionSize, &sessionSize,
                   request.data(), requestSize, &requestSize, reason.data(),
                   reasonSize, &reasonSize));
  auto id = hex(env, value.execution_id, 16);
  auto source = bytes(env, value.source_account_id.bytes, 32);
  auto hash = bytes(env, value.call_data_hash, 32);
  if (value.status == CITIZENSDK_TRANSACTION_EXECUTION_EXTERNAL_PENDING)
    return model(
        env, "CitizenTransactionExecution$ExternalSigningPending",
        "(Ljava/lang/String;[B[BLjava/lang/String;Ljava/lang/String;)V", id,
        source, hash, decimal(env, value.expires_at), text(env, request));
  jobject conclusion = nullptr;
  if (value.status != CITIZENSDK_TRANSACTION_EXECUTION_POOL_REJECTED) {
    auto info = output<citizensdk_execution_info_t>();
    info.status =
        value.status == CITIZENSDK_TRANSACTION_EXECUTION_FINALIZED_SUCCESS
            ? CITIZENSDK_EXECUTION_SUCCESS
            : CITIZENSDK_EXECUTION_FAILED;
    info.reason_or_dispatch_variant = value.dispatch_variant;
    info.has_block = value.has_block;
    info.block = value.block;
    info.has_extrinsic_index = value.has_extrinsic_index;
    info.extrinsic_index = value.extrinsic_index;
    info.has_module = static_cast<uint8_t>(value.has_module_failure);
    info.pallet_index = value.pallet_index;
    info.error_index = value.error_index;
    conclusion = execution(env, info);
  }
  return model(
      env, "CitizenTransactionExecution$Completed",
      "(Ljava/lang/String;[B[B[BLorg/citizen/sdk/"
      "CitizenTransactionResolution;Lorg/citizen/sdk/CitizenExecution;Ljava/"
      "lang/String;[B)V",
      id, source, hash, bytes(env, value.transaction_hash, 32),
      enumeration(env, "CitizenTransactionResolution", value.status - 1),
      conclusion, reason.empty() ? nullptr : text(env, reason),
      value.has_replacement_hash ? bytes(env, value.replacement_hash, 32)
                                 : nullptr);
}
void failure(JNIEnv *env, uint64_t result, int32_t code) {
  auto message = copy(
      env,
      [&](auto b, auto n, auto r) {
        return citizensdk_result_copy_error_message(result, b, n, r);
      },
      65536);
  citizensdk_failure_stage_t stage = 0;
  require(env, citizensdk_result_get_failure_stage(result, &stage));
  auto exception = model(
      env, "CitizenSdkException",
      "(Lorg/citizen/sdk/CitizenSdkErrorCode;Ljava/lang/String;Ljava/lang/"
      "Throwable;Lorg/citizen/sdk/CitizenSdkFailureStage;Ljava/lang/"
      "String;Ljava/lang/String;Ljava/lang/Long;)V",
      enumeration(env, "CitizenSdkErrorCode", static_cast<uint32_t>(code), 0),
      text(env, message), nullptr,
      enumeration(env, "CitizenSdkFailureStage", stage), nullptr, nullptr,
      nullptr);
  env->Throw(static_cast<jthrowable>(exception));
  throw JavaFailure{};
}
jobject result_value(JNIEnv *env, Host *bridge,
                     uint64_t result) {
  auto info = output<citizensdk_result_info_t>();
  require(env, citizensdk_result_get_info(result, &info));
  if (info.error_code != CITIZENSDK_OK)
    failure(env, result, info.error_code);
  switch (info.kind) {
  case CITIZENSDK_RESULT_EMPTY: {
    auto clazz = type(env, "kotlin/Unit");
    auto field = env->GetStaticFieldID(clazz, "INSTANCE", "Lkotlin/Unit;");
    checked(env);
    auto value = env->GetStaticObjectField(clazz, field);
    env->DeleteLocalRef(clazz);
    checked(env);
    return value;
  }
  case CITIZENSDK_RESULT_BLOCK_REF: {
    auto value = output<citizensdk_block_ref_t>();
    require(env, citizensdk_result_get_block_ref(result, &value));
    return block(env, value);
  }
  case CITIZENSDK_RESULT_STORAGE_VALUE: {
    uint8_t present = 0;
    auto value = copy(env, [&](auto b, auto n, auto r) {
      return citizensdk_result_copy_storage(result, &present, b, n, r);
    });
    return present ? bytes(env, value.data(), value.size()) : nullptr;
  }
  case CITIZENSDK_RESULT_STORAGE_BATCH: {
    uint32_t count = 0;
    require(env, citizensdk_result_get_storage_batch_count(result, &count));
    List values(env, count);
    for (uint32_t i = 0; i < count; ++i) {
      Local local(env);
      uint8_t present = 0;
      auto value = copy(env, [&](auto b, auto n, auto r) {
        return citizensdk_result_copy_storage_batch_item(result, i, &present, b,
                                                         n, r);
      });
      values.push(present ? bytes(env, value.data(), value.size()) : nullptr);
    }
    return values.value;
  }
  case CITIZENSDK_RESULT_RUNTIME_CONTEXT: {
    auto value = output<citizensdk_runtime_context_info_t>();
    auto metadata = copy(env, [&](auto b, auto n, auto r) {
      return citizensdk_result_get_runtime_context(result, &value, b, n, r);
    });
    return model(env, "CitizenRuntimeContext",
                 "(Lorg/citizen/sdk/CitizenBlockRef;JJ[B)V",
                 block(env, value.block),
                 static_cast<jlong>(value.spec_version),
                 static_cast<jlong>(value.transaction_version),
                 bytes(env, metadata.data(), metadata.size()));
  }
  case CITIZENSDK_RESULT_EXPORTED_STATE: {
    auto value = output<citizensdk_exported_state_info_t>();
    auto database = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_result_get_exported_state(result, &value, b, n, r);
        },
        256U * 1024U);
    return model(
        env, "CitizenChainState", "(JLorg/citizen/sdk/CitizenBlockRef;[B)V",
        static_cast<jlong>(value.format_version), block(env, value.finalized),
        bytes(env, database.data(), database.size()));
  }
  case CITIZENSDK_RESULT_ACCOUNT_BALANCE: {
    auto value = output<citizensdk_account_balance_info_t>();
    require(env, citizensdk_result_get_account_balance(result, &value));
    return balance(env, value);
  }
  case CITIZENSDK_RESULT_ACCOUNT_NONCE: {
    auto value = output<citizensdk_account_nonce_info_t>();
    require(env, citizensdk_result_get_account_nonce(result, &value));
    return model(env, "CitizenAccountNonce",
                 "(Lorg/citizen/sdk/CitizenBlockRef;[BLjava/lang/String;)V",
                 block(env, value.best_block),
                 bytes(env, value.account_id.bytes, 32),
                 decimal(env, value.nonce));
  }
  case CITIZENSDK_RESULT_FEE_SNAPSHOT: {
    auto value = output<citizensdk_fee_snapshot_info_t>();
    require(env, citizensdk_result_get_fee_snapshot(result, &value));
    return model(env, "CitizenFeeSnapshot",
                 "(Lorg/citizen/sdk/CitizenBlockRef;JLorg/citizen/sdk/"
                 "CitizenU128;Lorg/citizen/sdk/CitizenU128;Lorg/citizen/sdk/CitizenU128;)V",
                 block(env, value.best_block),
                 static_cast<jlong>(value.fee_rate_parts),
                 amount(env, value.minimum_fee_fen),
                 amount(env, value.existential_deposit_fen),
                 amount(env, value.FLAT_FEE));
  }
  case CITIZENSDK_RESULT_WALLET_PROFILE:
    return profile(env, result);
  case CITIZENSDK_RESULT_WALLET_ACCOUNTS: {
    uint32_t count = 0;
    require(env, citizensdk_result_get_wallet_account_count(result, &count));
    List accounts(env, count);
    for (uint32_t i = 0; i < count; ++i) {
      Local local(env);
      auto value = output<citizensdk_wallet_account_info_t>();
      uint64_t addressSize = 0, nameSize = 0;
      require(env, citizensdk_result_get_wallet_account(
                       result, i, &value, nullptr, 0, &addressSize, nullptr, 0,
                       &nameSize));
      if (addressSize > 128 || nameSize > 120) {
        throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core账户文本超界");
        throw JavaFailure{};
      }
      std::vector<uint8_t> address(static_cast<size_t>(addressSize)),
          name(static_cast<size_t>(nameSize));
      require(env, citizensdk_result_get_wallet_account(
                       result, i, &value, address.data(), addressSize,
                       &addressSize, name.data(), nameSize, &nameSize));
      accounts.push(
          model(env, "CitizenWalletAccount",
                "(J[BLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
                static_cast<jlong>(value.index),
                bytes(env, value.account_id.bytes, 32), text(env, address),
                name.empty() ? nullptr : text(env, name),
                decimal(env, value.created_at_millis),
                static_cast<jboolean>(value.is_active)));
    }
    return accounts.value;
  }
  case CITIZENSDK_RESULT_SIGNATURE: {
    uint64_t required = 0;
    require(env, citizensdk_result_get_signature_bytes(result, nullptr, 0, &required));
    if (required != 64 && required != 5261) { throw std::runtime_error("invalid signature envelope"); }
    std::vector<uint8_t> value(required);
    require(env, citizensdk_result_get_signature_bytes(result, value.data(), value.size(), &required));
    return model(env, "CitizenSignature", "([B)V",
                 bytes(env, value.data(), value.size()));
  }
  case CITIZENSDK_RESULT_PREPARED_WALLET: {
    auto value = output<citizensdk_prepared_wallet_info_t>();
    require(env, citizensdk_result_get_prepared_wallet(result, &value));
    bridge->remember_prepared(value.prepared_wallet, value.prepared_wallet);
    return number(env, value.prepared_wallet);
  }
  case CITIZENSDK_RESULT_TRANSACTION_HISTORY_PAGE:
    return history(env, result);
  case CITIZENSDK_RESULT_ACCOUNT_BALANCES: {
    uint32_t count = 0;
    require(env, citizensdk_result_get_account_balance_count(result, &count));
    List values(env, count);
    for (uint32_t i = 0; i < count; ++i) {
      Local local(env);
      auto value = output<citizensdk_account_balance_info_t>();
      require(env, citizensdk_result_get_account_balance_at(result, i, &value));
      values.push(balance(env, value));
    }
    return values.value;
  }
  case CITIZENSDK_RESULT_QR_REVIEW:
  case CITIZENSDK_RESULT_QR_SIGNED:
    return text(env, copy(
                         env,
                         [&](auto b, auto n, auto r) {
                           return citizensdk_result_copy_qr(result, b, n, r);
                         },
                         65536));
  case CITIZENSDK_RESULT_WALLET_STATE:
    return wallet(env, result);
  case CITIZENSDK_RESULT_SIGNING_OUTCOME:
    return signing(env, result, false);
  case CITIZENSDK_RESULT_DEFAULT_ACCOUNT_CHANGE:
    return signing(env, result, true);
  case CITIZENSDK_RESULT_CHAIN_SYNC_STATUS: {
    auto value = output<citizensdk_chain_sync_status_info_t>();
    require(env, citizensdk_result_get_sync_status(result, &value));
    return model(env, "CitizenChainSyncStatus",
                 "(Ljava/lang/String;ZZLorg/citizen/sdk/CitizenBlockRef;Lorg/"
                 "citizen/sdk/CitizenBlockRef;)V",
                 decimal(env, value.peer_count),
                 static_cast<jboolean>(value.is_syncing),
                 static_cast<jboolean>(value.is_usable), block(env, value.best),
                 block(env, value.finalized));
  }
  case CITIZENSDK_RESULT_BLOCK_HEADER: {
    auto value = output<citizensdk_block_header_info_t>();
    auto digest = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_result_get_block_header(result, &value, b, n, r);
        },
        1024U * 1024U);
    return model(env, "CitizenBlockHeader",
                 "(Lorg/citizen/sdk/CitizenBlockRef;[B[B[B[B)V",
                 block(env, value.block), bytes(env, value.parent_hash, 32),
                 bytes(env, value.state_root, 32),
                 bytes(env, value.extrinsics_root, 32),
                 bytes(env, digest.data(), digest.size()));
  }
  case CITIZENSDK_RESULT_BLOCK_BODY: {
    auto value = output<citizensdk_block_body_info_t>();
    require(env, citizensdk_result_get_block_body_info(result, &value));
    List extrinsics(env, value.extrinsic_count);
    for (uint32_t i = 0; i < value.extrinsic_count; ++i) {
      Local local(env);
      auto item = copy(env, [&](auto b, auto n, auto r) {
        return citizensdk_result_copy_block_body_extrinsic(result, i, b, n, r);
      });
      extrinsics.push(bytes(env, item.data(), item.size()));
    }
    return model(env, "CitizenBlockBody",
                 "(Lorg/citizen/sdk/CitizenBlockRef;Ljava/util/List;)V",
                 block(env, value.block), extrinsics.value);
  }
  case CITIZENSDK_RESULT_PREPARED_TRANSACTION: {
    auto value = output<citizensdk_prepared_transaction_info_t>();
    require(env, citizensdk_result_get_prepared_transaction(result, &value));
    return model(env, "CitizenPreparedTransaction",
                 "(Ljava/lang/String;[B[BLorg/citizen/sdk/"
                 "CitizenBlockRef;JJLjava/lang/String;J)V",
                 hex(env, value.preparation_id, 16),
                 bytes(env, value.source_account_id.bytes, 32),
                 bytes(env, value.call_data_hash, 32),
                 block(env, value.best_block),
                 static_cast<jlong>(value.runtime_spec_number),
                 static_cast<jlong>(value.transaction_format_number),
                 decimal(env, value.nonce),
                 static_cast<jlong>(value.prepared_transaction));
  }
  case CITIZENSDK_RESULT_TRANSACTION_EXECUTION:
    return transaction(env, result);
  default:
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core结果类型不匹配");
    throw JavaFailure{};
  }
}
} // namespace
jobject read_result(JNIEnv *env, Host *bridge,
                    uint64_t result) {
  try {
    return result_value(env, bridge, result);
  } catch (const JavaFailure &) {
    return nullptr;
  } catch (...) {
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL, "Core结果构造失败");
    return nullptr;
  }
}

jobject read_capabilities(JNIEnv *env, uint64_t handle) {
  try {
    auto value = output<citizensdk_capability_snapshot_t>();
    require(env, citizensdk_get_capabilities(handle, &value));
    if (value.count != CITIZENSDK_CAPABILITY_COUNT) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core能力数量不匹配");
      throw JavaFailure{};
    }
    List statuses(env, value.count);
    for (uint32_t i = 0; i < value.count; ++i) {
      Local local(env);
      const auto &item = value.statuses[i];
      statuses.push(
          model(env, "CitizenCapabilityStatus",
                "(Lorg/citizen/sdk/CitizenCapabilityName;Lorg/citizen/sdk/"
                "CitizenCapabilityReason;ZZZZ)V",
                enumeration(env, "CitizenCapabilityName", item.name),
                enumeration(env, "CitizenCapabilityReason", item.reason, 0),
                static_cast<jboolean>(item.supported),
                static_cast<jboolean>(item.available),
                static_cast<jboolean>(item.enabled),
                static_cast<jboolean>(item.ready)));
    }
    return model(env, "CitizenSdkCapabilities",
                 "(Ljava/lang/String;Ljava/util/List;)V",
                 decimal(env, value.revision), statuses.value);
  } catch (const JavaFailure &) {
    return nullptr;
  } catch (...) {
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL, "Core能力构造失败");
    return nullptr;
  }
}
} // namespace citizen::sdk::jni

// 实现Android JNI到Core的调用、参数转换及受控资源交付。 / Implement calls from Android JNI to Core, argument conversion, and controlled resource delivery.

#include <algorithm>
#include <array>
#include <cstring>
#include <limits>
#include <memory>
#include <mutex>
#include <new>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

// Android 专用内部 Core 入口；Context 仅用于系统证书验证器初始化，不进入公开 C / Android dedicated internal Core entrance; Context is only used for system certificate verifier initialization, and does not enter public C
// ABI。
extern "C" int32_t citizensdk_android_init_tls(void *env, void *context);

namespace citizen::sdk::jni {
namespace {

constexpr jsize kMaxWalletSecretBytes = 1024;
constexpr jsize kMaxWalletAccountIndices = 1989;
// 热派生范围独立于批次和冷账户容量，按实际输入增长集合。 / The hot derivation range is independent of the batch and cold account capacity, and the growth set is set according to the actual input.
constexpr uint32_t kMaxWalletAccountIndex = 19890604;
constexpr uint32_t kMaxWalletAccounts = kMaxWalletAccountIndex + 1;
constexpr uint32_t kMaxColdAccounts = 1990;
constexpr uint32_t kMaxCatalogAccounts = kMaxWalletAccounts + kMaxColdAccounts;
constexpr size_t kMaxQrTextBytes = 2U * 1024U * 1024U;
constexpr size_t kMaxQrProjectionBytes = 3U * kMaxQrTextBytes;
constexpr size_t kMaxQrReviewBytes = kMaxQrTextBytes;
constexpr size_t kMaxQrImageBytes = 16U * 1024U * 1024U;
std::mutex g_bridges_mutex;
std::unordered_map<intptr_t, std::shared_ptr<Host>> g_bridges;

// 私有显示 context 不进入公开头或普通结果编码；只在 Core / Private display context does not enter the open header or ordinary result coding; only in Core
// 全生命周期请求结束后释放。 / Release after the full lifecycle request is completed.
struct PrivateKeyViewContext {
  JavaVM *vm;
  jobject owner;
  jmethodID display;
  jmethodID settled;
  jmethodID authorizing;
};

class PrivateKeyViewEnv final {
public:
  explicit PrivateKeyViewEnv(JavaVM *vm) : vm_(vm) {
    const jint code =
        vm_->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6);
    if (code == JNI_EDETACHED)
      attached_ = vm_->AttachCurrentThread(&env, nullptr) == JNI_OK;
    else if (code != JNI_OK)
      env = nullptr;
  }
  ~PrivateKeyViewEnv() {
    if (attached_)
      vm_->DetachCurrentThread();
  }
  JNIEnv *env = nullptr;

private:
  JavaVM *vm_;
  bool attached_ = false;
};

int32_t private_key_display(void *raw, uint64_t view_id,
                            citizensdk_bytes_view_t bytes) {
  auto *context = static_cast<PrivateKeyViewContext *>(raw);
  if (bytes.len != 32 || bytes.data == nullptr)
    return CITIZENSDK_ERROR_INTEGRITY;
  PrivateKeyViewEnv scope(context->vm);
  if (scope.env == nullptr)
    return CITIZENSDK_ERROR_UNAVAILABLE;
  // direct buffer 仅在同步调用期间借用 Rust 内存；JVM 立即转入 SDK / Direct buffer only borrows Rust memory during synchronous calls; JVM is immediately transferred to SDK
  // 自有可擦字符数组。 / It has its own array of erasable characters.
  auto buffer =
      scope.env->NewDirectByteBuffer(const_cast<uint8_t *>(bytes.data), 32);
  if (buffer == nullptr) {
    scope.env->ExceptionClear();
    return CITIZENSDK_ERROR_INTERNAL;
  }
  const jint code = scope.env->CallIntMethod(
      context->owner, context->display, static_cast<jlong>(view_id), buffer);
  scope.env->DeleteLocalRef(buffer);
  if (scope.env->ExceptionCheck()) {
    scope.env->ExceptionClear();
    return CITIZENSDK_ERROR_INTERNAL;
  }
  return code;
}

void private_key_settled(void *raw, uint64_t view_id, int32_t code) {
  auto *context = static_cast<PrivateKeyViewContext *>(raw);
  PrivateKeyViewEnv scope(context->vm);
  if (scope.env == nullptr)
    return;
  scope.env->CallVoidMethod(context->owner, context->settled,
                            static_cast<jlong>(view_id), code);
  if (scope.env->ExceptionCheck())
    scope.env->ExceptionClear();
}

int32_t private_key_authorizing(void *raw, uint64_t view_id,
                                uint64_t operation_id) {
  auto *context = static_cast<PrivateKeyViewContext *>(raw);
  PrivateKeyViewEnv scope(context->vm);
  if (scope.env == nullptr)
    return CITIZENSDK_ERROR_UNAVAILABLE;
  const jint code = scope.env->CallIntMethod(
      context->owner, context->authorizing, static_cast<jlong>(view_id),
      static_cast<jlong>(operation_id));
  if (scope.env->ExceptionCheck()) {
    scope.env->ExceptionClear();
    return CITIZENSDK_ERROR_INTERNAL;
  }
  return code;
}

std::shared_ptr<Host> bridge_from(JNIEnv *env, jlong raw) {
  const intptr_t key = static_cast<intptr_t>(raw);
  std::lock_guard<std::mutex> lock(g_bridges_mutex);
  const auto found = g_bridges.find(key);
  if (key == 0 || found == g_bridges.end()) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "CitizenSDK native session is closed");
    return {};
  }
  return found->second;
}


void secure_zero(std::vector<uint8_t> *bytes) {
  volatile uint8_t *cursor = bytes->data();
  for (size_t index = 0; index < bytes->size(); ++index)
    cursor[index] = 0;
  bytes->clear();
}

/** 持有 JNI 秘密数据副本，并在每条成功或错误返回路径上清除它。 / Owns a JNI secret copy and clears it on every success/error return path. */
class SensitiveBytes final {
public:
  SensitiveBytes() = default;
  ~SensitiveBytes() { secure_zero(&value_); }
  SensitiveBytes(const SensitiveBytes &) = delete;
  SensitiveBytes &operator=(const SensitiveBytes &) = delete;

  std::vector<uint8_t> *out() { return &value_; }
  const std::vector<uint8_t> &value() const { return value_; }

private:
  std::vector<uint8_t> value_;
};

bool take_wallet_secret(JNIEnv *env, jbyteArray source,
                        std::vector<uint8_t> *out) {
  if (source == nullptr) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet secret must not be null");
    return false;
  }
  const jsize length = env->GetArrayLength(source);
  if (env->ExceptionCheck())
    return false;
  if (length < 0 || length > kMaxWalletSecretBytes) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet secret exceeds 1024 UTF-8 bytes");
    return false;
  }
  out->resize(static_cast<size_t>(length));
  if (length != 0) {
    env->GetByteArrayRegion(source, 0, length,
                            reinterpret_cast<jbyte *>(out->data()));
  }
  return !env->ExceptionCheck();
}

template <typename Info> Info info_value() {
  Info value{};
  value.struct_size = sizeof(Info);
  value.abi_version = CITIZENSDK_ABI_VERSION;
  return value;
}

// 名称从同一Core结果有界复制，不能拿账户0标签替代钱包名称。 / The name is copied from the same Core result with a boundary, and the account 0 tag cannot replace the wallet name.

template <typename Call>
jlong begin_request(JNIEnv *env,
                    const std::shared_ptr<Host> &bridge,
                    Call call) {
  citizensdk_request_id_t request = 0;
  const int32_t code = call(bridge->handle(), &request);
  if (code != kOk || request == 0 ||
      request > static_cast<uint64_t>(std::numeric_limits<jlong>::max())) {
    if (code == kOk && request != 0) {
      // 核心接受了这项工作，但它的身份不能跨越Java 边界。 取消那个确切的请求，而不是创建一个孤儿。
      // The Core accepted the work but its identity cannot cross the Java
      // boundary. Cancel that exact request instead of creating an orphan.
      citizensdk_cancel_request(bridge->handle(), request);
    }
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTERNAL : code,
              "CitizenSDK request was rejected");
    return 0;
  }
  return static_cast<jlong>(request);
}

bool account(JNIEnv *env, jbyteArray source, citizensdk_account_id_t *out) {
  std::vector<uint8_t> bytes;
  if (!take_bytes(env, source, &bytes) || bytes.size() != 32) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenChain AccountId must contain 32 bytes");
    return false;
  }
  std::memcpy(out->bytes, bytes.data(), 32);
  return true;
}

bool block_ref(JNIEnv *env, jbyteArray hash, jlong number, jint finality,
               citizensdk_block_ref_t *out) {
  std::vector<uint8_t> bytes;
  if (!take_bytes(env, hash, &bytes) || bytes.size() != 32 ||
      (finality != CITIZENSDK_FINALITY_BEST &&
       finality != CITIZENSDK_FINALITY_FINALIZED)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenChain block reference is invalid");
    return false;
  }
  *out = info_value<citizensdk_block_ref_t>();
  std::memcpy(out->hash, bytes.data(), 32);
  out->number = static_cast<uint64_t>(number);
  out->finality = static_cast<uint32_t>(finality);
  return true;
}

bool accounts(JNIEnv *env, jbyteArray source, jint count,
              std::vector<citizensdk_account_id_t> *out,
              bool allow_empty = false, jint maximum = 1990) {
  std::vector<uint8_t> bytes;
  if (count < 0 || (!allow_empty && count == 0) || count > maximum ||
      !take_bytes(env, source, &bytes) ||
      bytes.size() != static_cast<size_t>(count) * 32) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenChain account array is invalid");
    return false;
  }
  out->resize(static_cast<size_t>(count));
  if (!bytes.empty())
    std::memcpy(out->data(), bytes.data(), bytes.size());
  return true;
}

// JNI方法---------------------------------------------------------------- / JNI methods ----------------------------------------------------------------


bool take_ascii(JNIEnv *env,jstring input,std::vector<uint8_t>*out,size_t limit) {
  if(!input)return false;
  const char *text=env->GetStringUTFChars(input,nullptr);
  if(!text)return false;
  const auto length=std::strlen(text);
  bool valid=length<=limit;
  if(valid)for(size_t i=0;i<length;++i)if(static_cast<unsigned char>(text[i])>=128){valid=false;break;}
  if(valid)out->assign(text,text+length);
  env->ReleaseStringUTFChars(input,text);
  return valid;
}
citizensdk_bytes_view_t network_view(const std::vector<uint8_t>&bytes) {
  return {bytes.empty()?nullptr:bytes.data(),static_cast<uint64_t>(bytes.size())};
}
template<class Copy> jbyteArray network_output(JNIEnv *env,Copy copy) {
  uint64_t length=0;auto code=copy(nullptr,0,&length);
  if(code!=CITIZENSDK_OK || length>16*1024*1024){throw_sdk(env,code?code:CITIZENSDK_ERROR_INTEGRITY,"SDK网络结果无效");return nullptr;}
  std::vector<uint8_t> bytes(static_cast<size_t>(length));
  code=copy(bytes.data(),length,&length);
  if(code!=CITIZENSDK_OK){throw_sdk(env,code,"SDK网络结果复制失败");return nullptr;}
  auto output=env->NewByteArray(static_cast<jsize>(length));
  if(output&&length)env->SetByteArrayRegion(output,0,static_cast<jsize>(length),reinterpret_cast<const jbyte*>(bytes.data()));
  return output;
}
jbyteArray native_network_info(JNIEnv*env,jobject,jstring country,jbyteArray data,jint modules) {
  std::vector<uint8_t> c,b;if(!take_ascii(env,country,&c,2)||!take_bytes(env,data,&b)){throw_sdk(env,CITIZENSDK_ERROR_INVALID_ARGUMENT,"国家输入无效");return nullptr;}
  return network_output(env,[&](uint8_t*out,uint64_t cap,uint64_t*n){return citizensdk_validate_network(network_view(c),network_view(b),static_cast<uint32_t>(modules),out,cap,n);});
}
jlong native_storage_open(JNIEnv*env,jobject,jstring country,jbyteArray data,jbyteArray root,jboolean isolated,jint modules) {
  std::vector<uint8_t> c,b,r;if(!take_ascii(env,country,&c,2)||!take_bytes(env,data,&b)||!take_bytes(env,root,&r)){throw_sdk(env,CITIZENSDK_ERROR_INVALID_ARGUMENT,"空间输入无效");return 0;}
  uint64_t handle=0;auto code=citizensdk_storage_open(network_view(c),network_view(b),network_view(r),isolated?1:0,static_cast<uint32_t>(modules),&handle);
  if(code!=CITIZENSDK_OK){
    uint64_t required=0;
    if(citizensdk_last_error_copy(nullptr,0,&required)==CITIZENSDK_OK && required>0 && required<4096){
      std::vector<uint8_t> message(static_cast<size_t>(required)+1,0);
      if(citizensdk_last_error_copy(message.data(),required,&required)==CITIZENSDK_OK){
        throw_sdk(env,code,reinterpret_cast<const char*>(message.data()));return 0;
      }
    }
    throw_sdk(env,code,"SDK空间认领失败");return 0;
  }return static_cast<jlong>(handle);
}
jbyteArray native_storage_info(JNIEnv*env,jobject,jlong handle) {
  return network_output(env,[&](uint8_t*out,uint64_t cap,uint64_t*n){return citizensdk_storage_info(static_cast<uint64_t>(handle),out,cap,n);});
}
void native_storage_close(JNIEnv*env,jobject,jlong handle) {
  auto code=citizensdk_storage_close(static_cast<uint64_t>(handle));if(code!=CITIZENSDK_OK)throw_sdk(env,code,"SDK空间关闭失败");
}

jlong native_create(JNIEnv *env, jobject, jobject context,
                    jobject host_services, jstring country,
                    jbyteArray network, jstring scope,
                    jint modules) {
  std::vector<uint8_t> country_bytes;
  std::vector<uint8_t> network_bytes;
  std::vector<uint8_t> scope_bytes;
  if (context == nullptr || host_services == nullptr ||
      !take_ascii(env, country, &country_bytes,2) ||
      !take_bytes(env, network, &network_bytes) ||
      !take_ascii(env, scope, &scope_bytes,256)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenSDK assets or host services are invalid");
    return 0;
  }
  // 链实例创建前完成 Android 系统证书验证器初始化；异常统一封闭成固定 SDK / Complete the initialization of the Android system certificate verifier before the chain instance is created; the exception is unifiedly closed into a fixed SDK
  // 错误。 / Wrong.
  if ((static_cast<uint32_t>(modules) & CITIZENSDK_MODULE_CHAIN) != 0) {
    jclass verifier =
        env->FindClass("org/rustls/platformverifier/CertificateVerifier");
    if (verifier == nullptr) {
      if (env->ExceptionCheck())
        env->ExceptionClear();
      throw_sdk(env, CITIZENSDK_ERROR_UNAVAILABLE,
                "Android TLS verifier component is missing");
      return 0;
    }
    env->DeleteLocalRef(verifier);
    if (citizensdk_android_init_tls(env, context) != CITIZENSDK_OK) {
      if (env->ExceptionCheck())
        env->ExceptionClear();
      throw_sdk(env, CITIZENSDK_ERROR_UNAVAILABLE,
                "Android TLS verifier initialization failed");
      return 0;
    }
  }
  JavaVM *vm = nullptr;
  if (env->GetJavaVM(&vm) != JNI_OK)
    return 0;
  auto bridge = std::shared_ptr<Host>(
      new (std::nothrow) Host(vm, env, host_services));
  if (!bridge) {
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL,
              "CitizenSDK JNI allocation failed");
    return 0;
  }
  if (!bridge->create(env, country_bytes, network_bytes, scope_bytes,
                      static_cast<uint32_t>(modules))) {
    return 0;
  }
  {
    std::lock_guard<std::mutex> lock(g_bridges_mutex);
    g_bridges.emplace(reinterpret_cast<intptr_t>(bridge.get()), bridge);
  }
  return static_cast<jlong>(reinterpret_cast<intptr_t>(bridge.get()));
}

void native_bind(JNIEnv *env, jclass, jlong raw, jobject owner) {
  if (auto bridge = bridge_from(env, raw))
    bridge->bind(env, owner);
}

jint native_lifecycle(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  citizensdk_lifecycle_t lifecycle = 0;
  const int32_t code = citizensdk_get_lifecycle(bridge->handle(), &lifecycle);
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK lifecycle query failed");
    return 0;
  }
  return static_cast<jint>(lifecycle);
}

jobject native_capabilities(JNIEnv *env, jclass, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge ? read_capabilities(env, bridge->handle()) : nullptr;
}
jobjectArray native_estimate_fee(JNIEnv *env, jclass, jlong raw, jlong result,
                               jlong low, jlong high) {
  auto bridge = bridge_from(env, raw);
  if (!bridge) return nullptr;
  try {
    const citizensdk_u128_t input{static_cast<uint64_t>(low), static_cast<uint64_t>(high)};
    citizensdk_u128_t fee{}, minimum{};
    require(env, citizensdk_result_estimate_fee(static_cast<uint64_t>(result), input, &fee, &minimum));
    auto clazz = type(env, "org/citizen/sdk/CitizenU128");
    auto values = env->NewObjectArray(2, clazz, nullptr);
    checked(env);
    auto fee_value = amount(env, fee), minimum_value = amount(env, minimum);
    env->SetObjectArrayElement(values, 0, fee_value);
    env->SetObjectArrayElement(values, 1, minimum_value);
    env->DeleteLocalRef(fee_value); env->DeleteLocalRef(minimum_value); env->DeleteLocalRef(clazz);
    checked(env);
    return values;
  } catch (const JavaFailure &) { return nullptr; }
  catch (...) { throw_sdk(env, CITIZENSDK_ERROR_INTERNAL, "Core fee estimation failed"); return nullptr; }
}

jobject native_read_result(JNIEnv *env, jclass, jlong raw, jlong result) {
  auto bridge = bridge_from(env, raw);
  return bridge ? read_result(env, bridge.get(), static_cast<uint64_t>(result))
                : nullptr;
}
void native_release_completion(JNIEnv *env, jclass, jlong raw, jlong result,
                               jboolean keep) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const auto code = bridge->release_completion(static_cast<uint64_t>(result),
                                               keep == JNI_TRUE);
  if (code != kOk)
    throw_sdk(env, code, "Core结果归还失败");
}

jlong native_refresh_capabilities(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_refresh_capabilities(handle, out);
               });
}

jlong native_start(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_start(handle, out);
               });
}

jlong native_stop(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_stop(handle, out);
               });
}

jboolean native_cancel(JNIEnv *env, jobject, jlong raw, jlong request_id) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || request_id <= 0)
    return JNI_FALSE;
  const int32_t code = citizensdk_cancel_request(
      bridge->handle(), static_cast<uint64_t>(request_id));
  if (code == kOk)
    return JNI_TRUE;
  if (code == CITIZENSDK_ERROR_NOT_FOUND ||
      code == CITIZENSDK_ERROR_INVALID_STATE)
    return JNI_FALSE;
  throw_sdk(env, code, "CitizenSDK request cannot be cancelled");
  return JNI_FALSE;
}

jlong native_finalized_head(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_finalized_head(handle, out);
               });
}

jlong native_sync_status(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_sync_status(handle, out);
               });
}

jlong native_best_head(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_best_head(handle, out);
               });
}

jlong native_finalized_block_at(JNIEnv *env, jobject, jlong raw, jlong number) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [number](auto handle, auto *out) {
                 return citizensdk_get_finalized_block_at(
                     handle, static_cast<uint64_t>(number), out);
               });
}

jlong native_resolve_finalized_block(JNIEnv *env, jobject, jlong raw,
                                     jbyteArray hash, jlong number) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> bytes;
  if (bridge == nullptr || !take_bytes(env, hash, &bytes) ||
      bytes.size() != 32) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "block hash must contain 32 bytes");
    return 0;
  }
  return begin_request(env, bridge, [&bytes, number](auto handle, auto *out) {
    return citizensdk_resolve_finalized_block(
        handle, bytes.data(), static_cast<uint64_t>(number), out);
  });
}

template <typename Call>
jlong native_block_request(JNIEnv *env, jlong raw, jbyteArray hash,
                           jlong number, jint finality, Call call) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block))
    return 0;
  return begin_request(env, bridge, [&block, &call](auto handle, auto *out) {
    return call(handle, &block, out);
  });
}

jlong native_block_header(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                          jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_block_header_at(
                                    handle, block, out);
                              });
}

jlong native_block_body(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                        jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_block_body_at(handle,
                                                                    block, out);
                              });
}

jlong native_runtime_context(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                             jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_runtime_context_at(
                                    handle, block, out);
                              });
}

jlong native_system_events(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                           jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_system_events_at(
                                    handle, block, out);
                              });
}

jlong native_storage(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                     jlong number, jint finality, jbyteArray key) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      !take_bytes(env, key, &bytes) || bytes.empty() || bytes.size() > 4096) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "storage key is invalid");
    return 0;
  }
  return begin_request(env, bridge, [&block, &bytes](auto handle, auto *out) {
    return citizensdk_get_storage_at(handle, &block, view(bytes), out);
  });
}

jlong native_storage_batch(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                           jlong number, jint finality, jobjectArray keys) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      keys == nullptr)
    return 0;
  const jsize count = env->GetArrayLength(keys);
  if (env->ExceptionCheck() || count <= 0 || count > 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "storage key batch is invalid");
    return 0;
  }
  std::vector<std::vector<uint8_t>> owned(static_cast<size_t>(count));
  size_t total = 0;
  for (jsize index = 0; index < count; ++index) {
    auto item =
        static_cast<jbyteArray>(env->GetObjectArrayElement(keys, index));
    const bool copied =
        item != nullptr &&
        take_bytes(env, item, &owned[static_cast<size_t>(index)]);
    if (item != nullptr)
      env->DeleteLocalRef(item);
    const size_t length = owned[static_cast<size_t>(index)].size();
    if (!copied || length == 0 || length > 4096 ||
        total > 1024U * 1024U - length) {
      if (!env->ExceptionCheck())
        throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                  "storage key batch is invalid");
      return 0;
    }
    total += length;
  }
  std::vector<citizensdk_bytes_view_t> views;
  views.reserve(owned.size());
  for (const auto &item : owned)
    views.push_back(view(item));
  return begin_request(env, bridge, [&block, &views](auto handle, auto *out) {
    return citizensdk_get_storage_batch_at(
        handle, &block, views.data(), static_cast<uint32_t>(views.size()), out);
  });
}

jlong native_storage_keys_paged(JNIEnv *env, jobject, jlong raw,
                                jbyteArray hash, jlong number, jint finality,
                                jbyteArray prefix, jbyteArray start_key,
                                jint limit) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> prefix_bytes;
  std::vector<uint8_t> start_bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      !take_bytes(env, prefix, &prefix_bytes) || prefix_bytes.empty() ||
      prefix_bytes.size() > 4096 || limit <= 0 || limit > 1000 ||
      (start_key != nullptr &&
       (!take_bytes(env, start_key, &start_bytes) || start_bytes.empty() ||
        start_bytes.size() > 4096))) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "storage keys page request is invalid");
    return 0;
  }
  return begin_request(env, bridge,
                       [&block, &prefix_bytes, &start_bytes, start_key,
                        limit](auto handle, auto *out) {
                         return citizensdk_get_storage_keys_paged(
                             handle, &block, view(prefix_bytes),
                             start_key == nullptr ? 0 : 1, view(start_bytes),
                             static_cast<uint32_t>(limit), out);
                       });
}

jlong native_runtime_api(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                         jlong number, jint finality, jbyteArray method,
                         jbyteArray arguments) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> method_bytes;
  std::vector<uint8_t> argument_bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      !take_bytes(env, method, &method_bytes) || method_bytes.empty() ||
      method_bytes.size() > 128 ||
      !take_bytes(env, arguments, &argument_bytes) ||
      argument_bytes.size() > 1024U * 1024U) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "runtime API request is invalid");
    return 0;
  }
  return begin_request(
      env, bridge,
      [&block, &method_bytes, &argument_bytes](auto handle, auto *out) {
        return citizensdk_call_runtime_api(handle, &block, view(method_bytes),
                                           view(argument_bytes), out);
      });
}

jlong native_export_state(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_export_state(handle, out);
               });
}

jlong native_import_state(JNIEnv *env, jobject, jlong raw, jint format_version,
                          jbyteArray hash, jlong number, jint finality,
                          jbyteArray database) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      block.finality != CITIZENSDK_FINALITY_FINALIZED ||
      !take_bytes(env, database, &bytes) || bytes.empty() ||
      bytes.size() > 256U * 1024U) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "chain state is invalid");
    return 0;
  }
  return begin_request(
      env, bridge, [&block, &bytes, format_version](auto handle, auto *out) {
        return citizensdk_import_state(handle, &block,
                                       static_cast<uint32_t>(format_version),
                                       view(bytes), out);
      });
}

jbyteArray native_genesis_hash(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return nullptr;
  std::vector<uint8_t> output(32);
  const int32_t code =
      citizensdk_get_genesis_hash(bridge->handle(), output.data());
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK genesis hash query failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

jlong native_balance(JNIEnv *env, jobject, jlong raw,
                     jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_get_finalized_account_balance(handle, &value, out);
  });
}

jlong native_balances(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes,
                      jint count) {
  auto bridge = bridge_from(env, raw);
  std::vector<citizensdk_account_id_t> values;
  if (bridge == nullptr || !accounts(env, account_bytes, count, &values, true))
    return 0;
  // 空列表也提交 Core，让模块与生命周期校验沿同一入口执行。 / The empty list is also submitted to Core, so that the module and the lifecycle check can be executed along the same entrance.
  return begin_request(env, bridge, [&values](auto handle, auto *out) {
    return citizensdk_get_finalized_account_balances(
        handle, values.data(), static_cast<uint32_t>(values.size()), out);
  });
}

jlong native_nonce(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_get_account_nonce(handle, &value, out);
  });
}

jlong native_fee(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_best_fee_snapshot(handle, out);
               });
}

jlong native_wallet_profile(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_wallet_profile(handle, out);
               });
}

jlong native_wallet_state(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_wallet_state(handle, out);
               });
}

jlong native_inspect_wallets(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr ? 0
                           : begin_request(env, bridge, [&](auto, auto *out) {
                               return bridge->inspect_wallets(out);
                             });
}

void native_release_wallet_inspection(JNIEnv *env, jobject, jlong raw,
                                      jlong token) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const auto code =
      token > 0
          ? bridge->release_wallet_inspection(static_cast<uint64_t>(token))
          : CITIZENSDK_ERROR_INVALID_HANDLE;
  if (code != kOk)
    throw_sdk(env, code, "钱包检查资源释放失败");
}

jlong native_change_diagnostic(JNIEnv *env, jobject, jlong raw, jlong token,
                               jlong index, jint action,
                               jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return 0;
  if (token <= 0 || index < 0 || static_cast<uint64_t>(index) > UINT32_MAX ||
      action < 1 || action > 3 ||
      !bridge->has_wallet_inspection(static_cast<uint64_t>(token))) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "钱包检查引用或目标无效");
    return 0;
  }
  std::vector<uint8_t> name;
  if (action == 2 &&
      (name_bytes == nullptr || env->GetArrayLength(name_bytes) > 120 ||
       !take_bytes(env, name_bytes, &name))) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "钱包名称无效");
    return 0;
  }
  return begin_request(env, bridge, [&](auto handle, auto *out) {
    if (action == 1)
      return citizensdk_repair_hot_wallet(handle, token,
                                          static_cast<uint32_t>(index), out);
    if (action == 2)
      return citizensdk_rename_diagnostic_wallet(
          handle, token, static_cast<uint32_t>(index), view(name), out);
    return citizensdk_delete_diagnostic_wallet(
        handle, token, static_cast<uint32_t>(index), out);
  });
}

jlong native_import_cold_id(JNIEnv *env, jobject, jlong raw,
                            jbyteArray account_bytes, jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> name;
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&value, &name](auto handle, auto *out) {
    return citizensdk_import_cold_account_id(handle, &value, view(name), out);
  });
}

jlong native_import_cold_cc58(JNIEnv *env, jobject, jlong raw,
                              jbyteArray address_bytes, jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> address;
  std::vector<uint8_t> name;
  if (bridge == nullptr || !take_bytes(env, address_bytes, &address) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&address, &name](auto handle, auto *out) {
    return citizensdk_import_cold_account_cc58(handle, view(address),
                                               view(name), out);
  });
}

jlong native_reorder_wallet(JNIEnv *env, jobject, jlong raw, jlong revision,
                            jbyteArray account_bytes, jint count) {
  auto bridge = bridge_from(env, raw);
  std::vector<citizensdk_account_id_t> values;
  if (bridge == nullptr ||
      !accounts(env, account_bytes, count, &values, false, kMaxCatalogAccounts))
    return 0;
  return begin_request(
      env, bridge, [&values, revision](auto handle, auto *out) {
        return citizensdk_reorder_wallet_accounts_without_default_change(
            handle, static_cast<uint64_t>(revision), values.data(),
            static_cast<uint32_t>(values.size()), out);
      });
}

jlong native_select_wallet(JNIEnv *env, jobject, jlong raw, jlong revision,
                           jlong index) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  if (index < 0 || static_cast<uint64_t>(index) > UINT32_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet index exceeds u32");
    return 0;
  }
  return begin_request(env, bridge, [revision, index](auto handle, auto *out) {
    return citizensdk_set_active_wallet(handle, static_cast<uint64_t>(revision),
                                        static_cast<uint32_t>(index), out);
  });
}

jlong native_rename_wallet(JNIEnv *env, jobject, jlong raw, jlong revision,
                           jlong index, jbyteArray bytes) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  if (index < 0 || static_cast<uint64_t>(index) > UINT32_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet index exceeds u32");
    return 0;
  }
  std::vector<uint8_t> name;
  if (!take_bytes(env, bytes, &name))
    return 0;
  return begin_request(
      env, bridge, [revision, index, &name](auto handle, auto *out) {
        return citizensdk_rename_wallet(handle, static_cast<uint64_t>(revision),
                                        static_cast<uint32_t>(index),
                                        view(name), out);
      });
}

jlong native_rename_any(JNIEnv *env, jobject, jlong raw,
                        jbyteArray account_bytes, jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> name;
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&value, &name](auto handle, auto *out) {
    return citizensdk_rename_account(handle, &value, view(name), out);
  });
}

jlong native_delete_any(JNIEnv *env, jobject, jlong raw,
                        jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_delete_account(handle, &value, out);
  });
}

jlongArray native_open_private_key_view(JNIEnv *env, jobject, jlong raw,
                                        jbyteArray account_bytes,
                                        jobject owner) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (!bridge || owner == nullptr || !account(env, account_bytes, &value))
    return nullptr;
  auto output = env->NewLongArray(3);
  if (output == nullptr)
    return nullptr;
  auto type = env->GetObjectClass(owner);
  auto display = env->GetMethodID(type, "receive", "(JLjava/nio/ByteBuffer;)I");
  auto settled = env->GetMethodID(type, "settled", "(JI)V");
  auto authorizing = env->GetMethodID(type, "authorizing", "(JJ)I");
  env->DeleteLocalRef(type);
  if (env->ExceptionCheck())
    return nullptr;
  auto context = std::unique_ptr<PrivateKeyViewContext>(new (
      std::nothrow) PrivateKeyViewContext{
      bridge->vm(), env->NewGlobalRef(owner), display, settled, authorizing});
  if (!context || context->owner == nullptr)
    return nullptr;
  citizensdk_private_key_receiver_v1_t view{};
  view.struct_size = sizeof(view);
  view.abi_version = CITIZENSDK_ABI_VERSION;
  view.context = context.get();
  view.receive = private_key_display;
  view.settled = private_key_settled;
  view.authorizing = private_key_authorizing;
  uint64_t view_id = 0;
  citizensdk_request_id_t request_id = 0;
  const int32_t code = citizensdk_private_key_open(
      bridge->handle(), &value, &view, &view_id, &request_id);
  if (code != CITIZENSDK_OK) {
    env->DeleteGlobalRef(context->owner);
    throw_sdk(env, code, "Private key view admission failed");
    return nullptr;
  }
  const jlong identities[] = {
      static_cast<jlong>(request_id), static_cast<jlong>(view_id),
      static_cast<jlong>(reinterpret_cast<intptr_t>(context.release()))};
  env->SetLongArrayRegion(output, 0, 3, identities);
  return output;
}

void native_reveal_private_key_view(JNIEnv *env, jobject, jlong raw,
                                    jlong view_id) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const int32_t code = citizensdk_private_key_reveal(bridge->handle(), view_id);
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Private key view reveal failed");
}
void native_cancel_private_key_view(JNIEnv *env, jobject, jlong raw,
                                    jlong view_id) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const int32_t code = citizensdk_private_key_cancel(bridge->handle(), view_id);
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Private key view cancellation failed");
}
void native_finish_private_key_view(JNIEnv *env, jobject, jlong raw,
                                    jlong view_id) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const int32_t code = citizensdk_private_key_finish(bridge->handle(), view_id);
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Private key view finish failed");
}
void native_release_private_key_view_context(JNIEnv *env, jobject, jlong raw) {
  auto context = std::unique_ptr<PrivateKeyViewContext>(
      reinterpret_cast<PrivateKeyViewContext *>(raw));
  if (context)
    env->DeleteGlobalRef(context->owner);
}

jlong native_set_active(JNIEnv *env, jobject, jlong raw,
                        jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_set_active_wallet_account(handle, &value, out);
  });
}

jlong native_rename(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes,
                    jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> name;
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&value, &name](auto handle, auto *out) {
    return citizensdk_rename_wallet_account(handle, &value, view(name), out);
  });
}

jlong native_delete_account(JNIEnv *env, jobject, jlong raw,
                            jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_delete_wallet_account(handle, &value, out);
  });
}

jlong native_delete_wallet(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_delete_wallet(handle, out);
               });
}

// 普通清除与用户主动“签名并删除”共用 Core 清理，仅后者要求真实授权签名。 / Ordinary cleaning and the user's active "signature and deletion" shared Core cleaning, and only the latter requires a real authorization signature.
jlong native_sign_and_delete_wallet(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_sign_and_delete_wallet(handle, out);
               });
}

jlong native_reconcile(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_reconcile_wallet_cleanup(handle, out);
               });
}

jlong native_sign(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes,
                  jbyteArray message_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> message;
  if (message_bytes == nullptr ||
      env->GetArrayLength(message_bytes) > 16 * 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Sign payload exceeds 16 MiB");
    return 0;
  }
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, message_bytes, &message))
    return 0;
  return begin_request(env, bridge, [&value, &message](auto handle, auto *out) {
    return citizensdk_sign_wallet_payload(handle, &value, view(message), out);
  });
}

// 通用签名故意将有效负载/域/操作视为 应用程序拥有的不透明值。 仅核心选择热库签名或 冷的外部会议。
// Generic signing deliberately treats payload/domain/action as
// application-owned opaque values. Core alone selects hot Vault signing or a
// cold external session.
jlong native_begin_signing(JNIEnv *env, jobject, jlong raw,
                           jbyteArray account_bytes, jbyteArray payload_bytes,
                           jint transform, jbyteArray domain_bytes,
                           jint transport, jint action, jlong ttl_seconds) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t account_id{};
  std::vector<uint8_t> payload;
  std::vector<uint8_t> domain;
  if (payload_bytes == nullptr ||
      env->GetArrayLength(payload_bytes) > 16 * 1024 * 1024 ||
      domain_bytes == nullptr || env->GetArrayLength(domain_bytes) > 32 ||
      action < 0 || action > 0xffff || ttl_seconds < 0) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Generic signing input is invalid");
    return 0;
  }
  if (bridge == nullptr || !account(env, account_bytes, &account_id) ||
      !take_bytes(env, payload_bytes, &payload) ||
      !take_bytes(env, domain_bytes, &domain))
    return 0;
  return begin_request(
      env, bridge,
      [&account_id, &payload, transform, &domain, transport, action,
       ttl_seconds](auto handle, auto *out) {
        return citizensdk_begin_signing(
            handle, &account_id, view(payload),
            static_cast<citizensdk_signing_transform_t>(transform),
            view(domain),
            static_cast<citizensdk_external_signer_transport_t>(transport),
            static_cast<uint16_t>(action), static_cast<uint64_t>(ttl_seconds),
            out);
      });
}

jlong native_consume_external_signature(JNIEnv *env, jobject, jlong raw,
                                        jbyteArray session_bytes,
                                        jbyteArray response_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session;
  std::vector<uint8_t> response;
  if (bridge == nullptr || !take_bytes(env, session_bytes, &session) ||
      !take_bytes(env, response_bytes, &response))
    return 0;
  return begin_request(env, bridge,
                       [&session, &response](auto handle, auto *out) {
                         return citizensdk_consume_external_signature(
                             handle, view(session), view(response), out);
                       });
}

jboolean native_cancel_signing_session(JNIEnv *env, jobject, jlong raw,
                                       jbyteArray session_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session;
  if (bridge == nullptr || !take_bytes(env, session_bytes, &session))
    return JNI_FALSE;
  uint8_t cancelled = 0;
  const int32_t code = citizensdk_cancel_signing_session(
      bridge->handle(), view(session), &cancelled);
  if (code != kOk || cancelled > 1) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "Generic signing session cancellation failed");
    return JNI_FALSE;
  }
  return cancelled == 0 ? JNI_FALSE : JNI_TRUE;
}

jlong native_begin_default_account_change(JNIEnv *env, jobject, jlong raw,
                                          jlong expected_revision,
                                          jbyteArray account_bytes, jint count,
                                          jlong ttl_seconds) {
  auto bridge = bridge_from(env, raw);
  std::vector<citizensdk_account_id_t> values;
  if (ttl_seconds < 0 || bridge == nullptr ||
      !accounts(env, account_bytes, count, &values, false, 256))
    return 0;
  return begin_request(
      env, bridge,
      [expected_revision, &values, ttl_seconds](auto handle, auto *out) {
        return citizensdk_begin_default_account_change(
            handle, static_cast<uint64_t>(expected_revision), values.data(),
            static_cast<uint32_t>(values.size()),
            static_cast<uint64_t>(ttl_seconds), out);
      });
}

jlong native_consume_default_account_change(JNIEnv *env, jobject, jlong raw,
                                            jbyteArray session_bytes,
                                            jbyteArray response_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session;
  std::vector<uint8_t> response;
  if (bridge == nullptr || !take_bytes(env, session_bytes, &session) ||
      !take_bytes(env, response_bytes, &response))
    return 0;
  return begin_request(env, bridge,
                       [&session, &response](auto handle, auto *out) {
                         return citizensdk_consume_default_account_change(
                             handle, view(session), view(response), out);
                       });
}

void native_validate_modules(JNIEnv *env, jclass, jint modules) {
  const int32_t code =
      citizensdk_validate_modules(static_cast<uint32_t>(modules));
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Invalid CitizenSDK modules");
}

// 验签无实例和金库依赖；JNI 只做有界公开输入复制与结果投影。 / Signature verification depends on neither an instance nor a vault; JNI only copies bounded public inputs and exposes results.
jboolean native_verify(JNIEnv *env, jclass, jbyteArray account_bytes,
                       jbyteArray signature_bytes, jbyteArray message_bytes) {
  citizensdk_account_id_t value{};
  std::vector<uint8_t> signature;
  std::vector<uint8_t> message;
  if (signature_bytes == nullptr ||
      (env->GetArrayLength(signature_bytes) != 64 && env->GetArrayLength(signature_bytes) != 5261) || message_bytes == nullptr ||
      env->GetArrayLength(message_bytes) > 16 * 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Verification input length is invalid");
    return JNI_FALSE;
  }
  if (!account(env, account_bytes, &value) ||
      !take_bytes(env, signature_bytes, &signature) ||
      !take_bytes(env, message_bytes, &message))
    return JNI_FALSE;
  uint8_t valid = 0;
  const int32_t code = citizensdk_verify_signature(&value, view(signature),
                                                   view(message), &valid);
  if (code != CITIZENSDK_OK) {
    throw_sdk(env, code, "CitizenSDK signature verification failed");
    return JNI_FALSE;
  }
  if (valid > 1) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY,
              "Invalid Core verification result");
    return JNI_FALSE;
  }
  return valid == 1 ? JNI_TRUE : JNI_FALSE;
}

jlong native_prepare_transaction(JNIEnv *env, jobject, jlong raw,
                                 jbyteArray source_bytes,
                                 jbyteArray call_data_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t source{};
  std::vector<uint8_t> call_data;
  if (call_data_bytes == nullptr || env->GetArrayLength(call_data_bytes) <= 0 ||
      env->GetArrayLength(call_data_bytes) > 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Transaction callData must contain 1..1 MiB bytes");
    return 0;
  }
  if (bridge == nullptr || !account(env, source_bytes, &source) ||
      !take_bytes(env, call_data_bytes, &call_data))
    return 0;
  return begin_request(env, bridge,
                       [&source, &call_data](auto handle, auto *out) {
                         return citizensdk_prepare_transaction(
                             handle, &source, view(call_data), out);
                       });
}

void native_release_prepared_transaction(JNIEnv *env, jobject, jlong raw,
                                         jlong token) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || token <= 0) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared transaction handle is invalid");
    return;
  }
  const int32_t code = citizensdk_prepared_transaction_release(
      bridge->handle(), static_cast<uint64_t>(token));
  if (code != kOk) {
    throw_sdk(env, code, "Prepared transaction release failed");
  }
}

jlong native_execute_prepared_transaction(JNIEnv *env, jobject, jlong raw,
                                          jlong token) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || token <= 0) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared transaction handle is invalid");
    return 0;
  }
  return begin_request(env, bridge, [token](auto handle, auto *out) {
    return citizensdk_execute_prepared_transaction(
        handle, static_cast<uint64_t>(token), out);
  });
}

jlong native_consume_prepared_transaction_qr(JNIEnv *env, jobject, jlong raw,
                                             jbyteArray id_bytes,
                                             jbyteArray response_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> id;
  std::vector<uint8_t> response;
  if (bridge == nullptr || !take_bytes(env, id_bytes, &id) || id.size() != 16 ||
      !take_bytes(env, response_bytes, &response) || response.empty()) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Execution id/QR_V1 response is invalid");
    return 0;
  }
  citizensdk_transaction_execution_id_t execution{};
  std::copy(id.begin(), id.end(), execution.bytes);
  return begin_request(
      env, bridge, [&execution, &response](auto handle, auto *out) {
        return citizensdk_transaction_execution_consume_qr_response(
            handle, &execution, view(response), out);
      });
}

void native_cancel_prepared_transaction_execution(JNIEnv *env, jobject,
                                                  jlong raw,
                                                  jbyteArray id_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> id;
  if (bridge == nullptr || !take_bytes(env, id_bytes, &id) || id.size() != 16) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Execution id is invalid");
    return;
  }
  citizensdk_transaction_execution_id_t execution{};
  std::copy(id.begin(), id.end(), execution.bytes);
  const auto code =
      citizensdk_transaction_execution_cancel(bridge->handle(), &execution);
  if (code != kOk)
    throw_sdk(env, code, "Transaction execution cancel failed");
}

jlong native_get_transaction_history(JNIEnv *env, jobject, jlong raw,
                                     jbyteArray before_bytes, jint limit) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || limit < 1 || limit > 100) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Transaction history limit is invalid");
    return 0;
  }
  citizensdk_transaction_execution_id_t before{};
  std::vector<uint8_t> bytes;
  const bool has_before = before_bytes != nullptr;
  if (has_before &&
      (!take_bytes(env, before_bytes, &bytes) || bytes.size() != 16)) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Transaction history cursor is invalid");
    return 0;
  }
  if (has_before)
    std::copy(bytes.begin(), bytes.end(), before.bytes);
  return begin_request(env, bridge,
                       [&before, has_before, limit](auto handle, auto *out) {
                         return citizensdk_get_transaction_history(
                             handle, has_before ? &before : nullptr,
                             static_cast<uint32_t>(limit), out);
                       });
}

jlong native_sync_transaction_history(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  return begin_request(env, bridge, [](auto handle, auto *out) {
    return citizensdk_sync_transaction_history(handle, out);
  });
}

// 输入检查无持久化副作用，错误消息来自 Core 固定模板，不回显秘密。 / The input check has no persistent side effects. The error message comes from the Core fixed template and does not reveal the secret.
void wallet_input_error(JNIEnv *env, int32_t code) {
  if (code == kOk)
    return;
  uint64_t required = 0;
  std::vector<uint8_t> message;
  if (citizensdk_last_error_copy(nullptr, 0, &required) == kOk &&
      required < 4096) {
    message.resize(static_cast<size_t>(required) + 1, 0);
    if (citizensdk_last_error_copy(message.data(), required, &required) ==
        kOk) {
      throw_sdk(env, code, reinterpret_cast<const char *>(message.data()));
      return;
    }
  }
  throw_sdk(env, code, "Wallet input validation failed");
}

jintArray native_validate_wallet_input(JNIEnv *env, jobject, jint kind,
                                       jbyteArray input, jint words) {
  SensitiveBytes bytes;
  if (!take_wallet_secret(env, input, bytes.out()))
    return nullptr;
  auto validation = info_value<citizensdk_wallet_input_validation_v1_t>();
  const auto code = citizensdk_validate_wallet_input(
      static_cast<uint32_t>(kind), view(bytes.value()),
      static_cast<uint32_t>(words), &validation);
  if (code != kOk) {
    wallet_input_error(env, code);
    return nullptr;
  }
  const jint values[] = {static_cast<jint>(validation.reason),
                         validation.position == UINT32_MAX
                             ? -1
                             : static_cast<jint>(validation.position)};
  auto result = env->NewIntArray(2);
  if (result != nullptr)
    env->SetIntArrayRegion(result, 0, 2, values);
  return result;
}

jbyteArray native_word_suggestions(JNIEnv *env, jobject, jbyteArray input) {
  SensitiveBytes bytes;
  if (!take_wallet_secret(env, input, bytes.out()))
    return nullptr;
  uint64_t required = 0;
  auto code = citizensdk_wallet_word_suggestions(view(bytes.value()), nullptr,
                                                 0, &required);
  if (code != kOk) {
    wallet_input_error(env, code);
    return nullptr;
  }
  if (required > 128) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY,
              "Wallet suggestions exceed limit");
    return nullptr;
  }
  SensitiveBytes output;
  output.out()->resize(static_cast<size_t>(required));
  code = citizensdk_wallet_word_suggestions(
      view(bytes.value()), output.out()->data(), required, &required);
  if (code != kOk) {
    wallet_input_error(env, code);
    return nullptr;
  }
  auto result = env->NewByteArray(static_cast<jsize>(required));
  if (result != nullptr && required != 0)
    env->SetByteArrayRegion(
        result, 0, static_cast<jsize>(required),
        reinterpret_cast<const jbyte *>(output.value().data()));
  return result;
}

jlong native_prepare(JNIEnv *env, jobject, jlong raw, jint words,
                     jbyteArray password_bytes) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes password;
  if (bridge == nullptr ||
      !take_wallet_secret(env, password_bytes, password.out()))
    return 0;
  return begin_request(env, bridge, [&password, words](auto handle, auto *out) {
    return citizensdk_prepare_wallet_creation(
        handle, static_cast<uint32_t>(words), view(password.value()), out);
  });
}

jlong native_import(JNIEnv *env, jobject, jlong raw, jbyteArray mnemonic_bytes,
                    jbyteArray password_bytes) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes mnemonic;
  SensitiveBytes password;
  if (bridge == nullptr ||
      !take_wallet_secret(env, mnemonic_bytes, mnemonic.out()) ||
      !take_wallet_secret(env, password_bytes, password.out()))
    return 0;
  return begin_request(
      env, bridge, [&mnemonic, &password](auto handle, auto *out) {
        return citizensdk_import_wallet(handle, view(mnemonic.value()),
                                        view(password.value()), out);
      });
}

jlong native_add_accounts(JNIEnv *env, jobject, jlong raw,
                          jbyteArray mnemonic_bytes, jbyteArray password_bytes,
                          jintArray index_values, jint algorithm) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes mnemonic;
  SensitiveBytes password;
  std::vector<uint32_t> indices;
  if (bridge == nullptr ||
      !take_wallet_secret(env, mnemonic_bytes, mnemonic.out()) ||
      !take_wallet_secret(env, password_bytes, password.out()) ||
      !take_ints(env, index_values, &indices))
    return 0;
  return begin_request(
      env, bridge, [&mnemonic, &password, &indices, algorithm](auto handle, auto *out) {
        return citizensdk_add_wallet_accounts_with_algorithm(
            handle, view(mnemonic.value()), view(password.value()),
            indices.data(), static_cast<uint32_t>(indices.size()), static_cast<uint32_t>(algorithm), out);
      });
}

jlong native_add_next_account(JNIEnv *env, jobject, jlong raw,
                              jbyteArray mnemonic_bytes,
                              jbyteArray password_bytes, jint algorithm) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes mnemonic;
  SensitiveBytes password;
  if (bridge == nullptr ||
      !take_wallet_secret(env, mnemonic_bytes, mnemonic.out()) ||
      !take_wallet_secret(env, password_bytes, password.out()))
    return 0;
  return begin_request(
      env, bridge, [&mnemonic, &password, algorithm](auto handle, auto *out) {
        return citizensdk_add_next_wallet_account_with_algorithm(
            handle, view(mnemonic.value()), view(password.value()), static_cast<uint32_t>(algorithm), out);
      });
}

jbyteArray native_copy_prepared(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  citizensdk_prepared_wallet_handle_t prepared = 0;
  if (bridge == nullptr ||
      !bridge->prepared(static_cast<uint64_t>(token), &prepared)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared wallet is unknown or consumed");
    return nullptr;
  }
  uint64_t required = 0;
  int32_t code = citizensdk_prepared_wallet_copy_mnemonic(
      bridge->handle(), prepared, nullptr, 0, &required);
  if (code != kOk || required > 1024) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "Prepared recovery phrase is invalid");
    return nullptr;
  }
  std::vector<uint8_t> bytes(static_cast<size_t>(required));
  code = citizensdk_prepared_wallet_copy_mnemonic(
      bridge->handle(), prepared, bytes.data(), required, &required);
  if (code != kOk) {
    secure_zero(&bytes);
    throw_sdk(env, code, "Prepared recovery phrase could not be copied");
    return nullptr;
  }
  jbyteArray result = to_byte_array(env, bytes);
  secure_zero(&bytes);
  return result;
}

jlong native_commit_prepared(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  citizensdk_prepared_wallet_handle_t prepared = 0;
  if (bridge == nullptr ||
      !bridge->prepared(static_cast<uint64_t>(token), &prepared)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared wallet is unknown or consumed");
    return 0;
  }
  citizensdk_request_id_t request = 0;
  const int32_t code =
      citizensdk_commit_wallet_creation(bridge->handle(), prepared, &request);
  if (code != kOk) {
    throw_sdk(env, code, "Prepared wallet commit was rejected");
    return 0;
  }
  citizensdk_prepared_wallet_handle_t removed = 0;
  bridge->forget_prepared(static_cast<uint64_t>(token), &removed);
  if (request == 0 || request > static_cast<citizensdk_request_id_t>(
                                    std::numeric_limits<jlong>::max())) {
    if (request != 0)
      citizensdk_cancel_request(bridge->handle(), request);
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL,
              "Core returned a request ID outside the Android contract");
    return 0;
  }
  return static_cast<jlong>(request);
}

void native_release_prepared(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  citizensdk_prepared_wallet_handle_t prepared = 0;
  if (bridge == nullptr ||
      !bridge->forget_prepared(static_cast<uint64_t>(token), &prepared)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared wallet is unknown or consumed");
    return;
  }
  const int32_t code =
      citizensdk_prepared_wallet_release(bridge->handle(), prepared);
  if (code != kOk) {
    // 释放被拒绝并未消耗 Core 句柄；应恢复不透明的外观层令牌，让调用方能够重试，避免秘密资源失去所有者。
    // A rejected release did not consume the Core handle. Restore the opaque
    // facade token so the caller can retry instead of orphaning the secret.
    bridge->remember_prepared(static_cast<uint64_t>(token), prepared);
    throw_sdk(env, code, "Prepared wallet release failed");
  }
}

template <typename Call>
jbyteArray
qr_core_bytes(JNIEnv *env, const std::shared_ptr<Host> &bridge,
              Call call, size_t prefix = 0, size_t maximum = kMaxQrProjectionBytes) {
  (void)bridge; // 保持 Host/Core 租约贯穿两次变长输出调用。 / Keep the Host/Core lease running through two variable-length output calls.
  uint64_t required = 0;
  int32_t code = call(nullptr, 0, &required);
  if (code != kOk || required == 0 || required > maximum || prefix > 32) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "CitizenSDK QR output query failed");
    return nullptr;
  }
  std::vector<uint8_t> output(prefix + static_cast<size_t>(required));
  code = call(output.data() + prefix, required, &required);
  if (code != kOk || prefix + required != output.size()) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "CitizenSDK QR output copy failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

bool qr_input(JNIEnv *env, jbyteArray source, size_t maximum,
              std::vector<uint8_t> *out, const char *message) {
  if (source == nullptr || env->GetArrayLength(source) <= 0 ||
      static_cast<size_t>(env->GetArrayLength(source)) > maximum ||
      !take_bytes(env, source, out)) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, message);
    return false;
  }
  return true;
}

jbyteArray native_encode_signing_payload(JNIEnv *env, jclass, jint kind,
                                         jbyteArray fields_bytes,
                                         jbyteArray payload_bytes) {
  std::vector<uint8_t> fields, payload;
  if (kind < 1 || kind > 6 || fields_bytes == nullptr ||
      payload_bytes == nullptr || env->GetArrayLength(fields_bytes) > 4096 ||
      env->GetArrayLength(payload_bytes) > 16 * 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Payload input boundary is invalid");
    return nullptr;
  }
  if (!take_bytes(env, fields_bytes, &fields) ||
      !take_bytes(env, payload_bytes, &payload))
    return nullptr;
  // 复用同一变长结果复制路径；纯编码没有Host/Core实例租约。 / Reuse the same variable length result to copy the path; pure coding without Host/Core instance lease.
  return qr_core_bytes(
      env, nullptr,
      [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
        return citizensdk_encode_signing_payload(static_cast<uint32_t>(kind),
                                                 view(fields), view(payload),
                                                 out, capacity, required);
      },
      0, 16 * 1024 * 1024);
}

jbyteArray native_qr_encode_document(JNIEnv *env, jobject, jlong raw,
                                     jbyteArray input_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> input;
  if (!bridge || !qr_input(env, input_bytes, kMaxQrProjectionBytes, &input,
                           "QR content boundary is invalid"))
    return nullptr;
  return qr_core_bytes(
      env, bridge,
      [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_encode_document(bridge->handle(), view(input), out,
                                             capacity, required);
      },
      0, kMaxQrProjectionBytes);
}

jbyteArray native_qr_prepare_account_authorization(JNIEnv *env, jobject,
                                                   jlong raw, jint action,
                                                   jbyteArray payload_bytes,
                                                   jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> payload, account;
  if (!bridge)
    return nullptr;
  if (payload_bytes == nullptr || account_bytes == nullptr ||
      env->GetArrayLength(payload_bytes) > 1920 ||
      env->GetArrayLength(account_bytes) > 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Authorization input boundary is invalid");
    return nullptr;
  }
  if (!take_bytes(env, payload_bytes, &payload) ||
      !take_bytes(env, account_bytes, &account))
    return nullptr;
  return qr_core_bytes(
      env, bridge,
      [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_prepare_account_authorization(
            bridge->handle(), static_cast<uint32_t>(action), view(payload),
            view(account), out, capacity, required);
      },
      0, 65536);
}

// 公共文本传输会话，不读取Host/Core账户，不执行签名。 / Public text transmission session, do not read the Host/Core account, do not execute the signature.
jlong native_qr_transport_open(JNIEnv *env, jobject, jint mode, jbyteArray input) {
  std::vector<uint8_t> bytes;
  if (!take_bytes(env, input, &bytes) || bytes.size() > 2U * 1024U * 1024U) return 0;
  return static_cast<jlong>(citizensdk_qr_transport_open(static_cast<uint32_t>(mode), bytes.data(), bytes.size()));
}
jbyteArray native_qr_transport_step(JNIEnv *env, jobject, jlong handle, jbyteArray input) {
  std::vector<uint8_t> bytes;
  if (handle < 0 || static_cast<uint64_t>(handle) > UINT32_MAX || !take_bytes(env, input, &bytes) || bytes.size() > 2048) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "QR transport input is invalid"); return nullptr;
  }
  std::vector<uint8_t> output(2048);
  auto count = citizensdk_qr_transport_step(static_cast<uint32_t>(handle), bytes.data(), bytes.size(), output.data(), output.size());
  if (count < -1 && count >= -(2 * 1024 * 1024 + 2048)) {
    output.resize(static_cast<size_t>(-count));
    count = citizensdk_qr_transport_step(static_cast<uint32_t>(handle), bytes.data(), bytes.size(), output.data(), output.size());
  }
  if (count < 2 || static_cast<size_t>(count) > output.size()) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "QR transport output is invalid"); return nullptr;
  }
  output.resize(static_cast<size_t>(count)); return to_byte_array(env, output);
}
void native_qr_transport_close(JNIEnv *, jobject, jlong handle) {
  if (handle > 0 && static_cast<uint64_t>(handle) <= UINT32_MAX) citizensdk_qr_transport_close(static_cast<uint32_t>(handle));
}

void native_qr_reset_scan(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (!bridge) return;
  const auto code = citizensdk_qr_reset_scan(bridge->handle());
  if (code != CITIZENSDK_OK) throw_sdk(env, code, "QR scan reset failed");
}

jbyteArray native_qr_parse(JNIEnv *env, jobject, jlong raw,
                           jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge ||
      !qr_input(env, text_bytes, kMaxQrTextBytes, &text, "QR text is invalid"))
    return nullptr;
  return qr_core_bytes(
      env, bridge,
      [&](uint8_t *output, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_parse(bridge->handle(), view(text), 0, output,
                                   capacity, required);
      },
      0, 65536);
}

jbyteArray native_qr_create_request(JNIEnv *env, jobject, jlong raw,
                                    jint action, jbyteArray account_bytes,
                                    jbyteArray payload_bytes, jlong ttl) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t signer{};
  std::vector<uint8_t> payload;
  if (!bridge || action <= 0 || action > 0xffff || ttl <= 0 || ttl > 300 ||
      !account(env, account_bytes, &signer) ||
      !qr_input(env, payload_bytes, kMaxQrReviewBytes, &payload,
                "QR review payload is invalid"))
    return nullptr;
  return qr_core_bytes(
      env, bridge, [&](uint8_t *output, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_create_sign_request(
            bridge->handle(), static_cast<uint16_t>(action), &signer,
            view(payload), static_cast<uint64_t>(ttl), output, capacity,
            required);
      });
}

jlong native_review_qr_request(JNIEnv *env, jobject, jlong raw,
                               jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge || !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                           "QR sign request is invalid"))
    return 0;
  return begin_request(env, bridge, [&text](auto handle, auto *out) {
    return citizensdk_review_qr_sign_request(handle, view(text), out);
  });
}

jlong native_sign_qr_request(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return 0;
  if (token <= 0 || !bridge->has_qr_review(static_cast<uint64_t>(token))) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "QR review is not owned by this SDK");
    return 0;
  }
  return begin_request(env, bridge, [token](auto handle, auto *out) {
    return citizensdk_sign_qr_request(handle, static_cast<uint64_t>(token),
                                      out);
  });
}

void native_release_qr_review(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  if (bridge && token > 0)
    bridge->release_qr_review(static_cast<uint64_t>(token));
}

// 非消费预检只调用同一Core验证，不把宿主布尔结果视为验签。 / Non-consumption pre-inspection only calls the same Core verification, and does not regard the host Boolean results as signature verification.
void native_qr_validate_response(JNIEnv *env, jobject, jlong raw,
                                 jbyteArray session_bytes,
                                 jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session, text;
  if (!bridge ||
      !qr_input(env, session_bytes, 128, &session,
                "QR session ID is invalid") ||
      !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                "QR response is invalid"))
    return;
  const auto code = citizensdk_qr_validate_sign_response(
      bridge->handle(), view(session), view(text));
  if (code != kOk)
    throw_sdk(env, code, "QR response preflight failed");
}

jbyteArray native_qr_consume_response(JNIEnv *env, jobject, jlong raw,
                                      jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge || !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                           "QR sign response is invalid"))
    return nullptr;
  return qr_core_bytes(env, bridge, [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
      return citizensdk_qr_consume_sign_response_bytes(bridge->handle(), view(text), out, capacity, required);
  }, 0, 5261);
}

jboolean native_qr_cancel_request(JNIEnv *env, jobject, jlong raw,
                                  jbyteArray request_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> request;
  if (!bridge ||
      !qr_input(env, request_bytes, 128, &request, "QR request ID is invalid"))
    return JNI_FALSE;
  uint8_t cancelled = 0;
  const auto code = citizensdk_qr_cancel_sign_request(
      bridge->handle(), view(request), &cancelled);
  if (code != kOk || cancelled > 1) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "QR request cancellation failed");
    return JNI_FALSE;
  }
  return cancelled == 1 ? JNI_TRUE : JNI_FALSE;
}

jbyteArray native_qr_encode_account(JNIEnv *env, jobject, jlong raw,
                                    jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t account_id{};
  if (!bridge || !account(env, account_bytes, &account_id))
    return nullptr;
  return qr_core_bytes(
      env, bridge, [&](uint8_t *output, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_encode_account_id(bridge->handle(), &account_id,
                                               output, capacity, required);
      });
}

citizensdk_error_code_t qr_image_error(citizensdk_qr_image_status_t status) {
  switch (status) {
  case CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT:
  case CITIZENSDK_QR_IMAGE_CAPACITY_EXCEEDED:
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  case CITIZENSDK_QR_IMAGE_NO_CODE:
    return CITIZENSDK_ERROR_NOT_FOUND;
  case CITIZENSDK_QR_IMAGE_MULTIPLE_CODES:
    return CITIZENSDK_ERROR_CONFLICT;
  case CITIZENSDK_QR_IMAGE_INVALID_UTF8:
    return CITIZENSDK_ERROR_DECODE;
  default:
    return CITIZENSDK_ERROR_INTERNAL;
  }
}

jbyteArray native_qr_decode_luminance(JNIEnv *env, jobject, jlong raw,
                                      jbyteArray data_bytes, jint width,
                                      jint height, jint stride, jboolean all) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> data;
  if (!bridge || width <= 0 || height <= 0 || stride <= 0 ||
      data_bytes == nullptr || env->GetArrayLength(data_bytes) <= 0 ||
      env->GetArrayLength(data_bytes) > static_cast<jsize>(kMaxQrImageBytes) ||
      !take_bytes(env, data_bytes, &data))
    return nullptr;
  size_t required = 0;
  const auto decode = all == JNI_TRUE ? citizensdk_qr_image_decode_luminance_all
                                      : citizensdk_qr_image_decode_luminance;
  const size_t maximum =
      all == JNI_TRUE ? 4 + 64 * (4 + kMaxQrTextBytes) : kMaxQrTextBytes;
  auto status = decode(data.data(), data.size(), static_cast<uint32_t>(width),
                       static_cast<uint32_t>(height),
                       static_cast<uint32_t>(stride), nullptr, 0, &required);
  if (status != CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL || required == 0 ||
      required > maximum) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR decode failed");
    return nullptr;
  }
  std::vector<uint8_t> output(required);
  status = decode(data.data(), data.size(), static_cast<uint32_t>(width),
                  static_cast<uint32_t>(height), static_cast<uint32_t>(stride),
                  output.data(), output.size(), &required);
  if (status != CITIZENSDK_QR_IMAGE_OK) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR decode failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

jbyteArray native_qr_encode_image(JNIEnv *env, jobject, jlong raw,
                                  jbyteArray text_bytes, jint scale) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge || scale < 1 || scale > 16 ||
      !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                "QR text is invalid")) {
    if (!env->ExceptionCheck() && (scale < 1 || scale > 16))
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "QR scale must be 1..16");
    return nullptr;
  }
  uint32_t width = 0, height = 0;
  size_t required = 0;
  auto status = citizensdk_qr_image_encode_text(
      text.data(), text.size(), static_cast<uint32_t>(scale), nullptr, 0,
      &width, &height, &required);
  if (status != CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL || required == 0 ||
      required > kMaxQrImageBytes) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR encode failed");
    return nullptr;
  }
  std::vector<uint8_t> output(required + 8);
  for (uint32_t index = 0; index < 4; ++index) {
    output[index] = static_cast<uint8_t>(width >> (index * 8));
    output[index + 4] = static_cast<uint8_t>(height >> (index * 8));
  }
  status = citizensdk_qr_image_encode_text(
      text.data(), text.size(), static_cast<uint32_t>(scale), output.data() + 8,
      required, &width, &height, &required);
  if (status != CITIZENSDK_QR_IMAGE_OK) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR encode failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

void native_destroy(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || !bridge->destroy(env))
    return;
  {
    std::lock_guard<std::mutex> lock(g_bridges_mutex);
    g_bridges.erase(static_cast<intptr_t>(raw));
  }
}

void native_complete_vault_status(JNIEnv *env, jclass, jlong raw,
                                  jlong operation_id, jint error_code) {
  if (auto bridge = bridge_from(env, raw)) {
    bridge->complete_vault_status(static_cast<uint64_t>(operation_id),
                                  error_code);
  }
}

jint native_default_derivation(JNIEnv *, jclass) {
  return static_cast<jint>(citizensdk_default_account_algorithm());
}

const JNINativeMethod kMethods[] = {
    {const_cast<char *>("defaultAccountDerivation"), const_cast<char *>("()I"),
     reinterpret_cast<void *>(native_default_derivation)},
    {const_cast<char *>("nativeEstimateFee"), const_cast<char *>("(JJJJ)[Lorg/citizen/sdk/CitizenU128;"),
     reinterpret_cast<void *>(native_estimate_fee)},
    {const_cast<char *>("nativeReadResult"),
     const_cast<char *>("(JJ)Ljava/lang/Object;"),
     reinterpret_cast<void *>(native_read_result)},
    {const_cast<char *>("nativeReleaseCompletion"),
     const_cast<char *>("(JJZ)V"),
     reinterpret_cast<void *>(native_release_completion)},

    {const_cast<char *>("storeGeneration"),
     const_cast<char *>(
         "(Lorg/citizen/sdk/Host;II[B[B)Z"),
     reinterpret_cast<void *>(store_generation)},
    {const_cast<char *>("storeGenerations"),
     const_cast<char *>(
         "(Lorg/citizen/sdk/Host;)[B"),
     reinterpret_cast<void *>(store_generations)},
    {const_cast<char *>("validateModules"), const_cast<char *>("(I)V"),
     reinterpret_cast<void *>(native_validate_modules)},
    {const_cast<char *>("verifySignature"), const_cast<char *>("([B[B[B)Z"),
     reinterpret_cast<void *>(native_verify)},
    {const_cast<char *>("encodeSigningPayload"),
     const_cast<char *>("(I[B[B)[B"),
     reinterpret_cast<void *>(native_encode_signing_payload)},
    {const_cast<char *>("nativeNetworkInfo"),const_cast<char *>("(Ljava/lang/String;[BI)[B"),reinterpret_cast<void *>(native_network_info)},
    {const_cast<char *>("nativeStorageOpen"),const_cast<char *>("(Ljava/lang/String;[B[BZI)J"),reinterpret_cast<void *>(native_storage_open)},
    {const_cast<char *>("nativeStorageInfo"),const_cast<char *>("(J)[B"),reinterpret_cast<void *>(native_storage_info)},
    {const_cast<char *>("nativeStorageClose"),const_cast<char *>("(J)V"),reinterpret_cast<void *>(native_storage_close)},
    {const_cast<char *>("nativeCreate"),
     const_cast<char *>("(Landroid/content/Context;Lorg/citizen/sdk/"
                        "Host;Ljava/lang/String;[BLjava/lang/String;I)J"),
     reinterpret_cast<void *>(native_create)},
    {const_cast<char *>("nativeBind"),
     const_cast<char *>("(JLorg/citizen/sdk/CitizenSdk;)V"),
     reinterpret_cast<void *>(native_bind)},
    {const_cast<char *>("nativeLifecycle"), const_cast<char *>("(J)I"),
     reinterpret_cast<void *>(native_lifecycle)},
    {const_cast<char *>("nativeCapabilities"),
     const_cast<char *>("(J)Lorg/citizen/sdk/CitizenSdkCapabilities;"),
     reinterpret_cast<void *>(native_capabilities)},
    {const_cast<char *>("nativeRefreshCapabilities"),
     const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_refresh_capabilities)},
    {const_cast<char *>("nativeStart"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_start)},
    {const_cast<char *>("nativeStop"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_stop)},
    {const_cast<char *>("nativeCancel"), const_cast<char *>("(JJ)Z"),
     reinterpret_cast<void *>(native_cancel)},
    {const_cast<char *>("nativeGetFinalizedHead"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_finalized_head)},
    {const_cast<char *>("nativeGetSyncStatus"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_sync_status)},
    {const_cast<char *>("nativeGetBestHead"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_best_head)},
    {const_cast<char *>("nativeGetFinalizedBlockAt"),
     const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_finalized_block_at)},
    {const_cast<char *>("nativeResolveFinalizedBlock"),
     const_cast<char *>("(J[BJ)J"),
     reinterpret_cast<void *>(native_resolve_finalized_block)},
    {const_cast<char *>("nativeGetBlockHeader"), const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_block_header)},
    {const_cast<char *>("nativeGetBlockBody"), const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_block_body)},
    {const_cast<char *>("nativeGetRuntimeContext"),
     const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_runtime_context)},
    {const_cast<char *>("nativeGetStorage"), const_cast<char *>("(J[BJI[B)J"),
     reinterpret_cast<void *>(native_storage)},
    {const_cast<char *>("nativeGetStorageBatch"),
     const_cast<char *>("(J[BJI[[B)J"),
     reinterpret_cast<void *>(native_storage_batch)},
    {const_cast<char *>("nativeGetStorageKeysPaged"),
     const_cast<char *>("(J[BJI[B[BI)J"),
     reinterpret_cast<void *>(native_storage_keys_paged)},
    {const_cast<char *>("nativeCallRuntimeApi"),
     const_cast<char *>("(J[BJI[B[B)J"),
     reinterpret_cast<void *>(native_runtime_api)},
    {const_cast<char *>("nativeGetSystemEvents"),
     const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_system_events)},
    {const_cast<char *>("nativeExportState"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_export_state)},
    {const_cast<char *>("nativeImportState"), const_cast<char *>("(JI[BJI[B)J"),
     reinterpret_cast<void *>(native_import_state)},
    {const_cast<char *>("nativeGetGenesisHash"), const_cast<char *>("(J)[B"),
     reinterpret_cast<void *>(native_genesis_hash)},
    {const_cast<char *>("nativeGetAccountBalance"),
     const_cast<char *>("(J[B)J"), reinterpret_cast<void *>(native_balance)},
    {const_cast<char *>("nativeGetAccountBalances"),
     const_cast<char *>("(J[BI)J"), reinterpret_cast<void *>(native_balances)},
    {const_cast<char *>("nativeGetAccountNonce"), const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_nonce)},
    {const_cast<char *>("nativeGetFeeSnapshot"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_fee)},
    {const_cast<char *>("nativeGetWalletProfile"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_wallet_profile)},
    {const_cast<char *>("nativeGetWalletState"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_wallet_state)},
    {const_cast<char *>("nativeInspectWallets"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_inspect_wallets)},
    {const_cast<char *>("nativeReleaseWalletInspection"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_wallet_inspection)},
    {const_cast<char *>("nativeChangeDiagnostic"),
     const_cast<char *>("(JJJI[B)J"),
     reinterpret_cast<void *>(native_change_diagnostic)},
    {const_cast<char *>("nativeImportColdAccountId"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_import_cold_id)},
    {const_cast<char *>("nativeImportColdAccountCc58"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_import_cold_cc58)},
    {const_cast<char *>("nativeReorderWalletAccounts"),
     const_cast<char *>("(JJ[BI)J"),
     reinterpret_cast<void *>(native_reorder_wallet)},
    {const_cast<char *>("nativeSetActiveWallet"), const_cast<char *>("(JJJ)J"),
     reinterpret_cast<void *>(native_select_wallet)},
    {const_cast<char *>("nativeRenameWallet"), const_cast<char *>("(JJJ[B)J"),
     reinterpret_cast<void *>(native_rename_wallet)},
    {const_cast<char *>("nativeRenameAccount"), const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_rename_any)},
    {const_cast<char *>("nativeDeleteAccount"), const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_delete_any)},
    {const_cast<char *>("nativeOpenPrivateKeyView"),
     const_cast<char *>(
         "(J[BLorg/citizen/sdk/PrivateKeyReceiver;)[J"),
     reinterpret_cast<void *>(native_open_private_key_view)},
    {const_cast<char *>("nativeRevealPrivateKeyView"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_reveal_private_key_view)},
    {const_cast<char *>("nativeCancelPrivateKeyView"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_cancel_private_key_view)},
    {const_cast<char *>("nativeFinishPrivateKeyView"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_finish_private_key_view)},
    {const_cast<char *>("nativeReleasePrivateKeyViewContext"),
     const_cast<char *>("(J)V"),
     reinterpret_cast<void *>(native_release_private_key_view_context)},
    {const_cast<char *>("nativeSetActiveWalletAccount"),
     const_cast<char *>("(J[B)J"), reinterpret_cast<void *>(native_set_active)},
    {const_cast<char *>("nativeRenameWalletAccount"),
     const_cast<char *>("(J[B[B)J"), reinterpret_cast<void *>(native_rename)},
    {const_cast<char *>("nativeDeleteWalletAccount"),
     const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_delete_account)},
    {const_cast<char *>("nativeDeleteWallet"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_delete_wallet)},
    {const_cast<char *>("nativeSignAndDeleteWallet"),
     const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_sign_and_delete_wallet)},
    {const_cast<char *>("nativeReconcileWalletCleanup"),
     const_cast<char *>("(J)J"), reinterpret_cast<void *>(native_reconcile)},
    {const_cast<char *>("nativeSignWalletPayload"),
     const_cast<char *>("(J[B[B)J"), reinterpret_cast<void *>(native_sign)},
    {const_cast<char *>("nativeBeginSigning"),
     const_cast<char *>("(J[B[BI[BIIJ)J"),
     reinterpret_cast<void *>(native_begin_signing)},
    {const_cast<char *>("nativeConsumeExternalSignature"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_consume_external_signature)},
    {const_cast<char *>("nativeCancelSigningSession"),
     const_cast<char *>("(J[B)Z"),
     reinterpret_cast<void *>(native_cancel_signing_session)},
    {const_cast<char *>("nativeBeginDefaultAccountChange"),
     const_cast<char *>("(JJ[BIJ)J"),
     reinterpret_cast<void *>(native_begin_default_account_change)},
    {const_cast<char *>("nativeConsumeDefaultAccountChange"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_consume_default_account_change)},
    {const_cast<char *>("nativeQrTransportOpen"), const_cast<char *>("(I[B)J"), reinterpret_cast<void *>(native_qr_transport_open)},
    {const_cast<char *>("nativeQrTransportStep"), const_cast<char *>("(J[B)[B"), reinterpret_cast<void *>(native_qr_transport_step)},
    {const_cast<char *>("nativeQrTransportClose"), const_cast<char *>("(J)V"), reinterpret_cast<void *>(native_qr_transport_close)},
    {const_cast<char *>("nativeQrResetScan"), const_cast<char *>("(J)V"), reinterpret_cast<void *>(native_qr_reset_scan)},
    {const_cast<char *>("nativeQrParse"), const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_parse)},
    {const_cast<char *>("nativeQrEncodeDocument"),
     const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_encode_document)},
    {const_cast<char *>("nativeQrPrepareAccountAuthorization"),
     const_cast<char *>("(JI[B[B)[B"),
     reinterpret_cast<void *>(native_qr_prepare_account_authorization)},
    {const_cast<char *>("nativeQrCreateSignRequest"),
     const_cast<char *>("(JI[B[BJ)[B"),
     reinterpret_cast<void *>(native_qr_create_request)},
    {const_cast<char *>("nativeReviewQrSignRequest"),
     const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_review_qr_request)},
    {const_cast<char *>("nativeSignQrRequest"), const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_sign_qr_request)},
    {const_cast<char *>("nativeReleaseQrReview"), const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_qr_review)},
    {const_cast<char *>("nativeQrValidateSignResponse"),
     const_cast<char *>("(J[B[B)V"),
     reinterpret_cast<void *>(native_qr_validate_response)},
    {const_cast<char *>("nativeQrConsumeSignResponse"),
     const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_consume_response)},
    {const_cast<char *>("nativeQrCancelSignRequest"),
     const_cast<char *>("(J[B)Z"),
     reinterpret_cast<void *>(native_qr_cancel_request)},
    {const_cast<char *>("nativeQrEncodeAccountId"),
     const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_encode_account)},
    {const_cast<char *>("nativeQrDecodeLuminance"),
     const_cast<char *>("(J[BIIIZ)[B"),
     reinterpret_cast<void *>(native_qr_decode_luminance)},
    {const_cast<char *>("nativeQrEncode"), const_cast<char *>("(J[BI)[B"),
     reinterpret_cast<void *>(native_qr_encode_image)},
    {const_cast<char *>("nativePrepareTransaction"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_prepare_transaction)},
    {const_cast<char *>("nativeReleasePreparedTransaction"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_prepared_transaction)},
    {const_cast<char *>("nativeExecutePreparedTransaction"),
     const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_execute_prepared_transaction)},
    {const_cast<char *>("nativeConsumePreparedTransactionQrResponse"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_consume_prepared_transaction_qr)},
    {const_cast<char *>("nativeCancelPreparedTransactionExecution"),
     const_cast<char *>("(J[B)V"),
     reinterpret_cast<void *>(native_cancel_prepared_transaction_execution)},
    {const_cast<char *>("nativeGetTransactionHistory"),
     const_cast<char *>("(J[BI)J"),
     reinterpret_cast<void *>(native_get_transaction_history)},
    {const_cast<char *>("nativeSyncTransactionHistory"),
     const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_sync_transaction_history)},
    {const_cast<char *>("nativePrepareWalletCreation"),
     const_cast<char *>("(JI[B)J"), reinterpret_cast<void *>(native_prepare)},
    {const_cast<char *>("nativeValidateWalletInput"),
     const_cast<char *>("(I[BI)[I"),
     reinterpret_cast<void *>(native_validate_wallet_input)},
    {const_cast<char *>("nativeWalletWordSuggestions"),
     const_cast<char *>("([B)[B"),
     reinterpret_cast<void *>(native_word_suggestions)},
    {const_cast<char *>("nativeImportWallet"), const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_import)},
    {const_cast<char *>("nativeAddWalletAccounts"),
     const_cast<char *>("(J[B[B[II)J"),
     reinterpret_cast<void *>(native_add_accounts)},
    {const_cast<char *>("nativeAddNextWalletAccount"),
     const_cast<char *>("(J[B[BI)J"),
     reinterpret_cast<void *>(native_add_next_account)},
    {const_cast<char *>("nativeCopyPreparedMnemonic"),
     const_cast<char *>("(JJ)[B"),
     reinterpret_cast<void *>(native_copy_prepared)},
    {const_cast<char *>("nativeCommitPreparedWallet"),
     const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_commit_prepared)},
    {const_cast<char *>("nativeReleasePreparedWallet"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_prepared)},
    {const_cast<char *>("nativeDestroy"), const_cast<char *>("(J)V"),
     reinterpret_cast<void *>(native_destroy)},
    {const_cast<char *>("completeVaultStatus"), const_cast<char *>("(JJI)V"),
     reinterpret_cast<void *>(native_complete_vault_status)},
};

} // namespace

void throw_sdk(JNIEnv *env, citizensdk_error_code_t code,
               const char *fallback_message) {
  jclass code_class = env->FindClass("org/citizen/sdk/CitizenSdkErrorCode");
  jmethodID from =
      code_class == nullptr
          ? nullptr
          : env->GetStaticMethodID(code_class, "fromValue",
                                   "(I)Lorg/citizen/sdk/CitizenSdkErrorCode;");
  jobject code_value =
      from == nullptr ? nullptr
                      : env->CallStaticObjectMethod(code_class, from, code);
  jclass exception_class =
      env->FindClass("org/citizen/sdk/CitizenSdkException");
  jmethodID constructor =
      exception_class == nullptr
          ? nullptr
          : env->GetMethodID(exception_class, "<init>",
                             "(Lorg/citizen/sdk/CitizenSdkErrorCode;Ljava/lang/"
                             "String;Ljava/lang/Throwable;)V");
  jstring message = env->NewStringUTF(fallback_message);
  if (!env->ExceptionCheck() && constructor != nullptr &&
      code_value != nullptr && message != nullptr) {
    jobject exception = env->NewObject(exception_class, constructor, code_value,
                                       message, nullptr);
    if (exception != nullptr)
      env->Throw(static_cast<jthrowable>(exception));
  }
  if (!env->ExceptionCheck()) {
    jclass fallback = env->FindClass("java/lang/IllegalStateException");
    if (fallback != nullptr)
      env->ThrowNew(fallback, fallback_message);
  }
}

bool take_bytes(JNIEnv *env, jbyteArray source, std::vector<uint8_t> *out) {
  if (source == nullptr)
    return false;
  const jsize length = env->GetArrayLength(source);
  out->resize(static_cast<size_t>(length));
  if (length != 0) {
    env->GetByteArrayRegion(source, 0, length,
                            reinterpret_cast<jbyte *>(out->data()));
  }
  return !env->ExceptionCheck();
}

bool take_ints(JNIEnv *env, jintArray source, std::vector<uint32_t> *out) {
  if (source == nullptr)
    return false;
  const jsize length = env->GetArrayLength(source);
  if (length <= 0 || length > kMaxWalletAccountIndices) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet index list must contain 1..1989 items");
    return false;
  }
  std::vector<jint> values(static_cast<size_t>(length));
  env->GetIntArrayRegion(source, 0, length, values.data());
  if (env->ExceptionCheck())
    return false;
  out->reserve(values.size());
  std::unordered_set<jint> seen;
  seen.reserve(values.size());
  for (const jint value : values) {
    if (value < 1 || static_cast<uint32_t>(value) > kMaxWalletAccountIndex ||
        !seen.insert(value).second) {
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Wallet indices must be unique values in 1..19890604");
      return false;
    }
    out->push_back(static_cast<uint32_t>(value));
  }
  return true;
}

jbyteArray to_byte_array(JNIEnv *env, const std::vector<uint8_t> &bytes) {
  if (bytes.size() > static_cast<size_t>(std::numeric_limits<jsize>::max()))
    return nullptr;
  jbyteArray result = env->NewByteArray(static_cast<jsize>(bytes.size()));
  if (result != nullptr && !bytes.empty()) {
    env->SetByteArrayRegion(result, 0, static_cast<jsize>(bytes.size()),
                            reinterpret_cast<const jbyte *>(bytes.data()));
  }
  return result;
}

// 单项与批量只共享公开余额结构的编码，不在 JNI 计算或查询链状态。 / Only the code of the public balance structure is shared between single items and batches, and the status of the JNI calculation or query chain is not.

} // namespace citizen::sdk::jni

extern "C" JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *) {
  JNIEnv *env = nullptr;
  if (vm->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6) != JNI_OK)
    return JNI_ERR;
  jclass type = env->FindClass("org/citizen/sdk/Bindings");
  if (type == nullptr)
    return JNI_ERR;
  const jint result = env->RegisterNatives(
      type, citizen::sdk::jni::kMethods,
      static_cast<jint>(sizeof(citizen::sdk::jni::kMethods) /
                        sizeof(citizen::sdk::jni::kMethods[0])));
  env->DeleteLocalRef(type);
  return result == JNI_OK ? JNI_VERSION_1_6 : JNI_ERR;
}

// 公开同步纯值入口：只展平C参数，CC58、SCALE和事件校验仍由同一Core执行。
// 输入仅在调用期间借用；输出沿Core的空缓冲查询合同，不含终止NUL。
extern "C" JNIEXPORT int32_t citizensdk_cc58_encode_flat(
    const uint8_t *country, uint64_t country_size,
    const uint8_t *config, uint64_t config_size,
    const uint8_t *account, uint8_t *output, uint64_t capacity,
    uint64_t *required) {
  return citizensdk_cc58_encode({country, country_size}, {config, config_size},
      reinterpret_cast<const citizensdk_account_id_t *>(account), output,
      capacity, required);
}

extern "C" JNIEXPORT int32_t citizensdk_cc58_decode_flat(
    const uint8_t *country, uint64_t country_size,
    const uint8_t *config, uint64_t config_size,
    const uint8_t *address, uint64_t address_size, uint8_t *account) {
  return citizensdk_cc58_decode({country, country_size}, {config, config_size},
      {address, address_size}, reinterpret_cast<citizensdk_account_id_t *>(account));
}

extern "C" JNIEXPORT int32_t citizensdk_chain_codec_flat(
    const uint8_t *metadata, uint64_t metadata_size,
    const uint8_t *request, uint64_t request_size,
    uint8_t *output, uint64_t capacity, uint64_t *required) {
  return citizensdk_chain_codec({metadata, metadata_size}, {request, request_size},
      output, capacity, required);
}

extern "C" JNIEXPORT int32_t citizensdk_decode_system_events_flat(
    const uint8_t *metadata, uint64_t metadata_size,
    const uint8_t *events, uint64_t events_size,
    uint8_t *output, uint64_t capacity, uint64_t *required) {
  return citizensdk_decode_system_events({metadata, metadata_size}, {events, events_size},
      output, capacity, required);
}
