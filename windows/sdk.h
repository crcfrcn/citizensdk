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
