// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

#ifndef WINDOWS_SECURITY_HPP
#define WINDOWS_SECURITY_HPP


// 声明Windows CNG硬件密钥能力、属性校验和错误映射。 / Declare Windows CNG hardware key capability, attribute check and error mapping.


#include <cstdint>
#include <optional>
#include <string>
#include "../../core/cpp/sqlite.hpp"
#include "../../core/cpp/secret.hpp"

namespace citizen_sdk::windows {

enum class CngAvailability { kAvailable, kUnsupported, kUnavailable };

struct CngErrorMapping final {
  citizensdk_error_code_t code;
  bool dictionary_attack_lockout;
};
CngErrorMapping map_cng_error(uint32_t status,
                              citizensdk_error_code_t failure) noexcept;

// 生产与测试共用的属性校验；这些值不包含 TPM 授权或钱包秘密。 / Attribute checks shared by production and testing; these values do not include TPM authorization or wallet secrets.
struct CngKeyProperties final {
  uint32_t length{};
  uint32_t key_type{};
  uint32_t key_usage{};
  uint32_t export_policy{};
  uint32_t pcp_key_usage{};
  bool password_required{};
  bool export_allowed{};
};
void validate_cng_key_properties(const CngKeyProperties &properties);
void validate_cng_public_blob(const Bytes &public_blob);
std::string cng_key_prefix(const std::string &key_namespace);
std::string cng_key_name(const WalletKey &key,const std::string &key_namespace);

// 仅 Windows 私有 Host 适配。CNG 管理 TPM RSA KEK，不接触 sr25519 私钥。 / Only Windows private Host adaptation. CNG manages TPM RSA KEK, does not touch sr25519 private key.
// 生产创建/删除调用者必须持同一 GenerationLock，并在锁内核验 SQLite owner/墓碑。 / The production creator/delete caller must hold the same GenerationLock and verify the SQLite owner/tombstone in the lock.
class Cng final {
  std::string key_namespace_;
 public:
  explicit Cng(std::string key_namespace):key_namespace_(std::move(key_namespace)) {}
  CngAvailability availability() const noexcept;
  VaultObject create_key(const WalletKey &key,
                         const SensitiveBytes &password) const;
  bool validate_key(const VaultObject &object) const;
  Bytes encrypt_dek(const VaultObject &object,
                    const uint8_t plaintext_dek[32]) const;
  void decrypt_dek(const VaultObject &object, const Bytes &wrapped_dek,
                   const SensitiveBytes &password,
                   uint8_t plaintext_dek_out[32]) const;
  void delete_key(const WalletKey &key,
                   const std::optional<VaultObject> &expected) const;
};

}  // namespace citizen_sdk::windows

// 声明Windows设备凭据及独立生物认证请求和结果接口。 / Declare Windows device credentials and independent bio-authentication request and result interface.


#include <condition_variable>
#include <functional>
#include <thread>
#include <atomic>
#include <memory>
#include <mutex>
#include <unordered_map>
#include "../../include/citizensdk_host.h"

namespace citizen_sdk::windows {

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
  citizensdk_error_code_t authorize_add_accounts(uint64_t host_operation_id,
      const std::function<bool(const std::atomic_bool &)> &foreground);
  AuthenticationResult create_vault_password(uint64_t host_operation_id);
  AuthenticationResult unlock_vault_password(uint64_t host_operation_id);
  citizensdk_error_code_t respond(uint64_t host_operation_id, citizensdk_bytes_view_t credential);
  citizensdk_error_code_t cancel(uint64_t host_operation_id);
  void cancel_all();

