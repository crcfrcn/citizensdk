// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

// 协调Windows金库记录、TPM和授权，以代际锁管理机密及永久退役。 / Coordinate Windows vault records, TPM and authorization to manage confidentiality and permanent retirement with intergenerational locks.

#include "security.hpp"

#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <ncrypt.h>
#include <map>
#include <future>
#include <chrono>
#include <algorithm>
#include <utility>
#include "../host/host.hpp"
#include "../../core/cpp/input.hpp"

namespace citizen_sdk::windows {
namespace {

// 元数据枚举不触发认证窗口，不打开或导出私钥；只返回SDK自己的非秘密钥名称。 / Metadata enumeration does not trigger the authentication window, does not open or export the private key; only returns the name of the SDK's own non-secret key.
std::vector<std::string> enumerate_wallet_keys(const std::string &key_namespace) {
  const auto expected=cng_key_prefix(key_namespace);
  const std::wstring prefix(expected.begin(),expected.end());
  struct Provider {
    NCRYPT_PROV_HANDLE value{};
    ~Provider() { if (value) (void)::NCryptFreeObject(value); }
  } provider;
  const auto opened = ::NCryptOpenStorageProvider(&provider.value, MS_PLATFORM_CRYPTO_PROVIDER, 0);
  require(opened == ERROR_SUCCESS, map_cng_error(static_cast<uint32_t>(opened), CITIZENSDK_ERROR_UNAVAILABLE).code,
      "系统金库枚举不可用");
  struct Enumeration {
    void *value{};
    ~Enumeration() { if (value) (void)::NCryptFreeBuffer(value); }
  } enumeration;
  std::vector<std::string> names;
  std::size_t count = 0;
  for (;;) {
    struct Name {
      NCryptKeyName *value{};
      ~Name() { if (value) (void)::NCryptFreeBuffer(value); }
    } name;
    const auto code = ::NCryptEnumKeys(provider.value, nullptr, &name.value, &enumeration.value, NCRYPT_SILENT_FLAG);
    if (code == NTE_NO_MORE_ITEMS) break;
    require(code == ERROR_SUCCESS, map_cng_error(static_cast<uint32_t>(code), CITIZENSDK_ERROR_UNAVAILABLE).code,
        "系统金库枚举失败");
    require(++count <= 65536 && name.value && name.value->pszName,
        CITIZENSDK_ERROR_INTEGRITY, "系统金库枚举边界无效");
    const auto length = wcsnlen_s(name.value->pszName, 4097);
    require(length <= 4096, CITIZENSDK_ERROR_INTEGRITY, "系统金库名称超过上限");
    const std::wstring wide(name.value->pszName, length);
    if (wide.rfind(prefix, 0) != 0) continue;
    require(std::all_of(wide.begin(), wide.end(), [](wchar_t value) { return static_cast<uint32_t>(value) <= 127U; }),
        CITIZENSDK_ERROR_INTEGRITY, "SDK金库名称格式无效");
    std::string name_ascii; name_ascii.reserve(wide.size());
    for (const auto value : wide) name_ascii.push_back(static_cast<char>(value));
    names.push_back(std::move(name_ascii));
  }
  return names;
}

void validate_identity(const WalletKey &key,
                        const std::array<uint8_t, 16> &operation_id) {
  (void)cng_key_name(key,{});
  require(std::any_of(operation_id.begin(), operation_id.end(),
                     [](uint8_t byte) { return byte != 0; }),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK vault operation identity is invalid");
}

void validate_generation(const WalletKey &key, const VaultObject &object,const std::string &key_namespace) {
  require(object.key_name == cng_key_name(key,key_namespace) &&
              object.auth_salt == Bytes(key.generation.begin(), key.generation.end()),
          CITIZENSDK_ERROR_KEY_INVALIDATED, "CitizenSDK TPM object belongs to another generation");
}



void require_worker(const WindowRef *parent) {
  require(parent == nullptr || !parent->on_ui_thread(), CITIZENSDK_ERROR_BUSY,
          "CitizenSDK vault operations must not block the UI thread");
}

}  // namespace

GenerationLock::GenerationLock(const WalletKey &key,const std::string &key_namespace, uint32_t timeout_ms) {
  const std::string key_name = cng_key_name(key,key_namespace);
  Bytes sid = current_user_sid();
  LPWSTR raw_sid = nullptr;
  require(::ConvertSidToStringSidW(sid.data(), &raw_sid), CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK generation lock user identity is unavailable");
  std::wstring name;
  try {
    name = L"Global\\citizensdk." + std::wstring(raw_sid) + L"." +
        std::wstring(key_name.begin() + (key_namespace.empty()?11:0), key_name.end());
  } catch (...) {
    ::LocalFree(raw_sid);
    throw;
  }
  ::LocalFree(raw_sid);
  require(name.size() < MAX_PATH, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK generation lock name is too long");
  Bytes acl_bytes(sizeof(ACL) + sizeof(ACCESS_ALLOWED_ACE) - sizeof(DWORD) + sid.size());
  auto *acl = reinterpret_cast<ACL *>(acl_bytes.data());
  SECURITY_DESCRIPTOR descriptor{};
  require(::InitializeSecurityDescriptor(&descriptor, SECURITY_DESCRIPTOR_REVISION) &&
              ::InitializeAcl(acl, static_cast<DWORD>(acl_bytes.size()), ACL_REVISION) &&
              ::AddAccessAllowedAceEx(acl, ACL_REVISION, 0, MUTEX_ALL_ACCESS, sid.data()) &&
              ::SetSecurityDescriptorOwner(&descriptor, sid.data(), FALSE) &&
              ::SetSecurityDescriptorDacl(&descriptor, TRUE, acl, FALSE) &&
              ::SetSecurityDescriptorControl(&descriptor, SE_DACL_PROTECTED, SE_DACL_PROTECTED),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK generation lock security failed");
  SECURITY_ATTRIBUTES attributes{static_cast<DWORD>(sizeof(SECURITY_ATTRIBUTES)), &descriptor, FALSE};
  UniqueHandle mutex(::CreateMutexExW(&attributes, name.c_str(), 0,
                                      SYNCHRONIZE | MUTEX_MODIFY_STATE | READ_CONTROL));
  require(static_cast<bool>(mutex), CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK protected generation lock is unavailable");
  PSECURITY_DESCRIPTOR existing = nullptr;
  PSID owner = nullptr;
  PACL existing_acl = nullptr;
  const DWORD queried = ::GetSecurityInfo(mutex.get(), SE_KERNEL_OBJECT,
      OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
      &owner, nullptr, &existing_acl, nullptr, &existing);
  try {
    SECURITY_DESCRIPTOR_CONTROL control{};
    DWORD revision = 0;
    require(queried == ERROR_SUCCESS && existing != nullptr && owner != nullptr &&
                ::IsValidSid(owner) && ::EqualSid(owner, sid.data()) && existing_acl != nullptr &&
                ::IsValidAcl(existing_acl) && existing_acl->AceCount == 1 &&
                ::GetSecurityDescriptorControl(existing, &control, &revision) &&
                (control & SE_DACL_PROTECTED) != 0,
            CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK generation lock owner or DACL differs");
    void *raw_ace = nullptr;
    require(::GetAce(existing_acl, 0, &raw_ace), CITIZENSDK_ERROR_PERMISSION_DENIED,
            "CitizenSDK generation lock ACE is unavailable");
    const auto *ace = static_cast<const ACCESS_ALLOWED_ACE *>(raw_ace);
    require(ace->Header.AceType == ACCESS_ALLOWED_ACE_TYPE && ace->Header.AceFlags == 0 &&
                ace->Header.AceSize >= sizeof(ACCESS_ALLOWED_ACE) && ace->Mask == MUTEX_ALL_ACCESS &&
                ::IsValidSid(const_cast<DWORD *>(&ace->SidStart)) &&
                ::EqualSid(const_cast<DWORD *>(&ace->SidStart), sid.data()),
            CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK generation lock is not private to its user");
  } catch (...) {
    if (existing != nullptr) ::LocalFree(existing);
    throw;
  }
  ::LocalFree(existing);
  const DWORD wait = ::WaitForSingleObject(mutex.get(), timeout_ms);
  require(wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED, wait == WAIT_TIMEOUT
              ? CITIZENSDK_ERROR_BUSY : CITIZENSDK_ERROR_UNAVAILABLE,
          "CitizenSDK generation lock could not be acquired");
  // 前进程崩溃后 mutex 可被接管；调用者仍必须重新读取 SQLite 墓碑、owner、PCP 身份。 / After the previous process crashes, mutex can be taken over; the caller must still re-read the SQLite tombstone, owner, and PCP identity.
  // 不根据 abandoned 状态猜测前一次创建/删除是否成功。 / Do not speculate whether the previous creation/deletion was successful based on the abandoned status.
  handle_ = mutex.release();
}

GenerationLock::~GenerationLock() {
  if (handle_ != nullptr) {
    (void)::ReleaseMutex(handle_);
    (void)::CloseHandle(handle_);
  }
}

SecretVault::SecretVault(VaultStore &store, WindowRef &parent,std::string key_namespace)
    : secure_store_(store), parent_(&parent), key_namespace_(std::move(key_namespace)), cng_(key_namespace_), user_auth_(std::make_unique<UserAuth>()) {
  services_.availability = [this] { return cng_.availability(); };
  services_.authentication_available = [this] { return user_auth_->available(); };
  services_.authorize_add_accounts = [this](uint64_t id) {
    require_worker(parent_);
    return user_auth_->authorize_add_accounts(id,[window=parent_](const std::atomic_bool &cancelled){
      auto result=std::make_shared<std::promise<bool>>();auto ready=result->get_future();
      // 窗口租约只在原UI派发器内获取和释放；等待期间不持代际锁或窗口锁。 / The window lease is only obtained and released in the original UI dispatcher; there is no intergenerational lock or window lock during the waiting period.
      if(!window->invoke([window,result]{
        auto lease=window->acquire();
        result->set_value(lease.valid()&&lease.get()!=nullptr&&
            ::GetForegroundWindow()==static_cast<HWND>(lease.get()));
      }))return false;
      const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(5);
      while(!cancelled.load()&&std::chrono::steady_clock::now()<deadline){
        if(ready.wait_for(std::chrono::milliseconds(25))==std::future_status::ready)return ready.get();
      }
      return false;
    });
  };
  services_.create_password = [this](uint64_t id) { return user_auth_->create_vault_password(id); };
  services_.unlock_password = [this](uint64_t host_operation_id) {
    return user_auth_->unlock_vault_password(host_operation_id);
  };
  services_.create_key = [this](const WalletKey &key, const SensitiveBytes &password) {
    return cng_.create_key(key, password);
  };
  services_.validate_key = [this](const VaultObject &object) { return cng_.validate_key(object); };
  services_.enumerate_wallet_keys = [this] { return enumerate_wallet_keys(key_namespace_); };
  services_.encrypt_dek = [this](const VaultObject &object, const uint8_t *input) {
    return cng_.encrypt_dek(object, input);
  };
  services_.decrypt_dek = [this](const VaultObject &object, const Bytes &wrapped,
                                const SensitiveBytes &password, uint8_t *output) {
    cng_.decrypt_dek(object, wrapped, password, output);
  };
  services_.delete_key = [this](const WalletKey &key, const std::optional<VaultObject> &object) {
    cng_.delete_key(key, object);
  };
}

SecretVault::SecretVault(VaultStore &store, SecretVaultServices services,std::string key_namespace)
    : secure_store_(store), key_namespace_(std::move(key_namespace)), cng_(key_namespace_), services_(std::move(services)) {
  require(services_.availability && services_.enumerate_wallet_keys && services_.authentication_available &&
              services_.authorize_add_accounts && services_.create_password && services_.unlock_password &&
              services_.create_key && services_.validate_key && services_.encrypt_dek &&
              services_.decrypt_dek && services_.delete_key,
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK private vault services are incomplete");
}

citizensdk_host_vault_availability_t SecretVault::availability() const noexcept {
  try {
    const CngAvailability cng = services_.availability();
    if (cng == CngAvailability::kUnsupported) return CITIZENSDK_HOST_VAULT_UNSUPPORTED;
    if (cng != CngAvailability::kAvailable) return CITIZENSDK_HOST_VAULT_UNAVAILABLE;
    if (!services_.authentication_available()) {
      return CITIZENSDK_HOST_VAULT_NO_STRONG_USER_AUTHENTICATION;
    }
    return CITIZENSDK_HOST_VAULT_AVAILABLE;
  } catch (...) {
    return CITIZENSDK_HOST_VAULT_UNAVAILABLE;
  }
}

// 不持有代际锁等待用户；认证前后重新核对同一代际，退休时绝不恢复钥。 / Do not hold an intergenerational lock to wait for the user; recheck the same intergeneration before and after authentication, and never restore the key when retiring.
void SecretVault::authorize_add_accounts(uint64_t host_operation_id, const WalletKey &key,
    const std::array<uint8_t, 16> &operation_id) {
  require(host_operation_id != 0 && std::any_of(operation_id.begin(), operation_id.end(),
      [](uint8_t value) { return value != 0; }), CITIZENSDK_ERROR_INVALID_ARGUMENT, "追加认证身份无效");
  require(operations_.accept(host_operation_id), CITIZENSDK_ERROR_CONFLICT, "追加认证操作重复");
  try {
    require(has_wallet_kek(key), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet key is unavailable");
    const auto code = services_.authorize_add_accounts(host_operation_id);
    require(code == CITIZENSDK_OK, code, "账户追加认证未完成");
    require(has_wallet_kek(key), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet key changed during authentication");
    operations_.finish(host_operation_id);
  } catch (...) { operations_.finish(host_operation_id); throw; }
}

void SecretVault::ensure_wallet_kek(
    uint64_t host_operation_id, const WalletKey &key, const std::array<uint8_t, 16> &operation_id) {
  validate_identity(key, operation_id);
  require_worker(parent_);
  GenerationLock shared_guard(key,key_namespace_);
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  if (availability() != CITIZENSDK_HOST_VAULT_AVAILABLE) {
    throw HostError(CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED,
                    "TPM 2.0 and a credential provider are required");
  }
  if (!secure_store_.ensure_generation(key, operation_id)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet generation is retired or owned by another operation");
  }
  if (const auto existing = secure_store_.load_vault_object(key)) {
    validate_generation(key, *existing,key_namespace_);
    require(services_.validate_key(*existing), CITIZENSDK_ERROR_KEY_INVALIDATED,
            "wallet TPM object is unavailable");
    if (!secure_store_.generation_owned_by(key, operation_id) ||
        !secure_store_.vault_object_is_active(key, *existing)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object is no longer owned by provisioning");
    }
    return;
  }
  AuthenticationResult authentication = services_.create_password(host_operation_id);
  if (authentication.code != CITIZENSDK_OK) {
    throw HostError(authentication.code, "CitizenSDK device-vault password creation was cancelled");
  }
  require(!authentication.password.empty(), CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED,
          "CitizenSDK device-vault password is required");
  if (!secure_store_.generation_owned_by(key, operation_id)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet generation was retired while authenticating");
  }
  VaultObject object = services_.create_key(key, authentication.password);
  authentication.password.clear();
  validate_generation(key, object,key_namespace_);
  secure_store_.store_vault_object_if_owned(key, operation_id, object);
  require(secure_store_.generation_owned_by(key, operation_id) &&
              secure_store_.vault_object_is_active(key, object),
          CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object was retired during provisioning");
}

bool SecretVault::has_any_wallet_key(uint32_t wallet_index) {
  require_worker(parent_);
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  std::map<std::string, uint32_t> known;
  for (const auto &key : secure_store_.vault_generations()) known.emplace(cng_key_name(key,key_namespace_), key.wallet_index);
  const auto names = services_.enumerate_wallet_keys();
  require(names.size() <= 65536, CITIZENSDK_ERROR_UNAVAILABLE, "物理钥数量超过上限");
  for (const auto &name : names) {
    const auto found = known.find(name);
    require(found != known.end(), CITIZENSDK_ERROR_INTEGRITY, "存在无法归属的SDK物理钥");
    if (found->second == wallet_index) return true;
  }
  return false;
}

bool SecretVault::has_wallet_kek(const WalletKey &key) {
  require_worker(parent_);
  GenerationLock shared_guard(key,key_namespace_);
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  (void)cng_key_name(key,key_namespace_);
  if (!secure_store_.is_generation_active(key)) return false;
  const auto object = secure_store_.load_vault_object(key);
  if (!object || !secure_store_.vault_object_is_active(key, *object)) return false;
  validate_generation(key, *object,key_namespace_);
  const bool valid = services_.validate_key(*object);
  return valid && secure_store_.vault_object_is_active(key, *object);
}

Bytes SecretVault::wrap_dek(uint64_t host_operation_id, const WalletKey &key,
                            const std::array<uint8_t, 16> &operation_id,
                            const uint8_t plaintext_dek[32]) {
  require_worker(parent_);
  GenerationLock shared_guard(key,key_namespace_);
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  require(plaintext_dek != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "wallet DEK must be an exact Rust-owned 32-byte view");
  // 初始化属于新钱包操作；追加只复用已存在且仍活动的硬件钥。 / Initialization is a new wallet operation; addition only reuses existing and still active hardware keys.
  (void)host_operation_id;
  validate_identity(key, operation_id);
  if (!secure_store_.is_generation_active(key)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet generation is not active");
  }
  const auto object = secure_store_.load_vault_object(key);
  if (!object || !secure_store_.vault_object_is_active(key, *object)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object is no longer active");
  }
  validate_generation(key, *object,key_namespace_);
  Bytes wrapped = services_.encrypt_dek(*object, plaintext_dek);
  require(secure_store_.vault_object_is_active(key, *object),
          CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object was retired while wrapping");
  return wrapped;
}

void SecretVault::unwrap_dek(uint64_t host_operation_id, const WalletKey &key,
                             const Bytes &wrapped_dek, uint8_t output[32]) {
  require(output != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "wallet DEK output must be an exact Rust-owned 32-byte view");
  secure_zero(output, 32);
  if (!operations_.accept(host_operation_id)) {
    throw HostError(CITIZENSDK_ERROR_CONFLICT, "duplicate vault operation identity");
  }
  try {
    require_worker(parent_);
    GenerationLock shared_guard(key,key_namespace_);
    std::lock_guard<std::recursive_mutex> guard(generation_lock_);
    (void)cng_key_name(key,key_namespace_);
    if (!secure_store_.is_generation_active(key)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet generation is retired");
    }
    const auto object = secure_store_.load_vault_object(key);
    if (!object) throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object is unavailable");
    validate_generation(key, *object,key_namespace_);
    if (availability() != CITIZENSDK_HOST_VAULT_AVAILABLE) {
      throw HostError(CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED,
                      "TPM 2.0 and a credential provider are required");
    }
    AuthenticationResult authentication = services_.unlock_password(host_operation_id);
    if (authentication.code != CITIZENSDK_OK) {
      throw HostError(authentication.code, "CitizenSDK device-vault unlock was cancelled");
    }
    require(!authentication.password.empty(), CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED,
            "CitizenSDK device-vault password is required");
    // 跨线程/进程退休由同一 mutex 串行化；仍在锁内复核状态，防御同步重入或已落墓碑。 / Cross-thread/process retirement is serialized by the same mutex; still review status in the lock, defense synchronous re-entry or fallen tombstone.
    // 本次口令不能授权旧 generation 或被替换的 key。 / This password cannot authorize the old generation or the replaced key.
    if (!secure_store_.vault_object_is_active(key, *object)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object was retired while authenticating");
    }
    services_.decrypt_dek(*object, wrapped_dek, authentication.password, output);
    authentication.password.clear();
    if (!secure_store_.vault_object_is_active(key, *object)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object was retired while decrypting");
    }
    operations_.finish(host_operation_id);
  } catch (...) {
    // 取消不等于解封完成；所有失败均在通知 Core 前清空 Rust 输出并结算一次操作。 / Cancellation does not mean that the unblocking is completed; all failures are cleared of the Rust output and settled once before notifying Core.
    secure_zero(output, 32);
    operations_.finish(host_operation_id);
    throw;
  }
}

void SecretVault::retire_wallet_kek(
    const WalletKey &key, const std::array<uint8_t, 16> &operation_id) {
  validate_identity(key, operation_id);
  require_worker(parent_);
  GenerationLock shared_guard(key,key_namespace_);
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  // 墓碑先落盘；PCP 删除失败必须保留对象身份，供同一 generation 精确重试。 / The tombstone falls first; PCP deletion failure must keep the object identity for the same generation to try accurately.
  // 即使创建后尚未存入对象行便崩溃，也能按 generation 定址，不枚举/批量删 key。 / Even if it collapses before the object line is stored after creation, it can be addressed by generation and the key can be deleted without enumeration/batch deletion.
  secure_store_.retire_generation(key, operation_id);
  const auto object = secure_store_.load_vault_object(key);
  if (object) validate_generation(key, *object,key_namespace_);
  services_.delete_key(key, object);
  secure_store_.delete_vault_object(key);
}

bool SecretVault::idle() const noexcept { return operations_.empty() && (!user_auth_ || user_auth_->idle()); }

citizensdk_error_code_t SecretVault::set_credential_provider(
    const citizensdk_credential_provider_v1_t *provider) {
  if (!user_auth_) return CITIZENSDK_ERROR_UNSUPPORTED;
  return user_auth_->configure(provider);
}
citizensdk_error_code_t SecretVault::respond_credential(
    uint64_t host_operation_id, citizensdk_bytes_view_t credential) {
  if (!user_auth_) return CITIZENSDK_ERROR_UNSUPPORTED;
  return user_auth_->respond(host_operation_id, credential);
}
citizensdk_error_code_t SecretVault::cancel_credential(uint64_t host_operation_id) {
  if (!user_auth_) return CITIZENSDK_ERROR_UNSUPPORTED;
  return user_auth_->cancel(host_operation_id);
}
void SecretVault::cancel_credentials() {
  if (user_auth_) user_auth_->cancel_all();
}

}  // namespace citizen_sdk::windows

// 通过固定PCP提供程序管理TPM硬件KEK，并核对密钥属性。 / Manage TPM hardware KEK through a fixed PCP provider and check the key attributes.


#include <bcrypt.h>
#include <tbs.h>
#include <array>
#include <cstring>

namespace citizen_sdk::windows {
namespace {

constexpr std::size_t kRsaBytes = 256;
constexpr std::size_t kSaltBytes = 16;
constexpr std::size_t kMaximumNameBytes = 1024;

void check(SECURITY_STATUS status, citizensdk_error_code_t failure,
           const char *message) {
  if (status == ERROR_SUCCESS) return;
  const auto mapped = map_cng_error(static_cast<uint32_t>(status), failure);
  throw HostError(mapped.code, mapped.dictionary_attack_lockout
      ? "CitizenSDK TPM authorization is locked; no automatic retry is allowed"
      : message);
}

class NcryptObject final {
 public:
  NcryptObject() = default;
  NcryptObject(const NcryptObject &) = delete;
  NcryptObject &operator=(const NcryptObject &) = delete;
  ~NcryptObject() { if (value != 0) (void)::NCryptFreeObject(value); }
  NCRYPT_HANDLE value{};
};

class Algorithm final {
 public:
  explicit Algorithm(LPCWSTR name, ULONG flags = 0) {
    require(::BCryptOpenAlgorithmProvider(&value, name, nullptr, flags) >= 0,
            CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK CNG algorithm is unavailable");
  }
  ~Algorithm() { (void)::BCryptCloseAlgorithmProvider(value, 0); }
  Algorithm(const Algorithm &) = delete;
  Algorithm &operator=(const Algorithm &) = delete;
  BCRYPT_ALG_HANDLE value{};
};

template <class T>
T property(NCRYPT_HANDLE object, LPCWSTR name) {
  T result{};
  DWORD written = 0;
  check(::NCryptGetProperty(object, name, reinterpret_cast<PBYTE>(&result),
                            static_cast<DWORD>(sizeof(result)), &written, NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK required CNG property is unavailable");
  require(written == sizeof(result), CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK CNG property length differs from its official type");
  return result;
}

Bytes property_bytes(NCRYPT_HANDLE object, LPCWSTR name, DWORD maximum,
                      DWORD flags = NCRYPT_SILENT_FLAG) {
  DWORD length = 0;
  check(::NCryptGetProperty(object, name, nullptr, 0, &length, flags),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK required CNG property is unavailable");
  require(length > 0 && length <= maximum, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK CNG property exceeds its bounded representation");
  Bytes result(length);
  DWORD written = 0;
  check(::NCryptGetProperty(object, name, result.data(), length, &written, flags),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK CNG property read failed");
  require(written == length, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK CNG property changed while reading");
  return result;
}

void set_dword(NCRYPT_HANDLE object, LPCWSTR name, DWORD value) {
  check(::NCryptSetProperty(object, name, reinterpret_cast<PBYTE>(&value),
                            static_cast<DWORD>(sizeof(value)), NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK required CNG key policy failed");
}

void open_provider(NcryptObject &provider) {
  TPM_DEVICE_INFO device{};
  require(::Tbsi_GetDeviceInfo(static_cast<UINT32>(sizeof(device)), &device) == TBS_SUCCESS &&
              device.tpmVersion == TPM_VERSION_20,
          CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK requires an available TPM 2.0");
  // 固定 PCP；不使用默认提供程序，不转向 Software KSP、DPAPI 或 Hello。 / Fixed PCP; do not use the default provider, do not turn to Software KSP, DPAPI or Hello.
  check(::NCryptOpenStorageProvider(&provider.value,
                                    MS_PLATFORM_KEY_STORAGE_PROVIDER, 0),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK Platform Crypto Provider is unavailable");
  const DWORD implementation = property<DWORD>(provider.value, NCRYPT_IMPL_TYPE_PROPERTY);
  require((implementation & NCRYPT_IMPL_HARDWARE_FLAG) != 0 &&
              (implementation & NCRYPT_IMPL_SOFTWARE_FLAG) == 0 &&
              property<DWORD>(provider.value, NCRYPT_SECURITY_DESCR_SUPPORT_PROPERTY) == 1,
          CITIZENSDK_ERROR_UNAVAILABLE,
          "CitizenSDK requires hardware PCP with persistent key access control");
}

std::wstring public_key_name(const std::string &name) {
  const auto split=name.find_last_of('.');
  require(split!=std::string::npos && name.size()==split+33 && name.size()<256 &&
          (name.rfind("citizensdk.",0)==0 || name.rfind("citizensdk_",0)==0) &&
          std::all_of(name.begin()+split+1,name.end(),[](char c){return (c>='0'&&c<='9')||(c>='a'&&c<='f');}),
          CITIZENSDK_ERROR_INTEGRITY,"CitizenSDK TPM key name is invalid");
  return std::wstring(name.begin(), name.end());
}

void check_object(const VaultObject &object) {
  (void)public_key_name(object.key_name);
  validate_cng_public_blob(object.public_blob);
  require(!object.name.empty() && object.name.size() <= kMaximumNameBytes &&
              object.auth_salt.size() == kSaltBytes,
          CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK TPM object metadata is invalid");
  constexpr char digits[] = "0123456789abcdef";
  for (std::size_t index = 0; index < kSaltBytes; ++index) {
    require(object.key_name[11 + index * 2] == digits[object.auth_salt[index] >> 4] &&
                object.key_name[12 + index * 2] == digits[object.auth_salt[index] & 15],
            CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK TPM salt and generation differ");
  }
}

void set_private_security(NCRYPT_KEY_HANDLE key) {
  const Bytes sid = current_user_sid();
  Bytes acl_bytes(sizeof(ACL) + sizeof(ACCESS_ALLOWED_ACE) - sizeof(DWORD) + sid.size());
  auto *acl = reinterpret_cast<ACL *>(acl_bytes.data());
  SECURITY_DESCRIPTOR descriptor{};
  require(::InitializeSecurityDescriptor(&descriptor, SECURITY_DESCRIPTOR_REVISION) &&
              ::InitializeAcl(acl, static_cast<DWORD>(acl_bytes.size()), ACL_REVISION) &&
              ::AddAccessAllowedAceEx(acl, ACL_REVISION, 0, GENERIC_ALL,
                                      const_cast<uint8_t *>(sid.data())) &&
              ::SetSecurityDescriptorOwner(&descriptor, const_cast<uint8_t *>(sid.data()), FALSE) &&
              ::SetSecurityDescriptorDacl(&descriptor, TRUE, acl, FALSE) &&
              ::SetSecurityDescriptorControl(&descriptor, SE_DACL_PROTECTED, SE_DACL_PROTECTED),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK key security descriptor failed");
  // KSP 属性传递完整的自相对描述符，不能只传包含进程内 ACL/SID 指针的结构体长度。 / The KSP attribute passes a complete self-relative descriptor, and cannot only pass the length of the structure containing the ACL/SID pointer in the process.
  DWORD relative_length = 0;
  require(!::MakeSelfRelativeSD(&descriptor, nullptr, &relative_length) &&
              ::GetLastError() == ERROR_INSUFFICIENT_BUFFER &&
              relative_length > 0 && relative_length <= 65536,
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK key descriptor size failed");
  Bytes relative(relative_length);
  require(::MakeSelfRelativeSD(&descriptor, relative.data(), &relative_length),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK key descriptor encoding failed");
  check(::NCryptSetProperty(key, NCRYPT_SECURITY_DESCR_PROPERTY,
                            relative.data(), relative_length,
                            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION |
                                NCRYPT_PERSIST_FLAG | NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK private key access control failed");
}

void validate_private_security(NCRYPT_KEY_HANDLE key) {
  const Bytes sid = current_user_sid();
  Bytes descriptor = property_bytes(key, NCRYPT_SECURITY_DESCR_PROPERTY, 65536,
      OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | NCRYPT_SILENT_FLAG);
  require(::IsValidSecurityDescriptor(descriptor.data()), CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK key security descriptor is invalid");
  PSID owner = nullptr;
  PACL acl = nullptr;
  BOOL defaulted = FALSE;
  BOOL present = FALSE;
  SECURITY_DESCRIPTOR_CONTROL control{};
  DWORD revision = 0;
  require(::GetSecurityDescriptorOwner(descriptor.data(), &owner, &defaulted) &&
              owner != nullptr && ::IsValidSid(owner) &&
              ::EqualSid(owner, const_cast<uint8_t *>(sid.data())) &&
              ::GetSecurityDescriptorDacl(descriptor.data(), &present, &acl, &defaulted) &&
              present && acl != nullptr && ::IsValidAcl(acl) && acl->AceCount == 1 &&
              ::GetSecurityDescriptorControl(descriptor.data(), &control, &revision) &&
              (control & SE_DACL_PROTECTED) != 0,
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK key owner or protected DACL differs");
  void *raw = nullptr;
  require(::GetAce(acl, 0, &raw), CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK key ACE is unavailable");
  const auto *ace = static_cast<const ACCESS_ALLOWED_ACE *>(raw);
  require(ace->Header.AceType == ACCESS_ALLOWED_ACE_TYPE && ace->Header.AceFlags == 0 &&
              ace->Header.AceSize >= sizeof(ACCESS_ALLOWED_ACE) && ace->Mask != 0 &&
              ::IsValidSid(const_cast<DWORD *>(&ace->SidStart)) &&
              ::EqualSid(const_cast<DWORD *>(&ace->SidStart), const_cast<uint8_t *>(sid.data())),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK key must grant access only to its user");
}

Bytes public_blob(NCRYPT_KEY_HANDLE key) {
  DWORD length = 0;
  check(::NCryptExportKey(key, 0, BCRYPT_RSAPUBLIC_BLOB, nullptr, nullptr, 0,
                          &length, NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK RSA public key read failed");
  require(length >= 281 && length <= 288, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK RSA public key length is invalid");
  Bytes result(length);
  DWORD written = 0;
  check(::NCryptExportKey(key, 0, BCRYPT_RSAPUBLIC_BLOB, nullptr, result.data(),
                          length, &written, NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK RSA public key read failed");
  require(written == length, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK RSA public key changed while reading");
  validate_cng_public_blob(result);
  return result;
}

VaultObject inspect_key(NCRYPT_KEY_HANDLE key, const std::string &name,
                         const Bytes &salt) {
  const Bytes algorithm = property_bytes(key, NCRYPT_ALGORITHM_PROPERTY, 64);
  constexpr wchar_t rsa[] = BCRYPT_RSA_ALGORITHM;
  require(algorithm.size() == sizeof(rsa) &&
              std::memcmp(algorithm.data(), rsa, sizeof(rsa)) == 0,
          CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK KEK must use RSA");
  const std::wstring expected_name = public_key_name(name);
  const Bytes actual_name = property_bytes(key, NCRYPT_NAME_PROPERTY, 1024);
  require(actual_name.size() == (expected_name.size() + 1) * sizeof(wchar_t) &&
              std::memcmp(actual_name.data(), expected_name.c_str(), actual_name.size()) == 0,
          CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK persisted key name differs");
  // PCP 文档将这两项定义为 BOOLEAN，不能按 DWORD 读取碰巧相同的低字节。 / The PCP document defines these two as BOOLEAN and cannot read the same low bytes by DWORD.
  const BOOLEAN required = property<BOOLEAN>(key, NCRYPT_PCP_PASSWORD_REQUIRED_PROPERTY);
  const BOOLEAN exportable = property<BOOLEAN>(key, NCRYPT_PCP_EXPORT_ALLOWED_PROPERTY);
  require(required <= TRUE && exportable <= TRUE, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK PCP Boolean property is invalid");
  validate_cng_key_properties(CngKeyProperties{
      property<DWORD>(key, NCRYPT_LENGTH_PROPERTY),
      property<DWORD>(key, NCRYPT_KEY_TYPE_PROPERTY),
      property<DWORD>(key, NCRYPT_KEY_USAGE_PROPERTY),
      property<DWORD>(key, NCRYPT_EXPORT_POLICY_PROPERTY),
      property<DWORD>(key, NCRYPT_PCP_KEY_USAGE_POLICY_PROPERTY),
      required != FALSE, exportable != FALSE});
  validate_private_security(key);
  VaultObject object;
  object.key_name=name;object.public_blob=public_blob(key);
  object.name=property_bytes(key,NCRYPT_PCP_TPM2BNAME_PROPERTY,static_cast<DWORD>(kMaximumNameBytes));
  object.auth_salt=salt;
  check_object(object);
  return object;
}

void open_key(NcryptObject &provider, NcryptObject &key,
               const VaultObject &expected) {
  check_object(expected);
  open_provider(provider);
  const std::wstring name = public_key_name(expected.key_name);
  check(::NCryptOpenKey(provider.value, &key.value, name.c_str(), 0, NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_KEY_INVALIDATED, "CitizenSDK TPM key is unavailable");
  const VaultObject actual = inspect_key(key.value, expected.key_name, expected.auth_salt);
  require(actual.public_blob == expected.public_blob && actual.name == expected.name,
          CITIZENSDK_ERROR_KEY_INVALIDATED, "CitizenSDK TPM key identity changed");
}

SensitiveBytes derive_pin(const SensitiveBytes &password, const Bytes &salt) {
  require(!password.empty() && password.size() <= 4096 && salt.size() == kSaltBytes,
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK device-vault password or salt is invalid");
  Algorithm algorithm(BCRYPT_SHA256_ALGORITHM, BCRYPT_ALG_HANDLE_HMAC_FLAG);
  SensitiveBytes derived(32);
  require(::BCryptDeriveKeyPBKDF2(algorithm.value,
              const_cast<PUCHAR>(password.data()), static_cast<ULONG>(password.size()),
              const_cast<PUCHAR>(salt.data()), static_cast<ULONG>(salt.size()),
              600000, derived.data(), static_cast<ULONG>(derived.size()), 0) >= 0,
          CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK device-vault authorization derivation failed");
  // PIN 采用官方 UTF-16 字符串合同；不臆造 PCP 内部 authValue 长度/哈希算法。 / PIN adopts the official UTF-16 string contract; does not create the PCP internal authValue length/hash algorithm.
  // 派生值及编码只存在可清零缓冲区，不创建明文 std::string/std::wstring。 / Derived values and encodings only exist in zero-clearable buffers, and do not create plaintext std::string/std::wstring.
  SensitiveBytes pin((64 + 1) * sizeof(wchar_t));
  constexpr wchar_t digits[] = L"0123456789abcdef";
  for (std::size_t index = 0; index < derived.size(); ++index) {
    wchar_t high = digits[derived.data()[index] >> 4];
    wchar_t low = digits[derived.data()[index] & 15];
    std::memcpy(pin.data() + index * 2 * sizeof(wchar_t), &high, sizeof(high));
    std::memcpy(pin.data() + (index * 2 + 1) * sizeof(wchar_t), &low, sizeof(low));
    secure_zero(&high, sizeof(high));
    secure_zero(&low, sizeof(low));
  }
  derived.clear();
  return pin;
}

void authorize(NCRYPT_KEY_HANDLE key, SensitiveBytes &pin) {
  check(::NCryptSetProperty(key, NCRYPT_PIN_PROPERTY, pin.data(),
                            static_cast<DWORD>(pin.size()), NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, "CitizenSDK TPM authorization failed");
  // 不设置 PERSIST，不复用授权句柄；FreeObject 不被宣称为系统缓存清除证明。 / Do not set PERSIST and do not reuse the authorization handle; FreeObject is not claimed as a system cache clearing certificate.
  pin.clear();
}

Bytes encrypt(NCRYPT_KEY_HANDLE key, const uint8_t plaintext[32]) {
  BCRYPT_OAEP_PADDING_INFO padding{BCRYPT_SHA256_ALGORITHM, nullptr, 0};
  Bytes result(kRsaBytes);
  DWORD written = 0;
  check(::NCryptEncrypt(key, const_cast<PBYTE>(plaintext), 32, &padding,
                        result.data(), static_cast<DWORD>(result.size()), &written,
                        NCRYPT_PAD_OAEP_FLAG | NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK TPM OAEP-SHA256 encryption failed");
  require(written == kRsaBytes, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK wrapped DEK must be an RSA-2048 block");
  return result;
}

void decrypt(NCRYPT_KEY_HANDLE key, const Bytes &wrapped, uint8_t output[32]) {
  BCRYPT_OAEP_PADDING_INFO padding{BCRYPT_SHA256_ALGORITHM, nullptr, 0};
  DWORD written = 0;
  check(::NCryptDecrypt(key, const_cast<PBYTE>(wrapped.data()),
                        static_cast<DWORD>(wrapped.size()), &padding, output, 32, &written,
                        NCRYPT_PAD_OAEP_FLAG | NCRYPT_SILENT_FLAG),
        CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK TPM OAEP-SHA256 decryption failed");
  require(written == 32, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK unwrapped DEK must be exactly 32 bytes");
}

}  // namespace

CngErrorMapping map_cng_error(uint32_t status,
                              citizensdk_error_code_t failure) noexcept {
  if (status == ERROR_SUCCESS) return {CITIZENSDK_OK, false};
  if (status == static_cast<uint32_t>(TPM_E_LOCKED_OUT) ||
      status == static_cast<uint32_t>(TPM_20_E_LOCKOUT) ||
      status == static_cast<uint32_t>(TPM_E_PCP_AUTHENTICATION_IGNORED)) {
    return {CITIZENSDK_ERROR_UNAVAILABLE, true};
  }
  if (status == static_cast<uint32_t>(TPM_E_PCP_AUTHENTICATION_FAILED) ||
      status == static_cast<uint32_t>(TPM_E_KEY_NOT_AUTHENTICATED) ||
      status == static_cast<uint32_t>(TPM_20_E_BAD_AUTH) ||
      status == static_cast<uint32_t>(TPM_20_E_AUTH_FAIL) ||
      status == static_cast<uint32_t>(NTE_SILENT_CONTEXT)) {
    return {CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, false};
  }
  if (status == static_cast<uint32_t>(NTE_USER_CANCELLED)) {
    return {CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED, false};
  }
  if (status == static_cast<uint32_t>(NTE_EXISTS)) return {CITIZENSDK_ERROR_CONFLICT, false};
  if (status == static_cast<uint32_t>(NTE_BAD_KEYSET) ||
      status == static_cast<uint32_t>(NTE_NOT_FOUND)) return {CITIZENSDK_ERROR_KEY_INVALIDATED, false};
  if (status == static_cast<uint32_t>(NTE_PERM)) return {CITIZENSDK_ERROR_PERMISSION_DENIED, false};
  if (status == static_cast<uint32_t>(NTE_DEVICE_NOT_READY) ||
      status == static_cast<uint32_t>(TPM_E_PCP_DEVICE_NOT_READY) ||
      status == static_cast<uint32_t>(NTE_NOT_SUPPORTED) ||
      status == static_cast<uint32_t>(TPM_E_PCP_NOT_SUPPORTED)) {
    return {CITIZENSDK_ERROR_UNAVAILABLE, false};
  }
  return {failure, false};
}

void validate_cng_key_properties(const CngKeyProperties &value) {
  require(value.length == 2048 && value.key_type == 0 &&
              value.key_usage == NCRYPT_ALLOW_DECRYPT_FLAG && value.export_policy == 0 &&
              value.pcp_key_usage == NCRYPT_PCP_ENCRYPTION_KEY &&
              value.password_required && !value.export_allowed,
          CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK requires a user-owned non-exportable password-bound TPM RSA KEK");
}

void validate_cng_public_blob(const Bytes &blob) {
  require(blob.size() >= 281 && blob.size() <= 288, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK RSA public key length is invalid");
  BCRYPT_RSAKEY_BLOB header{};
  std::memcpy(&header, blob.data(), sizeof(header));
  require(header.Magic == BCRYPT_RSAPUBLIC_MAGIC && header.BitLength == 2048 &&
              header.cbPublicExp >= 1 && header.cbPublicExp <= 8 &&
              header.cbModulus == kRsaBytes && header.cbPrime1 == 0 && header.cbPrime2 == 0 &&
              blob.size() == sizeof(header) + header.cbPublicExp + header.cbModulus,
          CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK RSA public key format is invalid");
  uint64_t exponent = 0;
  for (std::size_t index = 0; index < header.cbPublicExp; ++index) {
    exponent = (exponent << 8) | blob[sizeof(header) + index];
  }
  require(exponent == 65537 && (blob[sizeof(header) + header.cbPublicExp] & 0x80) != 0 &&
              (blob.back() & 1) != 0,
          CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK RSA public key parameters are invalid");
}

std::string cng_key_prefix(const std::string &key_namespace) {
  require(key_namespace.size()<160 && std::all_of(key_namespace.begin(),key_namespace.end(),[](char c){return (c>='a'&&c<='z')||(c>='0'&&c<='9')||c=='-'||c=='_';}),CITIZENSDK_ERROR_INVALID_ARGUMENT,"Invalid key namespace");
  return key_namespace.empty()?"citizensdk.":"citizensdk_"+key_namespace+".";
}
std::string cng_key_name(const WalletKey &key,const std::string &key_namespace) {
  require(key.wallet_index == 0 &&
              std::any_of(key.generation.begin(), key.generation.end(),
                          [](uint8_t byte) { return byte != 0; }),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK wallet generation is invalid");
  constexpr char digits[] = "0123456789abcdef";
  std::string result = cng_key_prefix(key_namespace);
  for (const uint8_t byte : key.generation) {
    result.push_back(digits[byte >> 4]);
    result.push_back(digits[byte & 15]);
  }
  return result;
}

CngAvailability Cng::availability() const noexcept {
  try {
    TPM_DEVICE_INFO device{};
    if (::Tbsi_GetDeviceInfo(static_cast<UINT32>(sizeof(device)), &device) != TBS_SUCCESS) {
      return CngAvailability::kUnavailable;
    }
    if (device.tpmVersion != TPM_VERSION_20) return CngAvailability::kUnsupported;
    NcryptObject provider;
    open_provider(provider);
    return CngAvailability::kAvailable;
  } catch (...) {
    return CngAvailability::kUnavailable;
  }
}

VaultObject Cng::create_key(const WalletKey &wallet,
                            const SensitiveBytes &password) const {
  const std::string name = cng_key_name(wallet,key_namespace_);
  const Bytes salt(wallet.generation.begin(), wallet.generation.end());
  SensitiveBytes pin = derive_pin(password, salt);
  NcryptObject provider;
  NcryptObject key;
  open_provider(provider);
  const std::wstring wide_name = public_key_name(name);
  const SECURITY_STATUS created = ::NCryptCreatePersistedKey(provider.value, &key.value,
      NCRYPT_RSA_ALGORITHM, wide_name.c_str(), 0, 0);
  const bool new_key = created == ERROR_SUCCESS;
  if (created == NTE_EXISTS) {
    // 只有上层已核验的 generation owner 能到达此处；不覆盖重试前已持久化的 KEK。 / Only the generation owner that has been verified in the upper layer can reach here; do not cover the KEK that has been persisted before the retry.
    check(::NCryptOpenKey(provider.value, &key.value, wide_name.c_str(), 0, NCRYPT_SILENT_FLAG),
          CITIZENSDK_ERROR_KEY_INVALIDATED, "CitizenSDK existing TPM key is unavailable");
  } else {
    check(created, CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK TPM key creation failed");
  }
  try {
    if (new_key) {
      set_dword(key.value, NCRYPT_LENGTH_PROPERTY, 2048);
      set_dword(key.value, NCRYPT_KEY_USAGE_PROPERTY, NCRYPT_ALLOW_DECRYPT_FLAG);
      set_dword(key.value, NCRYPT_PCP_KEY_USAGE_POLICY_PROPERTY, NCRYPT_PCP_ENCRYPTION_KEY);
      authorize(key.value, pin);
      set_private_security(key.value);
      check(::NCryptFinalizeKey(key.value, NCRYPT_SILENT_FLAG),
            CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK TPM key finalization failed");
    }
    VaultObject result = inspect_key(key.value, name, salt);
    // 正向随机 DEK 检查不注入错误授权；证明本次口令能使用恢复的持久对象。 / Positive random DEK check does not inject error authorization; it proves that this password can use the restored persistent object.
    // 这不是认证缓存/错误口令测试，也不能代替隔离 Windows TPM 验收。 / This is not an authentication cache/error password test, nor can it replace the isolation of Windows TPM acceptance.
    SensitiveBytes challenge(32);
    require(::BCryptGenRandom(nullptr, challenge.data(), 32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) >= 0,
            CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK random DEK check is unavailable");
    const Bytes wrapped = encrypt(key.value, challenge.data());
    if (!new_key) authorize(key.value, pin);
    SensitiveBytes recovered(32);
    decrypt(key.value, wrapped, recovered.data());
    unsigned difference = 0;
    for (std::size_t index = 0; index < 32; ++index) {
      difference |= challenge.data()[index] ^ recovered.data()[index];
    }
    require(difference == 0, CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK TPM DEK check differs");
    return result;
  } catch (...) {
    // 仅清理由本调用新建且尚未交付的 key；绝不删除 NTE_EXISTS 恢复对象。 / Only clear the newly created and undelivered key of this call; never delete the NTE_EXISTS recovery object.
    if (new_key && key.value != 0 && ::NCryptDeleteKey(key.value, NCRYPT_SILENT_FLAG) == ERROR_SUCCESS) {
      key.value = 0;
    }
    throw;
  }
}

bool Cng::validate_key(const VaultObject &object) const {
  NcryptObject provider;
  NcryptObject key;
  open_key(provider, key, object);
  return true;
}

Bytes Cng::encrypt_dek(const VaultObject &object, const uint8_t plaintext[32]) const {
  require(object.key_name.rfind(cng_key_prefix(key_namespace_),0)==0,CITIZENSDK_ERROR_INTEGRITY,"TPM key belongs to another namespace");
  require(plaintext != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK DEK must be an exact Rust-owned 32-byte view");
  NcryptObject provider;
  NcryptObject key;
  open_key(provider, key, object);
  return encrypt(key.value, plaintext);
}

void Cng::decrypt_dek(const VaultObject &object, const Bytes &wrapped,
                      const SensitiveBytes &password, uint8_t output[32]) const {
  require(object.key_name.rfind(cng_key_prefix(key_namespace_),0)==0,CITIZENSDK_ERROR_INTEGRITY,"TPM key belongs to another namespace");
  require(output != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK DEK output must be an exact Rust-owned 32-byte view");
  secure_zero(output, 32);
  try {
    require(object.key_name.rfind(cng_key_prefix(key_namespace_),0)==0,CITIZENSDK_ERROR_INTEGRITY,"TPM key belongs to another namespace");
    require(wrapped.size() == kRsaBytes, CITIZENSDK_ERROR_INVALID_ARGUMENT,
            "CitizenSDK wrapped DEK must be an RSA-2048 block");
    SensitiveBytes pin = derive_pin(password, object.auth_salt);
    // 每次使用新 provider/key handle，且明确传入本次口令；没有 SDK 授权缓存。 / Use a new provider/key handle every time, and clearly pass this password; there is no SDK authorization cache.
    // 不调用未经 PCP 文档确认的清缓存属性，不声称操作系统缓存已被证明清空。 / Do not call the cache attribute that has not been confirmed by the PCP document, and do not claim that the operating system cache has been proven to be empty.
    NcryptObject provider;
    NcryptObject key;
    open_key(provider, key, object);
    authorize(key.value, pin);
    decrypt(key.value, wrapped, output);  // 输出直接写 Core 持有的 Rust buffer。 / Output and write directly to the Rust buffer held by Core.
  } catch (...) {
    secure_zero(output, 32);
    throw;
  }
}

void Cng::delete_key(const WalletKey &wallet,
                      const std::optional<VaultObject> &expected) const {
  const std::string name = cng_key_name(wallet,key_namespace_);
  if (expected) {
    check_object(*expected);
    require(expected->key_name == name, CITIZENSDK_ERROR_KEY_INVALIDATED,
            "CitizenSDK retired key generation differs");
  }
  NcryptObject provider;
  NcryptObject key;
  open_provider(provider);
  const std::wstring wide_name = public_key_name(name);
  const SECURITY_STATUS opened = ::NCryptOpenKey(provider.value, &key.value,
      wide_name.c_str(), 0, NCRYPT_SILENT_FLAG);
  if (opened == NTE_BAD_KEYSET || opened == NTE_NOT_FOUND) return;
  check(opened, CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK retired TPM key open failed");
  const VaultObject actual = inspect_key(key.value, name,
      Bytes(wallet.generation.begin(), wallet.generation.end()));
  require(!expected || (actual.public_blob == expected->public_blob && actual.name == expected->name),
          CITIZENSDK_ERROR_KEY_INVALIDATED, "CitizenSDK retired TPM key identity changed");
  check(::NCryptDeleteKey(key.value, NCRYPT_SILENT_FLAG), CITIZENSDK_ERROR_UNAVAILABLE,
        "CitizenSDK retired TPM key deletion failed");
  key.value = 0;  // DeleteKey 成功已释放句柄；失败路径才交给 RAII FreeObject。 / DeleteKey has successfully released the handle; the failed path is given to RAII FreeObject.
}

}  // namespace citizen_sdk::windows

// 管理Windows用户凭据和认证回调的校验、取消与完成所有权。 / Manage the verification, cancellation and completion of ownership of Windows user credentials and authentication callback.


#include <thread>
#include <winbio.h>

namespace citizen_sdk::windows {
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
    prune_biometrics_locked();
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
      prune_biometrics_locked();
      if ((!pending_.empty() || !biometric_.empty())) return false;
      provider = provider_;
    }
    // 不能持有callback_lock_：request可能同步回Host回包， / Can't hold callback_lock_: request may be synchronized back to Host back package,
    // 而关闭线程正持Host锁查询idle；反向取锁会相互等待。 / And the closed thread is holding the Host lock to query the idle; the reverse lock will wait for each other.
    return !provider || provider->value.idle(provider->value.context) == 1;
  } catch (...) { return false; }
}

// WinBioWait是官方回调排空屏障；每个会话最多一个回收线程，不阻塞UI或释放未知context。 / WinBioWait is the official callback-draining barrier; use at most one reaper thread per session without blocking UI or releasing unknown contexts.
void UserAuth::close_biometric(const std::shared_ptr<Biometric> &state) {
  std::uintptr_t session=0;
  {
    std::lock_guard<std::mutex> guard(state->mutex);
    if(state->session==0 || state->closed || state->close_accepted || state->draining)return;
    state->draining=true;state->close_completed=false;session=state->session;
  }
  try {
    // 重试只在原回收线程及回调引用已经离开后接纳，沿同一状态复用真实会话。 / Retry to accept only after the original recovery thread and callback reference have left, and reuse the real session in the same state.
    if(state->worker.joinable())state->worker.join();
    state->worker=std::thread([state,session]{
      // 不按假定的CANCEL操作枚举/通知次数判断排空；使用同一WBF会话的官方Wait。 / Do not infer draining from assumed CANCEL operation enumerations or notification counts; use the official Wait on the same WBF session.
      const HRESULT waited=::WinBioWait(static_cast<WINBIO_SESSION_HANDLE>(session));
      {
        std::lock_guard<std::mutex> guard(state->mutex);
        state->callbacks_drained=SUCCEEDED(waited);
        if(FAILED(waited)){
          state->draining=false;state->close_completed=true;state->ready.notify_all();return;
        }
        state->close_accepted=true;
      }
      const HRESULT code=::WinBioCloseSession(static_cast<WINBIO_SESSION_HANDLE>(session));
      {
        std::lock_guard<std::mutex> guard(state->mutex);state->draining=false;
        if(FAILED(code)){state->close_accepted=false;state->close_completed=true;}
      }
      state->ready.notify_all();
    });
  } catch (...) {
    std::lock_guard<std::mutex> guard(state->mutex);
    state->draining=false;state->close_completed=true;state->ready.notify_all();
  }
}

// WBF只验证当前调用用户SID；不接受其他用户的指纹、不回退为PIN或凭据密码。 / WBF only verifies the SID of the current calling user; does not accept the fingerprints of other users and does not return to the PIN or credentials password.
citizensdk_error_code_t UserAuth::authorize_add_accounts(uint64_t host_operation_id,
    const std::function<bool(const std::atomic_bool &)> &foreground) {
  if(host_operation_id==0||!foreground)return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  auto state=std::make_shared<Biometric>();
  {
    std::lock_guard<std::mutex> guard(lock_);prune_biometrics_locked();
    // 上一会话排空前不接受另一生物认证，避免失败会话无限积累或复用成功授权。 / Accept no new biometric authentication until the prior session drains, preventing unbounded failed-session accumulation or successful-authorization reuse.
    if(!biometric_.empty())return CITIZENSDK_ERROR_BUSY;
    biometric_.emplace(host_operation_id,state);
  }
  struct Registration {
    UserAuth *owner;
    ~Registration(){std::lock_guard<std::mutex> guard(owner->lock_);owner->prune_biometrics_locked();}
  } registration{this};
  // UI检查也属于本次已登记操作；取消在WBF接纳前到达时不能再弹出生物认证。 / UI check is also a registered operation this time; the cancellation can no longer pop up biological authentication when it arrives before WBF acceptance.
  const bool allowed=foreground(state->cancelled);
  if(state->cancelled.load())return CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED;
  if(!allowed)return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  WINBIO_IDENTITY identity{};
  auto sid=current_user_sid();
  if(sid.size()>sizeof(identity.Value.AccountSid.Data) ||
      !::CopySid(sizeof(identity.Value.AccountSid.Data),identity.Value.AccountSid.Data,sid.data()))
    return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  identity.Type=WINBIO_ID_TYPE_SID;identity.Value.AccountSid.Size=static_cast<ULONG>(sid.size());
  WINBIO_SESSION_HANDLE session=0;
  const HRESULT opened=::WinBioAsyncOpenSession(WINBIO_TYPE_FINGERPRINT,WINBIO_POOL_SYSTEM,
      WINBIO_FLAG_DEFAULT,nullptr,0,nullptr,WINBIO_ASYNC_NOTIFY_CALLBACK,nullptr,0,
      [](PWINBIO_ASYNC_RESULT value){
        // map和本回调共同拥有同一状态；迟到回调不会访问已返回的栈或UserAuth对象。 / Map and this callback have the same status; late callbacks will not access the returned stack or UserAuth object.
        auto callback=static_cast<Biometric *>(value->UserData)->shared_from_this();
        {
          std::lock_guard<std::mutex> guard(callback->mutex);
          if(value->Operation==WINBIO_OPERATION_VERIFY){callback->matched=SUCCEEDED(value->ApiStatus)&&value->Parameters.Verify.Match!=FALSE;callback->verified=true;}
          else if(value->Operation==WINBIO_OPERATION_CLOSE){callback->closed=SUCCEEDED(value->ApiStatus);callback->close_completed=true;callback->close_accepted=false;}
        }
        ::WinBioFree(value);callback->ready.notify_all();
      },state.get(),FALSE,&session);
  if(FAILED(opened))return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  {std::lock_guard<std::mutex> guard(state->mutex);state->session=static_cast<std::uintptr_t>(session);}
  const HRESULT started=state->cancelled.load()?E_ABORT:
      ::WinBioVerify(session,&identity,WINBIO_SUBTYPE_ANY,nullptr,nullptr,nullptr);
  bool revoked=state->cancelled.load();
  {
    std::unique_lock<std::mutex> guard(state->mutex);state->verify_accepted=SUCCEEDED(started);
    if(SUCCEEDED(started)){
      const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(60);
      while(!state->verified&&!state->cancelled.load()&&std::chrono::steady_clock::now()<deadline)
        state->ready.wait_for(guard,std::chrono::milliseconds(25));
      revoked=state->cancelled.load()||!state->verified;
    }
  }
  if(revoked)(void)::WinBioCancel(session);
  close_biometric(state);
  std::unique_lock<std::mutex> guard(state->mutex);
  const bool completed=state->ready.wait_for(guard,std::chrono::seconds(30),[&]{
    return state->drained() || (state->close_completed&&!state->closed);
  });
  if(!completed||!state->drained())return CITIZENSDK_ERROR_UNAVAILABLE;
  if(revoked||state->cancelled.load())return CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED;
  return SUCCEEDED(started)&&state->verified&&state->matched?CITIZENSDK_OK:CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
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
    prune_biometrics_locked();
    if (const auto biometric = biometric_.find(host_operation_id); biometric != biometric_.end()) {
      biometric->second->cancelled.store(true);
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
  std::vector<std::shared_ptr<Biometric>> retired;
  {
    std::lock_guard<std::mutex> guard(lock_);
    ids.reserve(pending_.size());
    for (const auto &entry : pending_) ids.push_back(entry.first);
    prune_biometrics_locked();
    for (const auto &entry : biometric_) {
      entry.second->cancelled.store(true);
      // 只有认证函数已返回且无回调借用时才重试关闭，不与VERIFY派发竞态。 / ONLY WHEN THE AUTHENTICATION FUNCTION HAS BEEN RETURNED AND THERE IS NO RETURN BORROWING, IT WILL TRY TO CLOSE IT, AND IT WILL NOT DISPUT WITH VERIFY DISPUT.
      if(entry.second.use_count()==1)retired.push_back(entry.second);
    }
  }
  for (const auto id : ids) (void)cancel(id);
  for(const auto &state:retired)close_biometric(state);
}

}  // namespace citizen_sdk::windows
