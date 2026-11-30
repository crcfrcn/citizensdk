// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

// 协调Linux安全存储、TPM和用户授权，按准确代际执行机密操作。 / Coordinate Linux security storage, TPM and user authorization, and perform confidential operations according to accurate generation.

#include "security.hpp"

#include "../../core/cpp/input.hpp"

namespace citizen_sdk::linux {

SecretVault::SecretVault(VaultStore &secure_store)
    : secure_store_(secure_store) {}

citizensdk_host_vault_availability_t SecretVault::availability() const noexcept {
  const TpmAvailability tpm = tpm_.availability();
  if (tpm == TpmAvailability::kUnsupported) {
    return CITIZENSDK_HOST_VAULT_UNSUPPORTED;
  }
  if (tpm == TpmAvailability::kUnavailable) {
    return CITIZENSDK_HOST_VAULT_UNAVAILABLE;
  }
  if (!user_auth_.available()) {
    return CITIZENSDK_HOST_VAULT_NO_STRONG_USER_AUTHENTICATION;
  }
  return CITIZENSDK_HOST_VAULT_AVAILABLE;
}

// 不持有代际锁等待用户；认证前后重新核对同一代际，退休时绝不恢复钥。 / Do not hold an intergenerational lock to wait for the user; recheck the same intergeneration before and after authentication, and never restore the key when retiring.
void SecretVault::authorize_add_accounts(uint64_t host_operation_id, const WalletKey &key,
    const std::array<uint8_t, 16> &operation_id) {
  require(host_operation_id != 0 && std::any_of(operation_id.begin(), operation_id.end(),
      [](uint8_t value) { return value != 0; }), CITIZENSDK_ERROR_INVALID_ARGUMENT, "追加认证身份无效");
  require(operations_.accept(host_operation_id), CITIZENSDK_ERROR_CONFLICT, "追加认证操作重复");
  try {
    require(has_wallet_kek(key), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet key is unavailable");
    const auto code = user_auth_.authorize_add_accounts(host_operation_id);
    require(code == CITIZENSDK_OK, code, "账户追加认证未完成");
    require(has_wallet_kek(key), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet key changed during authentication");
    operations_.finish(host_operation_id);
  } catch (...) { operations_.finish(host_operation_id); throw; }
}

void SecretVault::ensure_wallet_kek(
    uint64_t host_operation_id, const WalletKey &key, const std::array<uint8_t, 16> &operation_id) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  require(key.wallet_index == 0, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "only CitizenSDK wallet index 0 is supported");
  if (availability() != CITIZENSDK_HOST_VAULT_AVAILABLE) {
    throw HostError(CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED,
                    "TPM 2.0 and a credential provider are required");
  }
  if (!secure_store_.ensure_generation(key, operation_id)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet generation is retired or owned by another operation");
  }
  if (const auto existing = secure_store_.load_vault_object(key)) {
    (void)tpm_.validate_key(*existing);
    if (!secure_store_.generation_owned_by(key, operation_id) ||
        !secure_store_.vault_object_is_active(key, *existing)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object is no longer owned by provisioning");
    }
    return;
  }
  AuthenticationResult authentication = user_auth_.create_vault_password(host_operation_id);
  if (authentication.code != CITIZENSDK_OK) {
    throw HostError(authentication.code,
                    "CitizenSDK device-vault password creation was cancelled");
  }
  if (!secure_store_.generation_owned_by(key, operation_id)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet generation was retired while authenticating");
  }
  VaultObject object = tpm_.create_key(authentication.password);
  authentication.password.clear();
  secure_store_.store_vault_object_if_owned(key, operation_id, object);
}

bool SecretVault::has_any_wallet_key(uint32_t wallet_index) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  return secure_store_.has_any_wallet_key(wallet_index);
}

bool SecretVault::has_wallet_kek(const WalletKey &key) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  if (!secure_store_.is_generation_active(key)) return false;
  const auto object = secure_store_.load_vault_object(key);
  if (!object) return false;
  if (!secure_store_.vault_object_is_active(key, *object)) return false;
  return tpm_.validate_key(*object);
}

Bytes SecretVault::wrap_dek(
    uint64_t host_operation_id, const WalletKey &key, const std::array<uint8_t, 16> &operation_id,
    const uint8_t plaintext_dek[32]) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  require(plaintext_dek != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "wallet DEK must be an exact Rust-owned 32-byte view");
  // 使用既有钥；缺失或退休时失败，不重新认证创建另一把钥。 / Use the existing key; fail when missing or retired, and create another key without re-authentication.
  (void)host_operation_id;
  require(key.wallet_index == 0 &&
              std::any_of(operation_id.begin(), operation_id.end(), [](uint8_t value) { return value != 0; }),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "wallet vault identity is invalid");
  if (!secure_store_.is_generation_active(key)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet generation is not active");
  }
  const auto object = secure_store_.load_vault_object(key);
  if (!object) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet TPM object is unavailable");
  }
  if (!secure_store_.vault_object_is_active(key, *object)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet TPM object is no longer active");
  }
  require(tpm_.validate_key(*object), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM key is unavailable");
  Bytes wrapped = tpm_.encrypt_dek(*object, plaintext_dek);
  require(secure_store_.vault_object_is_active(key, *object),
          CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object was retired while wrapping");
  return wrapped;
}

void SecretVault::unwrap_dek(uint64_t host_operation_id, const WalletKey &key,
                             const Bytes &wrapped_dek,
                             uint8_t plaintext_dek_out[32]) {
  require(plaintext_dek_out != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "wallet DEK output must be an exact Rust-owned 32-byte view");
  if (!operations_.accept(host_operation_id)) {
    throw HostError(CITIZENSDK_ERROR_CONFLICT,
                    "duplicate vault operation identity");
  }
  try {
    std::lock_guard<std::recursive_mutex> guard(generation_lock_);
    if (!secure_store_.is_generation_active(key)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet generation is retired");
    }
    const auto object = secure_store_.load_vault_object(key);
    if (!object) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object is unavailable");
    }
    AuthenticationResult authentication = user_auth_.unlock_vault_password(host_operation_id);
    if (authentication.code != CITIZENSDK_OK) {
      throw HostError(authentication.code,
                      "CitizenSDK device-vault unlock was cancelled");
    }
    // 宿主凭据等待期间可能发生退休或替换；取得字节后必须重新核对 / Host credentials may be retired or replaced while waiting; must be rechecked after obtaining bytes.
    // 持久墓碑及准确TPM对象身份，不能用已失效代际的凭据继续解密。 / Long-lasting tombstone and accurate TPM object identity cannot continue to decrypt with invalid intergenerational credentials.
    if (!secure_store_.vault_object_is_active(key, *object)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object was retired while authenticating");
    }
    tpm_.decrypt_dek(*object, wrapped_dek, authentication.password,
                     plaintext_dek_out);
    authentication.password.clear();
    if (!secure_store_.vault_object_is_active(key, *object)) {
      secure_zero(plaintext_dek_out, 32);
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object was retired while decrypting");
    }
    operations_.finish(host_operation_id);
  } catch (...) {
    secure_zero(plaintext_dek_out, 32);
    operations_.finish(host_operation_id);
    throw;
  }
}