 private:
  friend struct UserAuthTest;
  // OS只借用context；UserAuth保有状态至全部真实完成，不能把超时/取消当作回调排空。 / The OS only borrows context; UserAuth retains state until all actual completions, never treating timeout/cancellation as callback draining.
  struct Biometric final : std::enable_shared_from_this<Biometric> {
    std::atomic_bool cancelled{false};
    std::mutex mutex;
    std::condition_variable ready;
    std::thread worker;
    std::uintptr_t session{};
    bool verify_accepted{false},verified{false},matched{false};
    bool close_accepted{false},close_completed{false},closed{false};
    bool callbacks_drained{false},draining{false};
    bool drained() const noexcept {
      return session==0 || (closed && (!verify_accepted || verified) && callbacks_drained);
    }
  };
  // 调用者已持lock_；只有map成为最后属主且全部完成时才回收context。 / The caller already holds lock_; the context will only be recovered when the map becomes the last master and all of them are completed.
  void prune_biometrics_locked() const {
    for(auto entry=biometric_.begin();entry!=biometric_.end();){
      bool done=false;
      {std::lock_guard<std::mutex> guard(entry->second->mutex);done=entry->second.use_count()==1 && entry->second->drained();}
      // 最后一个状态必须在释放其自身mutex之后析构。 / The last state must be deconstructed after releasing its own mutex.
      if(done){
        // 回调和工作引用已全部离开；join确认线程真正退出，再释放状态或允许Host销毁。 / The callback and work reference have all left; join confirms that the thread really exits, and then releases the state or allows Host to be destroyed.
        if(entry->second->worker.joinable())entry->second->worker.join();
        entry=biometric_.erase(entry);
      }else ++entry;
    }
  }
  static void close_biometric(const std::shared_ptr<Biometric> &state);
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
  mutable std::unordered_map<uint64_t, std::shared_ptr<Biometric>> biometric_;
};

}  // namespace citizen_sdk::windows

#if defined(_WIN32) // 此段仅声明依赖Win32窗口的系统金库；平台无关UserAuth合同保持可用。 / This paragraph only declares the system vault that depends on the Win32 window; the platform-independent UserAuth contract remains available.

// 声明跨进程代际锁、系统金库服务和受控机密操作接口。 / Declare cross-process intergenerational lock, system vault service and controlled confidential operation interface.


#include <array>
#include <vector>
#include "../../core/cpp/operation.hpp"
#include "../host/host.hpp"

namespace citizen_sdk::windows {

// 跨 Host/进程/登录会话串行化同一 TPM generation 的持久副作用。 / The persistent side effects of serializing the same TPM generation across Host/process/login sessions.
// 只用受当前 SID 保护的内核 mutex，不创建锁文件，不保留认证状态。 / Only use the kernel mutex protected by the current SID, do not create a lockfile, and do not retain the authentication status.
class GenerationLock final {
 public:
  explicit GenerationLock(const WalletKey &key,const std::string &key_namespace, uint32_t timeout_ms = 30000);
  GenerationLock(const GenerationLock &) = delete;
  GenerationLock &operator=(const GenerationLock &) = delete;
  ~GenerationLock();

 private:
  void *handle_{};
};

// 私有依赖接缝：测试只替换 OS 交互，仍执行生产 generation/墓碑状态机。 / Private dependency seam: the test only replaces the OS interaction, and still executes the production generation/tombstone state machine.
// 不导出，不接受自定义 signer；凭据仍经UserAuth交给真实CNG操作。 / Do not export, do not accept custom signer; credentials are still given to the real CNG operation by UserAuth.
struct SecretVaultServices final {
  std::function<CngAvailability()> availability;
  std::function<std::vector<std::string>()> enumerate_wallet_keys;
  std::function<bool()> authentication_available;
  std::function<citizensdk_error_code_t(uint64_t)> authorize_add_accounts;
  std::function<AuthenticationResult(uint64_t)> create_password;
  std::function<AuthenticationResult(uint64_t)> unlock_password;
  std::function<VaultObject(const WalletKey &, const SensitiveBytes &)> create_key;
  std::function<bool(const VaultObject &)> validate_key;
  std::function<Bytes(const VaultObject &, const uint8_t *)> encrypt_dek;
  std::function<void(const VaultObject &, const Bytes &, const SensitiveBytes &, uint8_t *)> decrypt_dek;
  std::function<void(const WalletKey &, const std::optional<VaultObject> &)> delete_key;
};

class SecretVault final {
 public:
  SecretVault(VaultStore &secure_store, WindowRef &parent,std::string key_namespace);
  SecretVault(VaultStore &secure_store, SecretVaultServices services,std::string key_namespace);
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
  WindowRef *parent_{};
  std::string key_namespace_;
  Cng cng_;
  std::unique_ptr<UserAuth> user_auth_;
  SecretVaultServices services_;
  OperationTracker operations_;
  mutable std::recursive_mutex generation_lock_;
};

}  // namespace citizen_sdk::windows

#endif

#endif // WINDOWS_SECURITY_HPP
