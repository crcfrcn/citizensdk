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
/* 官方NativeApi.postCObject；C++按同版Dart SDK头组装一个五整数数组。 / Official NativeApi.postCObject; C++ assembles a five-integer array according to the same version of Dart SDK header.
 * event_type=0为接收端终态；关闭的port返回false，无isolate回调指针。 / event_type=0 is the terminal state of the receiver; the closed port returns false, and there is no isolate callback pointer. */
struct _Dart_CObject;
typedef bool (*citizensdk_post_t)(int64_t,struct _Dart_CObject*);
typedef int8_t (*citizensdk_value_callback_t)(citizensdk_post_t,int64_t,uint32_t,uint64_t,uint64_t,uint64_t,uint64_t);
typedef citizensdk_error_code_t (*citizensdk_call_t)(void*);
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