void SecretVault::retire_wallet_kek(
    const WalletKey &key, const std::array<uint8_t, 16> &operation_id) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  // 墓碑是不可逆提交点。随后才移除 TPM 物理 blob，因此崩溃绝不能复活该代际。
  // The tombstone is the irreversible commit point. Physical TPM blobs are
  // removed only afterwards, so a crash can never resurrect the generation.
  secure_store_.retire_generation(key, operation_id);
  secure_store_.delete_vault_object(key);
}

bool SecretVault::idle() const noexcept { return operations_.empty() && user_auth_.idle(); }

citizensdk_error_code_t SecretVault::set_credential_provider(
    const citizensdk_credential_provider_v1_t *provider) {
  return user_auth_.configure(provider);
}
citizensdk_error_code_t SecretVault::respond_credential(
    uint64_t host_operation_id, citizensdk_bytes_view_t credential) {
  return user_auth_.respond(host_operation_id, credential);
}
citizensdk_error_code_t SecretVault::cancel_credential(uint64_t host_operation_id) {
  return user_auth_.cancel(host_operation_id);
}
void SecretVault::cancel_credentials() {
  user_auth_.cancel_all();
}

}  // namespace citizen_sdk::linux

// 调用TPM2系统接口管理硬件密钥、加密会话及OAEP封装。 / Call the TPM2 system interface to manage hardware keys, encryption sessions and OAEP packaging.


#include <algorithm>
#include <cstring>
#include <memory>
#include <utility>
#include <vector>
#include <openssl/evp.h>
#include <openssl/rand.h>
#include <sys/stat.h>
#include <tss2/tss2_esys.h>
#include <tss2/tss2_mu.h>
#include <tss2/tss2_rc.h>
#include <tss2/tss2_tcti_device.h>

namespace citizen_sdk::linux {

TpmErrorMapping map_tpm2_error(uint32_t response,
                              citizensdk_error_code_t mapped) noexcept {
  if (response == TSS2_RC_SUCCESS) return {CITIZENSDK_OK, false};

  // TPM2-TSS 4.1.3在tss2_common.h中以16..23为位定义层。 只有原始的TPM和资源管理器转发的TPM响应携带TPM 格式一选择器。 ESAPI/SYS/MU/TCTI/RESMGR错误属于不同的 数字域，即使它们的低位类似于TPM响应。
  // TPM2-TSS 4.1.3 defines the layer in bits 16..23 in tss2_common.h.
  // Only raw TPM and resource-manager-forwarded TPM responses carry TPM
  // format-one selectors. ESAPI/SYS/MU/TCTI/RESMGR errors belong to different
  // numeric domains, even when their low bits resemble a TPM response.
  const TSS2_RC layer = response & TSS2_RC_LAYER_MASK;
  if (layer != TSS2_TPM_RC_LAYER && layer != TSS2_RESMGR_TPM_RC_LAYER) {
    return {mapped, false};
  }
  TPM2_RC base = response & ~TSS2_RC_LAYER_MASK;
  if ((base & UINT32_C(0xffff0000)) != 0) return {mapped, false};
  if ((base & TPM2_RC_FMT1) != 0) {
    // Tss2_tpm2_types.h对外的句柄/会话/参数选择器进行编码 六位格式一错误编号。 保留格式位本身。
    // tss2_tpm2_types.h encodes the handle/session/parameter selectors outside
    // the six-bit format-one error number. Preserve the format bit itself.
    base &= static_cast<TPM2_RC>(TPM2_RC_FMT1 | UINT32_C(0x3f));
  }
  if (base == TPM2_RC_BAD_AUTH || base == TPM2_RC_AUTH_FAIL) {
    return {CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, false};
  }
  if (base == TPM2_RC_LOCKOUT) {
    return {CITIZENSDK_ERROR_UNAVAILABLE, true};
  }
  if (base == TPM2_RC_HANDLE || base == TPM2_RC_REFERENCE_H0) {
    return {CITIZENSDK_ERROR_KEY_INVALIDATED, false};
  }
  return {mapped, false};
}

namespace {

template <typename Function>
class ScopeExit final {
 public:
  explicit ScopeExit(Function function) : function_(std::move(function)) {}
  ScopeExit(const ScopeExit &) = delete;
  ~ScopeExit() noexcept { function_(); }
 private:
  Function function_;
};

template <typename Function>
ScopeExit<Function> on_exit(Function function) {
  return ScopeExit<Function>(std::move(function));
}

struct EsysDeleter final {
  template <typename T> void operator()(T *value) const noexcept { Esys_Free(value); }
};
template <typename T> using EsysPointer = std::unique_ptr<T, EsysDeleter>;

class EsysHandle final {
 public:
  EsysHandle() = default;
  EsysHandle(ESYS_CONTEXT *context, ESYS_TR handle)
      : context_(context), handle_(handle) {}
  EsysHandle(const EsysHandle &) = delete;
  EsysHandle &operator=(const EsysHandle &) = delete;
  EsysHandle(EsysHandle &&other) noexcept
      : context_(other.context_), handle_(other.handle_) { other.handle_ = ESYS_TR_NONE; }
  ~EsysHandle() { if (handle_ != ESYS_TR_NONE) Esys_FlushContext(context_, handle_); }
  ESYS_TR get() const noexcept { return handle_; }
  ESYS_TR release() noexcept { const ESYS_TR value = handle_; handle_ = ESYS_TR_NONE; return value; }
 private:
  ESYS_CONTEXT *context_{};
  ESYS_TR handle_{ESYS_TR_NONE};
};

class TpmContext final {
 public:
  TpmContext() {
    const char *device = nullptr;
    struct stat status {};
    if (::lstat("/dev/tpmrm0", &status) == 0 && S_ISCHR(status.st_mode)) {
      device = "/dev/tpmrm0";
    } else if (::lstat("/dev/tpm0", &status) == 0 && S_ISCHR(status.st_mode)) {
      device = "/dev/tpm0";
    } else {
      throw HostError(CITIZENSDK_ERROR_UNSUPPORTED,
                      "TPM 2.0 device is not present");
    }
    std::size_t bytes = 0;
    TSS2_RC code = Tss2_Tcti_Device_Init(nullptr, &bytes, device);
    if (code != TSS2_RC_SUCCESS || bytes == 0) {
      throw HostError(CITIZENSDK_ERROR_UNAVAILABLE,
                      "TPM 2.0 device transport is unavailable");
    }
    storage_.resize(bytes);
    tcti_ = reinterpret_cast<TSS2_TCTI_CONTEXT *>(storage_.data());
    code = Tss2_Tcti_Device_Init(tcti_, &bytes, device);
    if (code != TSS2_RC_SUCCESS) {
      tcti_ = nullptr;
      throw HostError(CITIZENSDK_ERROR_UNAVAILABLE,
                      "TPM 2.0 device transport initialization failed");
    }
    tcti_initialized_ = true;
    if (Esys_Initialize(&esys_, tcti_, nullptr) != TSS2_RC_SUCCESS) {
      if (esys_ != nullptr) Esys_Finalize(&esys_);
      esys_ = nullptr;
      Tss2_Tcti_Finalize(tcti_);
      tcti_initialized_ = false;
      tcti_ = nullptr;
      throw HostError(CITIZENSDK_ERROR_UNAVAILABLE,
                      "TPM 2.0 ESAPI initialization failed");
    }
    esys_initialized_ = true;
  }
  TpmContext(const TpmContext &) = delete;
  TpmContext &operator=(const TpmContext &) = delete;
  ~TpmContext() {
    if (esys_initialized_) Esys_Finalize(&esys_);
    if (tcti_initialized_) Tss2_Tcti_Finalize(tcti_);
    secure_zero(storage_.data(), storage_.size());
  }
  ESYS_CONTEXT *get() const noexcept { return esys_; }

