// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

#ifndef LINUX_SECURITY_HPP
#define LINUX_SECURITY_HPP


// 定义TPM2能力、密钥操作及稳定错误分类接口。 / Define TPM2 capability, key operation and stable error classification interface.


#include <array>
#include <cstdint>
#include "../../core/cpp/sqlite.hpp"
#include "../../core/cpp/secret.hpp"

namespace citizen_sdk::linux {

enum class TpmAvailability { kAvailable, kUnsupported, kUnavailable };

// 生产 check() 与合同测试共用的内部无副作用分类。TSS 软件层错误码保留调用方的回退分类，绝不能误解码为 TPM 认证或密钥生命周期响应。
// Internal, side-effect-free classification shared by production check() and
// contract tests. TSS software-layer codes retain the caller's fallback; they
// must never be decoded as a TPM authentication or key-lifecycle response.
struct TpmErrorMapping final {
  citizensdk_error_code_t code;
  bool dictionary_attack_lockout;
};
TpmErrorMapping map_tpm2_error(uint32_t response,
                              citizensdk_error_code_t mapped) noexcept;

class Tpm2 final {
 public:
  TpmAvailability availability() const noexcept;
  VaultObject create_key(const SensitiveBytes &password) const;
  bool validate_key(const VaultObject &object) const;
  Bytes encrypt_dek(const VaultObject &object,
                    const uint8_t plaintext_dek[32]) const;
  void decrypt_dek(const VaultObject &object, const Bytes &wrapped_dek,
                   const SensitiveBytes &password,
                   uint8_t plaintext_dek_out[32]) const;

 private:
  static SensitiveBytes derive_auth(const SensitiveBytes &password,
                                     const Bytes &salt);
};

}  // namespace citizen_sdk::linux


// 声明Linux用户认证结果、凭据请求及独立追加认证接口。 / Declare Linux user authentication results, credentials requests and independent additional authentication interfaces.


#include <condition_variable>
#include <atomic>
#include <memory>
#include <mutex>
#include <unordered_map>
#include "../../include/citizensdk_host.h"

namespace citizen_sdk::linux {

struct AuthenticationResult final {
  citizensdk_error_code_t code{CITIZENSDK_ERROR_INTERNAL};
  SensitiveBytes password;
};

// 管理设备凭据与独立追加生物认证；没有认证成功缓存或替代签名器。 / Manage device credentials and independent additional bio-authentication; no authentication success cache or alternative signer.
class UserAuth final {
 public:
  UserAuth() = default;
  UserAuth(const UserAuth &) = delete;
  UserAuth &operator=(const UserAuth &) = delete;
  citizensdk_error_code_t configure(const citizensdk_credential_provider_v1_t *provider);
  bool available() const noexcept;
  bool idle() const noexcept;
  citizensdk_error_code_t authorize_add_accounts(uint64_t host_operation_id);
  AuthenticationResult create_vault_password(uint64_t host_operation_id);
  AuthenticationResult unlock_vault_password(uint64_t host_operation_id);
  citizensdk_error_code_t respond(uint64_t host_operation_id, citizensdk_bytes_view_t credential);
  citizensdk_error_code_t cancel(uint64_t host_operation_id);
  void cancel_all();

 private:
  struct Provider final {
    explicit Provider(const citizensdk_credential_provider_v1_t &source) : value(source) {
      value.retain(value.context);
    }
    ~Provider() { value.release(value.context); }
    const citizensdk_credential_provider_v1_t value;
  };
  struct Pending final {
    std::condition_variable ready;
    bool done{false};
    AuthenticationResult result;
  };
  AuthenticationResult request(uint32_t key_purpose, uint64_t host_operation_id);
  // 独立回调锁保证request先于cancel；允许宿主同步回包或重入取消。 / The independent callback lock ensures that the request precedes the cancel; allows the host to return the packet or re-enter the cancellation synchronously.
  std::recursive_mutex callback_lock_;
  mutable std::mutex lock_;
  std::shared_ptr<Provider> provider_;
  std::unordered_map<uint64_t, std::shared_ptr<Pending>> pending_;
  std::unordered_map<uint64_t, std::shared_ptr<std::atomic_bool>> biometric_;
};

}  // namespace citizen_sdk::linux

// 声明Linux硬件金库的封装、解封、授权及取消接口。 / Declare the encapsulation, unblocking, authorization and cancellation interface of the Linux hardware vault.


// 协调 Linux 安全存储、TPM 密钥与用户授权，按宿主操作管理密钥封装、解封和取消。 / Coordinate Linux security storage, TPM key and user authorization, and manage key encapsulation, unblocking and cancellation by host operation.
#include "../../core/cpp/operation.hpp"

namespace citizen_sdk::linux {

class SecretVault final {
 public:
  explicit SecretVault(VaultStore &secure_store);

  citizensdk_host_vault_availability_t availability() const noexcept;
  void authorize_add_accounts(uint64_t host_operation_id, const WalletKey &key,
      const std::array<uint8_t, 16> &operation_id);
  void ensure_wallet_kek(uint64_t host_operation_id, const WalletKey &key,
                         const std::array<uint8_t, 16> &operation_id);
  bool has_any_wallet_key(uint32_t wallet_index);
  bool has_wallet_kek(const WalletKey &key);
  Bytes wrap_dek(uint64_t host_operation_id, const WalletKey &key,
                 const std::array<uint8_t, 16> &operation_id,
                 const uint8_t plaintext_dek[32]);
  void unwrap_dek(uint64_t host_operation_id, const WalletKey &key,
                  const Bytes &wrapped_dek, uint8_t plaintext_dek_out[32]);
  void retire_wallet_kek(const WalletKey &key,
                         const std::array<uint8_t, 16> &operation_id);
  bool idle() const noexcept;
  citizensdk_error_code_t set_credential_provider(const citizensdk_credential_provider_v1_t *provider);
  citizensdk_error_code_t respond_credential(uint64_t host_operation_id, citizensdk_bytes_view_t credential);
  citizensdk_error_code_t cancel_credential(uint64_t host_operation_id);
  void cancel_credentials();

 private:
  VaultStore &secure_store_;
  Tpm2 tpm_;
  UserAuth user_auth_;
  OperationTracker operations_;
  mutable std::recursive_mutex generation_lock_;
};

}  // namespace citizen_sdk::linux

#endif // LINUX_SECURITY_HPP