 private:
  std::vector<uint8_t> storage_;
  TSS2_TCTI_CONTEXT *tcti_{};
  ESYS_CONTEXT *esys_{};
  bool tcti_initialized_{false};
  bool esys_initialized_{false};
};

void check(TSS2_RC code, citizensdk_error_code_t mapped, const char *message) {
  if (code == TSS2_RC_SUCCESS) return;
  const TpmErrorMapping result = map_tpm2_error(code, mapped);
  throw HostError(result.code, result.dictionary_attack_lockout
                                  ? "TPM dictionary-attack lockout is active"
                                  : message);
}

TPM2B_PUBLIC primary_template() {
  TPM2B_PUBLIC value{};
  value.publicArea.type = TPM2_ALG_RSA;
  value.publicArea.nameAlg = TPM2_ALG_SHA256;
  value.publicArea.objectAttributes =
      TPMA_OBJECT_RESTRICTED | TPMA_OBJECT_DECRYPT | TPMA_OBJECT_FIXEDTPM |
      TPMA_OBJECT_FIXEDPARENT | TPMA_OBJECT_SENSITIVEDATAORIGIN |
      TPMA_OBJECT_USERWITHAUTH;
  value.publicArea.parameters.rsaDetail.symmetric.algorithm = TPM2_ALG_AES;
  value.publicArea.parameters.rsaDetail.symmetric.keyBits.aes = 128;
  value.publicArea.parameters.rsaDetail.symmetric.mode.aes = TPM2_ALG_CFB;
  value.publicArea.parameters.rsaDetail.scheme.scheme = TPM2_ALG_NULL;
  value.publicArea.parameters.rsaDetail.keyBits = 2048;
  value.publicArea.parameters.rsaDetail.exponent = 0;
  return value;
}

TPM2B_PUBLIC child_template() {
  TPM2B_PUBLIC value{};
  value.publicArea.type = TPM2_ALG_RSA;
  value.publicArea.nameAlg = TPM2_ALG_SHA256;
  value.publicArea.objectAttributes =
      TPMA_OBJECT_DECRYPT | TPMA_OBJECT_FIXEDTPM | TPMA_OBJECT_FIXEDPARENT |
      TPMA_OBJECT_SENSITIVEDATAORIGIN | TPMA_OBJECT_USERWITHAUTH;
  value.publicArea.parameters.rsaDetail.symmetric.algorithm = TPM2_ALG_NULL;
  value.publicArea.parameters.rsaDetail.scheme.scheme = TPM2_ALG_NULL;
  value.publicArea.parameters.rsaDetail.keyBits = 2048;
  value.publicArea.parameters.rsaDetail.exponent = 0;
  return value;
}

void validate_public_template(const TPM2B_PUBLIC &actual,
                              const TPM2B_PUBLIC &expected,
                              bool require_unique,
                              citizensdk_error_code_t code,
                              const char *message) {
  const TPMT_PUBLIC &value = actual.publicArea;
  const TPMT_PUBLIC &contract = expected.publicArea;
  require(actual.size > 0 && actual.size <= sizeof(actual.publicArea) &&
              value.type == contract.type &&
              value.nameAlg == contract.nameAlg &&
              value.objectAttributes == contract.objectAttributes &&
              value.authPolicy.size == 0 &&
              value.parameters.rsaDetail.symmetric.algorithm ==
                  contract.parameters.rsaDetail.symmetric.algorithm &&
              value.parameters.rsaDetail.symmetric.keyBits.aes ==
                  contract.parameters.rsaDetail.symmetric.keyBits.aes &&
              value.parameters.rsaDetail.symmetric.mode.aes ==
                  contract.parameters.rsaDetail.symmetric.mode.aes &&
              value.parameters.rsaDetail.scheme.scheme ==
                  contract.parameters.rsaDetail.scheme.scheme &&
              value.parameters.rsaDetail.keyBits ==
                  contract.parameters.rsaDetail.keyBits &&
              value.parameters.rsaDetail.exponent ==
                  contract.parameters.rsaDetail.exponent &&
              value.unique.rsa.size <= sizeof(value.unique.rsa.buffer) &&
              (!require_unique || value.unique.rsa.size == 256),
          code, message);
}

uint32_t read_tpm_property(ESYS_CONTEXT *context, uint32_t property) {
  TPMS_CAPABILITY_DATA *capability = nullptr;
  TPMI_YES_NO more = TPM2_NO;
  const TSS2_RC result = Esys_GetCapability(
      context, ESYS_TR_NONE, ESYS_TR_NONE, ESYS_TR_NONE,
      TPM2_CAP_TPM_PROPERTIES, property, 1, &more, &capability);
  EsysPointer<TPMS_CAPABILITY_DATA> owner(capability);
  check(result, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM security properties could not be queried");
  require(capability != nullptr &&
              capability->data.tpmProperties.count == 1 &&
              capability->data.tpmProperties.count <=
                  sizeof(capability->data.tpmProperties.tpmProperty) /
                      sizeof(capability->data.tpmProperties.tpmProperty[0]) &&
              capability->data.tpmProperties.tpmProperty[0].property == property,
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM security property response is malformed");
  return capability->data.tpmProperties.tpmProperty[0].value;
}

void require_tpm_security_state(ESYS_CONTEXT *context) {
  // TPM 2.0 Library Specification 中的 TPMA_PERMANENT.ownerAuthSet（第 0 位）。CitizenSDK 创建临时 primary 时刻意使用空的 owner 授权；因此平台管理的非空 owner auth 无法满足此 Host 实现，绝不能报告就绪。
  // TPM 2.0 Library Specification, TPMA_PERMANENT.ownerAuthSet (bit 0).
  // CitizenSDK deliberately uses an empty owner authorization when creating
  // its transient primary. A platform-managed non-empty owner auth therefore
  // cannot satisfy this Host implementation and must not be reported ready.
  constexpr uint32_t kOwnerAuthSet = uint32_t{1} << 0;
  // TPM 2.0库规范，TPMA_PERMANENT.inLockout（位9）。 / TPM 2.0 Library Specification, TPMA_PERMANENT.inLockout (bit 9).
  constexpr uint32_t kPermanentInLockout = uint32_t{1} << 9;
  // TPM 2.0库规范，TPMA_STARTUP_CLEAR.shEnable（位1）。 / TPM 2.0 Library Specification, TPMA_STARTUP_CLEAR.shEnable (bit 1).
  constexpr uint32_t kStorageHierarchyEnabled = uint32_t{1} << 1;
  const uint32_t permanent = read_tpm_property(context, TPM2_PT_PERMANENT);
  const uint32_t startup_clear =
      read_tpm_property(context, TPM2_PT_STARTUP_CLEAR);
  const uint32_t failures = read_tpm_property(context, TPM2_PT_LOCKOUT_COUNTER);
  const uint32_t maximum = read_tpm_property(context, TPM2_PT_MAX_AUTH_FAIL);
  const uint32_t interval = read_tpm_property(context, TPM2_PT_LOCKOUT_INTERVAL);
  const uint32_t recovery = read_tpm_property(context, TPM2_PT_LOCKOUT_RECOVERY);
  require((permanent & kOwnerAuthSet) == 0 &&
              (permanent & kPermanentInLockout) == 0 &&
              (startup_clear & kStorageHierarchyEnabled) != 0 && maximum > 0 &&
              failures < maximum && interval > 0 && recovery > 0,
          CITIZENSDK_ERROR_UNAVAILABLE,
          "TPM owner authorization, storage hierarchy, or dictionary-attack state is incompatible");

  const TPM2B_PUBLIC primary = primary_template();
  TPMT_PUBLIC_PARMS primary_parameters{};
  primary_parameters.type = TPM2_ALG_RSA;
  primary_parameters.parameters.rsaDetail =
      primary.publicArea.parameters.rsaDetail;
  check(Esys_TestParms(context, ESYS_TR_NONE, ESYS_TR_NONE, ESYS_TR_NONE,
                       &primary_parameters),
        CITIZENSDK_ERROR_UNSUPPORTED,
        "TPM does not support the required RSA-2048/AES-128-CFB primary");

  const TPM2B_PUBLIC child = child_template();
  TPMT_PUBLIC_PARMS oaep_parameters{};
  oaep_parameters.type = TPM2_ALG_RSA;
  oaep_parameters.parameters.rsaDetail =
      child.publicArea.parameters.rsaDetail;
  oaep_parameters.parameters.rsaDetail.scheme.scheme = TPM2_ALG_OAEP;
  oaep_parameters.parameters.rsaDetail.scheme.details.oaep.hashAlg =
      TPM2_ALG_SHA256;
  check(Esys_TestParms(context, ESYS_TR_NONE, ESYS_TR_NONE, ESYS_TR_NONE,
                       &oaep_parameters),
        CITIZENSDK_ERROR_UNSUPPORTED,
        "TPM does not support the required RSA-2048/OAEP-SHA256 wrapping parameters");
}

ESYS_TR create_primary(ESYS_CONTEXT *context) {
  TPM2B_SENSITIVE_CREATE sensitive{};
  TPM2B_PUBLIC public_area = primary_template();
  TPM2B_DATA outside{};
  TPML_PCR_SELECTION pcr{};
  ESYS_TR handle = ESYS_TR_NONE;
  TPM2B_PUBLIC *created_public = nullptr;
  TPM2B_CREATION_DATA *creation = nullptr;
  TPM2B_DIGEST *hash = nullptr;
  TPMT_TK_CREATION *ticket = nullptr;
  // owner 授权刻意为空，此处 ESYS_TR_PASSWORD 不携带密码或钱包材料。每个携带子对象认证或秘密参数的命令，都使用下面带盐且加密的 HMAC 会话。
  // Owner authorization is deliberately empty. ESYS_TR_PASSWORD here carries
  // no password or wallet material; every command that carries child auth or
  // secret parameters uses the salted encrypted HMAC session below.
  const TSS2_RC code = Esys_CreatePrimary(
      context, ESYS_TR_RH_OWNER, ESYS_TR_PASSWORD, ESYS_TR_NONE, ESYS_TR_NONE,
      &sensitive, &public_area, &outside, &pcr, &handle, &created_public,
      &creation, &hash, &ticket);
  EsysPointer<TPM2B_PUBLIC> created_public_owner(created_public);
  EsysPointer<TPM2B_CREATION_DATA> creation_owner(creation);
  EsysPointer<TPM2B_DIGEST> hash_owner(hash);
  EsysPointer<TPMT_TK_CREATION> ticket_owner(ticket);
  EsysHandle handle_owner(context, handle);
  check(code,
        CITIZENSDK_ERROR_UNAVAILABLE, "TPM primary-key creation failed");
  require(handle != ESYS_TR_NONE && created_public != nullptr &&
              created_public->size > 0 &&
              created_public->size <= sizeof(created_public->publicArea) &&
              creation != nullptr && hash != nullptr && ticket != nullptr,
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM primary-key creation returned incomplete output");
  validate_public_template(*created_public, public_area, true,
                           CITIZENSDK_ERROR_INTEGRITY,
                           "TPM primary-key template differs from contract");
  return handle_owner.release();
}

ESYS_TR start_encrypted_session(ESYS_CONTEXT *context, ESYS_TR primary) {
  TPM2B_NONCE nonce{};
  nonce.size = 32;
  if (RAND_bytes(nonce.buffer, static_cast<int>(nonce.size)) != 1) {
    throw HostError(CITIZENSDK_ERROR_INTERNAL,
                    "CitizenSDK session nonce generation failed");
  }
  TPMT_SYM_DEF symmetric{};
  symmetric.algorithm = TPM2_ALG_AES;
  symmetric.keyBits.aes = 128;
  symmetric.mode.aes = TPM2_ALG_CFB;
  ESYS_TR session = ESYS_TR_NONE;
  const TSS2_RC start_code = Esys_StartAuthSession(context, primary,
                              ESYS_TR_NONE, ESYS_TR_NONE,
                              ESYS_TR_NONE, ESYS_TR_NONE, &nonce,
                              TPM2_SE_HMAC, &symmetric, TPM2_ALG_SHA256,
                              &session);
  EsysHandle session_owner(context, session);
  check(start_code,
        CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM encrypted authorization session could not start");
  require(session != ESYS_TR_NONE, CITIZENSDK_ERROR_INTEGRITY,
          "TPM encrypted authorization session returned no handle");
  check(Esys_TRSess_SetAttributes(
            context, session,
            TPMA_SESSION_CONTINUESESSION | TPMA_SESSION_DECRYPT |
                TPMA_SESSION_ENCRYPT,
            TPMA_SESSION_CONTINUESESSION | TPMA_SESSION_DECRYPT |
                TPMA_SESSION_ENCRYPT),
        CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM encrypted authorization session could not be configured");
  return session_owner.release();
}

template <typename T>
Bytes marshal(const T &value,
              TSS2_RC (*function)(const T *, uint8_t *, std::size_t,
                                  std::size_t *)) {
  Bytes bytes(sizeof(T) + 16);
  std::size_t offset = 0;
  check(function(&value, bytes.data(), bytes.size(), &offset),
        CITIZENSDK_ERROR_INTERNAL, "TPM object serialization failed");
  bytes.resize(offset);
  return bytes;
}

TPM2B_PUBLIC unmarshal_public(const Bytes &bytes) {
  TPM2B_PUBLIC value{};
  std::size_t offset = 0;
  check(Tss2_MU_TPM2B_PUBLIC_Unmarshal(bytes.data(), bytes.size(), &offset,
                                      &value),
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM public object is malformed");
  require(offset == bytes.size(), CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM public object contains trailing data");
  validate_public_template(value, child_template(), true,
                           CITIZENSDK_ERROR_KEY_INVALIDATED,
                           "TPM wallet-key public template differs from contract");
  return value;
}

TPM2B_PRIVATE unmarshal_private(const Bytes &bytes) {
  TPM2B_PRIVATE value{};
  std::size_t offset = 0;
  check(Tss2_MU_TPM2B_PRIVATE_Unmarshal(bytes.data(), bytes.size(), &offset,
                                       &value),
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM private object is malformed");
  require(offset == bytes.size() && value.size > 0 &&
              value.size <= sizeof(value.buffer),
          CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM private object length or trailing data is invalid");
  return value;
}

ESYS_TR load_child(ESYS_CONTEXT *context, ESYS_TR primary, ESYS_TR session,
                   const VaultObject &object) {
  TPM2B_PUBLIC public_blob = unmarshal_public(object.public_blob);
  TPM2B_PRIVATE private_blob = unmarshal_private(object.private_blob);
  ESYS_TR child = ESYS_TR_NONE;
  const TSS2_RC load_code = Esys_Load(context, primary, session, ESYS_TR_NONE,
                  ESYS_TR_NONE, &private_blob, &public_blob, &child);
  EsysHandle child_owner(context, child);
  check(load_code,
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM wallet key could not be loaded");
  require(child != ESYS_TR_NONE, CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM wallet key load returned no object handle");
  TPM2B_NAME *name = nullptr;
  const TSS2_RC name_code = Esys_TR_GetName(context, child, &name);
  EsysPointer<TPM2B_NAME> name_owner(name);
  check(name_code,
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM wallet key name is unavailable");
  require(name != nullptr && name->size > 0 &&
              name->size <= sizeof(name->name),
          CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM wallet key name output is empty");
  const bool equal = name != nullptr && object.name.size() == name->size &&
      std::equal(object.name.begin(), object.name.end(), name->name);
  if (!equal) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "TPM wallet key identity does not match secure state");
  }
  return child_owner.release();
}

}  // namespace

TpmAvailability Tpm2::availability() const noexcept {
  try {
    TpmContext context;
    // 安全状态检查包括对准确 primary 与 OAEP 参数组合执行 TPM2_TestParms。该命令才是权威就绪探测；只枚举部分或分页算法名称，无法证明所需 RSA 密钥长度、对称模式与 OAEP 哈希组合受支持。
    // Security-state checks include TPM2_TestParms for the exact primary and
    // OAEP parameter sets. That command is the authoritative readiness probe;
    // a partial/paginated algorithm-name enumeration cannot prove support for
    // the required RSA key size, symmetric mode, and OAEP hash combination.
    require_tpm_security_state(context.get());
    return TpmAvailability::kAvailable;
  } catch (const HostError &error) {
    return error.code() == CITIZENSDK_ERROR_UNSUPPORTED
               ? TpmAvailability::kUnsupported
               : TpmAvailability::kUnavailable;
  } catch (...) {
    return TpmAvailability::kUnavailable;
  }
}

SensitiveBytes Tpm2::derive_auth(const SensitiveBytes &password,
                                  const Bytes &salt) {
  require(!password.empty() && salt.size() == 16,
          CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "TPM wallet authentication input is malformed");
  SensitiveBytes auth(32);
  if (PKCS5_PBKDF2_HMAC(
          reinterpret_cast<const char *>(password.data()),
          static_cast<int>(password.size()), salt.data(),
          static_cast<int>(salt.size()), 600000, EVP_sha256(),
          static_cast<int>(auth.size()), auth.data()) != 1) {
    throw HostError(CITIZENSDK_ERROR_INTERNAL,
                    "TPM wallet authentication derivation failed");
  }
  return auth;
}

VaultObject Tpm2::create_key(const SensitiveBytes &password) const {
  Bytes salt(16);
  if (RAND_bytes(salt.data(), static_cast<int>(salt.size())) != 1) {
    throw HostError(CITIZENSDK_ERROR_INTERNAL,
                    "TPM wallet authentication salt generation failed");
  }
  SensitiveBytes auth = derive_auth(password, salt);
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  EsysHandle session(context.get(),
                     start_encrypted_session(context.get(), primary.get()));
  TPM2B_SENSITIVE_CREATE sensitive{};
  auto clear_sensitive = on_exit([&] {
    secure_zero(&sensitive, sizeof(sensitive));
  });
  sensitive.sensitive.userAuth.size = static_cast<uint16_t>(auth.size());
  std::memcpy(sensitive.sensitive.userAuth.buffer, auth.data(), auth.size());
  TPM2B_PUBLIC public_template = child_template();
  TPM2B_DATA outside{};
  TPML_PCR_SELECTION pcr{};
  TPM2B_PRIVATE *private_blob = nullptr;
  TPM2B_PUBLIC *public_blob = nullptr;
  TPM2B_CREATION_DATA *creation = nullptr;
  TPM2B_DIGEST *hash = nullptr;
  TPMT_TK_CREATION *ticket = nullptr;
  const TSS2_RC create_code = Esys_Create(
      context.get(), primary.get(), session.get(), ESYS_TR_NONE,
      ESYS_TR_NONE, &sensitive, &public_template, &outside, &pcr,
      &private_blob, &public_blob, &creation, &hash, &ticket);
  EsysPointer<TPM2B_PRIVATE> private_owner(private_blob);
  EsysPointer<TPM2B_PUBLIC> public_owner(public_blob);
  EsysPointer<TPM2B_CREATION_DATA> creation_owner(creation);
  EsysPointer<TPM2B_DIGEST> hash_owner(hash);
  EsysPointer<TPMT_TK_CREATION> ticket_owner(ticket);
  check(create_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet key creation failed");
  require(private_blob != nullptr && private_blob->size > 0 &&
              private_blob->size <= sizeof(private_blob->buffer) &&
              public_blob != nullptr && public_blob->size > 0 &&
              public_blob->size <= sizeof(public_blob->publicArea) &&
              creation != nullptr && hash != nullptr && ticket != nullptr,
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet key creation returned incomplete output");
  validate_public_template(*public_blob, public_template, true,
                           CITIZENSDK_ERROR_INTEGRITY,
                           "TPM wallet-key template differs from contract");
  const Bytes private_bytes =
      marshal(*private_blob, Tss2_MU_TPM2B_PRIVATE_Marshal);
  const Bytes public_bytes =
      marshal(*public_blob, Tss2_MU_TPM2B_PUBLIC_Marshal);
  ESYS_TR child = ESYS_TR_NONE;
  const TSS2_RC load_code = Esys_Load(
      context.get(), primary.get(), session.get(), ESYS_TR_NONE,
      ESYS_TR_NONE, private_blob, public_blob, &child);
  EsysHandle child_owner(context.get(), child);
  check(load_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet key verification failed");
  require(child != ESYS_TR_NONE, CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet key verification returned no object handle");
  TPM2B_NAME *name = nullptr;
  const TSS2_RC name_code = Esys_TR_GetName(context.get(), child, &name);
  EsysPointer<TPM2B_NAME> name_owner(name);
  check(name_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet key name is unavailable");
  require(name != nullptr && name->size == 34 &&
              name->size <= sizeof(name->name),
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet key name output is not a SHA-256 object name");
  Bytes name_bytes(name->name, name->name + name->size);
  return {public_bytes, private_bytes, name_bytes, salt, {}};
}

bool Tpm2::validate_key(const VaultObject &object) const {
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  EsysHandle session(context.get(),
                     start_encrypted_session(context.get(), primary.get()));
  EsysHandle child(context.get(),
                   load_child(context.get(), primary.get(), session.get(), object));
  return child.get() != ESYS_TR_NONE;
}

Bytes Tpm2::encrypt_dek(const VaultObject &object,
                        const uint8_t plaintext_dek[32]) const {
  require(plaintext_dek != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "TPM plaintext DEK is missing");
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  EsysHandle session(context.get(),
                     start_encrypted_session(context.get(), primary.get()));
  EsysHandle child(context.get(),
                   load_child(context.get(), primary.get(), session.get(), object));
  TPM2B_PUBLIC_KEY_RSA message{};
  auto clear_message = on_exit([&] {
    secure_zero(&message, sizeof(message));
  });
  message.size = 32;
  std::memcpy(message.buffer, plaintext_dek, 32);
  TPMT_RSA_DECRYPT scheme{};
  scheme.scheme = TPM2_ALG_OAEP;
  scheme.details.oaep.hashAlg = TPM2_ALG_SHA256;
  TPM2B_DATA label{};
  TPM2B_PUBLIC_KEY_RSA *cipher = nullptr;
  const TSS2_RC encrypt_code = Esys_RSA_Encrypt(
      context.get(), child.get(), session.get(), ESYS_TR_NONE, ESYS_TR_NONE,
      &message, &scheme, &label, &cipher);
  EsysPointer<TPM2B_PUBLIC_KEY_RSA> cipher_owner(cipher);
  check(encrypt_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet DEK wrapping failed");
  require(cipher != nullptr && cipher->size > 0 &&
              cipher->size <= sizeof(cipher->buffer),
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet DEK wrapping returned malformed output");
  Bytes result(cipher->buffer, cipher->buffer + cipher->size);
  return result;
}

void Tpm2::decrypt_dek(const VaultObject &object, const Bytes &wrapped_dek,
                       const SensitiveBytes &password,
                       uint8_t plaintext_dek_out[32]) const {
  if (plaintext_dek_out != nullptr) secure_zero(plaintext_dek_out, 32);
  require(plaintext_dek_out != nullptr && !wrapped_dek.empty() &&
              wrapped_dek.size() <=
                  sizeof(((TPM2B_PUBLIC_KEY_RSA *)nullptr)->buffer),
          CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "TPM wrapped DEK is malformed");
  SensitiveBytes auth = derive_auth(password, object.auth_salt);
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  try {
    EsysHandle session(context.get(),
                       start_encrypted_session(context.get(), primary.get()));
    EsysHandle child(context.get(),
                     load_child(context.get(), primary.get(), session.get(), object));
    TPM2B_AUTH authorization{};
    auto clear_authorization = on_exit([&] {
      secure_zero(&authorization, sizeof(authorization));
    });
    authorization.size = static_cast<uint16_t>(auth.size());
    std::memcpy(authorization.buffer, auth.data(), auth.size());
    check(Esys_TR_SetAuth(context.get(), child.get(), &authorization),
          CITIZENSDK_ERROR_UNAVAILABLE,
          "TPM wallet key authorization could not be installed");
    auto clear_esys_authorization = on_exit([&] {
      TPM2B_AUTH empty{};
      (void)Esys_TR_SetAuth(context.get(), child.get(), &empty);
      secure_zero(&empty, sizeof(empty));
    });
    TPM2B_PUBLIC_KEY_RSA cipher{};
    auto clear_cipher = on_exit([&] { secure_zero(&cipher, sizeof(cipher)); });
    cipher.size = static_cast<uint16_t>(wrapped_dek.size());
    std::memcpy(cipher.buffer, wrapped_dek.data(), wrapped_dek.size());
    TPMT_RSA_DECRYPT scheme{};
    scheme.scheme = TPM2_ALG_OAEP;
    scheme.details.oaep.hashAlg = TPM2_ALG_SHA256;
    TPM2B_DATA label{};
    TPM2B_PUBLIC_KEY_RSA *message = nullptr;
    const TSS2_RC decrypt_code = Esys_RSA_Decrypt(
        context.get(), child.get(), session.get(), ESYS_TR_NONE, ESYS_TR_NONE,
        &cipher, &scheme, &label, &message);
    auto clear_decrypted = on_exit([&] {
      if (message != nullptr) {
        secure_zero(message, sizeof(*message));
        Esys_Free(message);
      }
    });
    check(decrypt_code,
          CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM wallet DEK unwrapping failed");
    if (message == nullptr || message->size != 32) {
      throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                      "TPM unwrapped DEK length is invalid");
    }
    std::memcpy(plaintext_dek_out, message->buffer, 32);
  } catch (...) {
    secure_zero(plaintext_dek_out, 32);
    throw;
  }
}

}  // namespace citizen_sdk::linux

// 管理Linux设备凭据和生物认证回调，保持真实完成与取消所有权。 / Manage Linux device credentials and bio-authentication callbacks to maintain true completion and cancel ownership.


#include <chrono>
#include <thread>
#include <gio/gio.h>

namespace citizen_sdk::linux {
namespace {
// 凭据是实际UTF-8字节，不是授权布尔值；拒绝截断、过长、代理项及非最短编码。 / Credentials is the actual UTF-8 bytes, not authorized Boolean values; reject truncation, overlon, proxy and non-shortest coding.
// 此处只校验设备金库凭据边界，不复制Rust的BIP39派生密码规则。 / Only check the credentials boundary of the device vault here, and do not copy Rust's BIP39 derived password rules.
bool valid_credential(citizensdk_bytes_view_t value) noexcept {
  if (value.data == nullptr || value.len < 12 ||
      value.len > input_limits::kMaximumUnlockPasswordBytes) return false;
  for (uint64_t i = 0; i < value.len;) {
    const uint8_t first = value.data[i++];
    if (first == 0) return false;
    if (first < 0x80) continue;
    uint32_t code = 0, minimum = 0;
    unsigned count = 0;
    if (first >= 0xc2 && first <= 0xdf) { code = first & 31; count = 1; minimum = 0x80; }
    else if (first >= 0xe0 && first <= 0xef) { code = first & 15; count = 2; minimum = 0x800; }
    else if (first >= 0xf0 && first <= 0xf4) { code = first & 7; count = 3; minimum = 0x10000; }
    else return false;
    if (value.len - i < count) return false;
    while (count-- != 0) {
      const uint8_t next = value.data[i++];
      if ((next & 0xc0) != 0x80) return false;
      code = (code << 6) | (next & 63);
    }
    if (code < minimum || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff)) return false;
  }
  return true;
}
}  // namespace

citizensdk_error_code_t UserAuth::configure(const citizensdk_credential_provider_v1_t *provider) {
  if (provider != nullptr && (provider->struct_size != sizeof(*provider) ||
      provider->abi_version != CITIZENSDK_ABI_VERSION || provider->request == nullptr || provider->cancel == nullptr ||
      provider->retain == nullptr || provider->release == nullptr || provider->idle == nullptr))
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  std::shared_ptr<Provider> previous;
  {
    std::lock_guard<std::recursive_mutex> callbacks(callback_lock_);
    std::lock_guard<std::mutex> guard(lock_);
    if ((!pending_.empty() || !biometric_.empty()) || (provider_ && provider_->value.idle(provider_->value.context) != 1))
      return CITIZENSDK_ERROR_BUSY;
    auto next = provider == nullptr ? std::shared_ptr<Provider>() : std::make_shared<Provider>(*provider);
    previous = std::move(provider_);
    provider_ = std::move(next);
  }
  // context的释放不在凭据锁下，且所有快照共同持有它至最后一个回调退出。 / The release of context is not under the credentials lock, and all snapshots hold it together until the last callback exits.
  previous.reset();
  return CITIZENSDK_OK;
}

bool UserAuth::available() const noexcept {
  try { std::lock_guard<std::mutex> guard(lock_); return provider_ != nullptr; }
  catch (...) { return false; }
}
bool UserAuth::idle() const noexcept {
  try {
    std::shared_ptr<Provider> provider;
    {
      std::lock_guard<std::mutex> guard(lock_);
      if ((!pending_.empty() || !biometric_.empty())) return false;
      provider = provider_;
    }
    // 不能持有callback_lock_：request可能同步回Host回包， / Can't hold callback_lock_: request may be synchronized back to Host back package,
    // 而关闭线程正持Host锁查询idle；反向取锁会相互等待。 / And the closed thread is holding the Host lock to query the idle; the reverse lock will wait for each other.
    return !provider || provider->value.idle(provider->value.context) == 1;
  } catch (...) { return false; }
}

// fprintd只验证当前登录用户的已登记指纹；不登记、不读取模板，也不使用密码代替。 / Fprintd only verifies the registered fingerprints of the current logged-in user; it does not register, does not read the template, and does not use a password instead.
citizensdk_error_code_t UserAuth::authorize_add_accounts(uint64_t host_operation_id) {
  if (host_operation_id == 0) return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  auto cancelled = std::make_shared<std::atomic_bool>(false);
  {
    std::lock_guard<std::mutex> guard(lock_);
    if (!biometric_.emplace(host_operation_id, cancelled).second) return CITIZENSDK_ERROR_CONFLICT;
  }
  struct Registration {
    UserAuth *owner; uint64_t id;
    ~Registration() { std::lock_guard<std::mutex> guard(owner->lock_); owner->biometric_.erase(id); }
  } registration{this, host_operation_id};
  GError *error = nullptr;
  gchar *address = g_dbus_address_get_for_bus_sync(G_BUS_TYPE_SYSTEM, nullptr, &error);
  if (error) g_error_free(error);
  if (!address) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  error = nullptr;
  // 独占连接确保异常退出后Claim随连接释放，不影响其他SDK请求或宿主总线。 / The exclusive connection ensures that the Claim is released with the connection after the abnormal exit, and does not affect other SDK requests or host bus.
  auto *connection = g_dbus_connection_new_for_address_sync(address,
      static_cast<GDBusConnectionFlags>(G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT |
                                       G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION),
      nullptr, nullptr, &error);
  g_free(address);
  if (error) g_error_free(error);
  if (!connection) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  struct Connection {
    GDBusConnection *value;
    ~Connection() { g_dbus_connection_close_sync(value, nullptr, nullptr); g_object_unref(value); }
  } connection_owner{connection};
  auto call = [&](const char *path, const char *interface, const char *method, GVariant *arguments) {
    return g_dbus_connection_call_sync(connection, "net.reactivated.Fprint", path, interface,
        method, arguments, nullptr, G_DBUS_CALL_FLAGS_NONE, 5000, nullptr, nullptr);
  };
  GVariant *device = call("/net/reactivated/Fprint/Manager", "net.reactivated.Fprint.Manager", "GetDefaultDevice", nullptr);
  if (!device) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  const gchar *raw_path = nullptr;
  g_variant_get(device, "(&o)", &raw_path);
  const std::string path(raw_path);
  g_variant_unref(device);
  constexpr const char *interface = "net.reactivated.Fprint.Device";
  GVariant *claimed = call(path.c_str(), interface, "Claim", g_variant_new("(s)", ""));
  if (!claimed) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  g_variant_unref(claimed);
  auto *context = g_main_context_new();
  g_main_context_push_thread_default(context);
  struct Result { bool done{false}; bool matched{false}; } result;
  const guint subscription = g_dbus_connection_signal_subscribe(connection,
      "net.reactivated.Fprint", interface, "VerifyStatus", path.c_str(), nullptr,
      G_DBUS_SIGNAL_FLAGS_NONE,
      [](GDBusConnection *, const gchar *, const gchar *, const gchar *, const gchar *, GVariant *parameters, gpointer data) {
        auto &state = *static_cast<Result *>(data);
        if (state.done || !g_variant_is_of_type(parameters, G_VARIANT_TYPE("(sb)"))) return;
        const gchar *status = nullptr; gboolean done = FALSE;
        g_variant_get(parameters, "(&sb)", &status, &done);
        if (done) { state.matched = std::strcmp(status, "verify-match") == 0; state.done = true; }
      }, &result, nullptr);
  GVariant *started = cancelled->load() ? nullptr :
      call(path.c_str(), interface, "VerifyStart", g_variant_new("(s)", "any"));
  const bool accepted = started != nullptr;
  if (started) g_variant_unref(started);
  const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(60);
  while (accepted && !result.done && !cancelled->load() && !g_dbus_connection_is_closed(connection) &&
         std::chrono::steady_clock::now() < deadline) {
    while (g_main_context_iteration(context, FALSE)) {}
    if (!result.done) std::this_thread::sleep_for(std::chrono::milliseconds(25));
  }
  g_dbus_connection_signal_unsubscribe(connection, subscription);
  // 停止及Release都要执行；认证成功从来不作为下一次请求的缓存。 / Stop and Release should be executed; successful authentication will never be used as a cache for the next request.
  if (accepted) { if (auto *stopped = call(path.c_str(), interface, "VerifyStop", nullptr)) g_variant_unref(stopped); }
  if (auto *released = call(path.c_str(), interface, "Release", nullptr)) g_variant_unref(released);
  while (g_main_context_iteration(context, FALSE)) {}
  g_main_context_pop_thread_default(context);
  g_main_context_unref(context);
  if (cancelled->load() || (accepted && !result.done)) return CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED;
  return accepted && result.done && result.matched ? CITIZENSDK_OK : CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
}

AuthenticationResult UserAuth::create_vault_password(uint64_t host_operation_id) {
  return request(1, host_operation_id);
}
AuthenticationResult UserAuth::unlock_vault_password(uint64_t host_operation_id) {
  return request(2, host_operation_id);
}

AuthenticationResult UserAuth::request(uint32_t key_purpose, uint64_t host_operation_id) {
  if (host_operation_id == 0) return {CITIZENSDK_ERROR_INVALID_ARGUMENT, {}};
  auto pending = std::make_shared<Pending>();
  {
    std::lock_guard<std::recursive_mutex> callbacks(callback_lock_);
    std::shared_ptr<Provider> provider;
    {
      std::lock_guard<std::mutex> guard(lock_);
      if (!provider_) return {CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, {}};
      if (!pending_.emplace(host_operation_id, pending).second)
        return {CITIZENSDK_ERROR_CONFLICT, {}};
      provider = provider_;
    }
    const citizensdk_credential_challenge_v1_t challenge{
        sizeof(citizensdk_credential_challenge_v1_t), CITIZENSDK_ABI_VERSION, host_operation_id, key_purpose, 0};
    try { provider->value.request(provider->value.context, &challenge); }
    catch (...) {
      // 异常不能留下等待者或已经同步交付的凭据。 / The exception cannot leave the waiting person or the credentials that have been delivered synchronously.
      cancel(host_operation_id);
    }
  }
  std::unique_lock<std::mutex> guard(lock_);
  pending->ready.wait(guard, [&] { return pending->done; });
  AuthenticationResult result = std::move(pending->result);
  pending_.erase(host_operation_id);
  return result;
}

citizensdk_error_code_t UserAuth::respond(
    uint64_t host_operation_id, citizensdk_bytes_view_t credential) {
  std::lock_guard<std::mutex> guard(lock_);
  const auto found = pending_.find(host_operation_id);
  if (found == pending_.end() || found->second->done) return CITIZENSDK_ERROR_INVALID_STATE;
  auto &pending = *found->second;
  const bool cancelled = credential.data == nullptr && credential.len == 0;
  if (!cancelled && !valid_credential(credential)) {
    pending.result.code = CITIZENSDK_ERROR_INVALID_ARGUMENT;
  } else if (cancelled) {
    pending.result.code = CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED;
  } else {
    try {
      pending.result.password = SensitiveBytes(credential.data, static_cast<std::size_t>(credential.len));
      pending.result.code = CITIZENSDK_OK;
    } catch (...) { pending.result.code = CITIZENSDK_ERROR_INTERNAL; }
  }
  pending.done = true;
  pending.ready.notify_all();
  return pending.result.code == CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED
      ? CITIZENSDK_OK : pending.result.code;
}

citizensdk_error_code_t UserAuth::cancel(uint64_t host_operation_id) {
  std::lock_guard<std::recursive_mutex> callbacks(callback_lock_);
  std::shared_ptr<Provider> provider;
  {
    std::lock_guard<std::mutex> guard(lock_);
    if (const auto biometric = biometric_.find(host_operation_id); biometric != biometric_.end()) {
      biometric->second->store(true);
      return CITIZENSDK_OK;
    }
    const auto found = pending_.find(host_operation_id);
    if (found == pending_.end()) return CITIZENSDK_ERROR_INVALID_STATE;
    // 撤销优先于尚未被工作线程领取的成功回包；迟到/重复回包不能恢复它。 / Revocation takes precedence over the successful return package that has not been received by the working thread; late/repeated return package cannot be restored.
    found->second->result.password.clear();
    found->second->result.code = CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED;
    found->second->done = true;
    found->second->ready.notify_all();
    provider = provider_;
  }
  try { if (provider) provider->value.cancel(provider->value.context, host_operation_id); }
  catch (...) {}  // 宿主UI取消异常不得重新开放凭据交付。 / The host UI cancels the abnormality and must not reopen the credentials delivery.
  return CITIZENSDK_OK;
}

void UserAuth::cancel_all() {
  std::lock_guard<std::recursive_mutex> callbacks(callback_lock_);
  std::vector<uint64_t> ids;
  {
    std::lock_guard<std::mutex> guard(lock_);
    ids.reserve(pending_.size());
    for (const auto &entry : pending_) ids.push_back(entry.first);
    for (const auto &entry : biometric_) entry.second->store(true);
  }
  for (const auto id : ids) (void)cancel(id);
}

}  // namespace citizen_sdk::linux
