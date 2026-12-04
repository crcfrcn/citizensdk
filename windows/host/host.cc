// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

// 以已验证目录句柄读取Windows链资产，拒绝链接、替换和不可信文件。 / Read Windows chain assets with the verified directory handle and reject links, replacements and untrustworthy files.

#include "host.hpp"
#include <algorithm>

#include "../../core/cpp/input.hpp"

namespace citizen_sdk::windows {

Assets Assets::load(const std::filesystem::path &root,const std::string &country) {
  require(country.size()==2 && std::all_of(country.begin(),country.end(),[](char c){return c>='A'&&c<='Z';}),CITIZENSDK_ERROR_INVALID_ARGUMENT,"Invalid country code");
  auto code=country;for(char &c:code)c=static_cast<char>(c+32);
  // 安装资产可归安装者所有，但只允许从逐级验证的目录句柄读取； / The installation assets can be owned by the installer, but they are only allowed to be read from the level-by-level verified directory handle;
  // 不通过路径回退，不跟随 reparse point，不把 checkpoint 当普通缓存。 / Don't go back through the path, don't follow the reparse point, and don't treat the checkpoint as an ordinary cache.
  try {
    auto directory = Directory::assets(root);
    Assets result{directory.read("citizenchain-"+code+".json",input_limits::kMaximumAssetBytes)};
    require(!result.network_config.empty(),
            CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK packaged chain asset is empty");
    return result;
  } catch (const HostError &error) {
    if (error.code() == CITIZENSDK_ERROR_INVALID_ARGUMENT ||
        error.code() == CITIZENSDK_ERROR_UNSUPPORTED) throw;
    // 资产缺失、被替换或不可信统一映射现有 INTEGRITY 合同，不泄露系统路径。 / MISSING, REPLACED OR UNRELIABLE ASSETS UNIFORMLY MAP THE EXISTING INTEGRITY CONTRACT, AND THE SYSTEM PATH IS NOT DISCLOSED.
    throw HostError(CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK packaged chain asset is unavailable or untrusted");
  }
}

}  // namespace citizen_sdk::windows

// 以有效用户身份、ACL和相对句柄实现Windows私有目录及文件访问。 / Realize Windows private directory and file access with valid user identity, ACL and relative handle.


#include <aclapi.h>
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstring>
#include <limits>

namespace citizen_sdk::windows {
namespace {

// NtCreateFile 的官方选项；仅在此系统适配内使用，不定义另一套文件协议。 / The official option of NtCreateFile; only used in this system adaptation, does not define another set of file protocols.
constexpr ULONG kDirectory = 0x00000001;
constexpr ULONG kWriteThrough = 0x00000002;
constexpr ULONG kSynchronous = 0x00000020;
constexpr ULONG kNonDirectory = 0x00000040;
constexpr ULONG kOpenReparsePoint = 0x00200000;
constexpr NTSTATUS kNameMissing = static_cast<NTSTATUS>(0xc0000034u);
constexpr NTSTATUS kPathMissing = static_cast<NTSTATUS>(0xc000003au);

class LocalMemory final {
 public:
  ~LocalMemory() { if (value != nullptr) ::LocalFree(value); }
  PSECURITY_DESCRIPTOR value{};
};

void valid_component(const std::wstring &name) {
  require(!name.empty() && name.size() <= 255 && name != L"." && name != L".." &&
              name.back() != L'.' && name.back() != L' ' &&
              name.find_first_of(L"\\/:*?\"<>|") == std::wstring::npos &&
              name.find(L'\0') == std::wstring::npos &&
              std::none_of(name.begin(), name.end(), [](wchar_t c) { return c < 32; }),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK file component is invalid");
  // Win32 接口接收 UTF-16；不能让未配对 surrogate 以另一种名字到达文件系统。 / Win32 interface receives UTF-16; unpaired surrogate cannot be allowed to reach the file system with another name.
  for (std::size_t index = 0; index < name.size(); ++index) {
    const auto unit = static_cast<uint16_t>(name[index]);
    if (unit >= 0xd800 && unit <= 0xdbff) {
      require(index + 1 < name.size() && name[index + 1] >= 0xdc00 && name[index + 1] <= 0xdfff,
              CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK file component is not UTF-16");
      ++index;
    } else {
      require(unit < 0xdc00 || unit > 0xdfff, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenSDK file component is not UTF-16");
    }
  }
  std::wstring base = name.substr(0, name.find(L'.'));
  std::transform(base.begin(), base.end(), base.begin(), [](wchar_t c) {
    return c >= L'a' && c <= L'z' ? static_cast<wchar_t>(c - L'a' + L'A') : c;
  });
  const bool port = base.size() == 4 && (base.compare(0, 3, L"COM") == 0 ||
      base.compare(0, 3, L"LPT") == 0) &&
      ((base[3] >= L'1' && base[3] <= L'9') || base[3] == L'\u00b9' ||
       base[3] == L'\u00b2' || base[3] == L'\u00b3');
  require(!port && base != L"CON" && base != L"PRN" && base != L"AUX" &&
              base != L"NUL" && base != L"CONIN$" && base != L"CONOUT$",
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK device names are forbidden");
}

}  // namespace

Bytes current_user_sid() {
  HANDLE raw = nullptr;
  // 以实际调用线程身份为准；没有 impersonation token 才使用进程 token。 / Subject to the actual calling thread identity; process token is used without impersonation token.
  if (!::OpenThreadToken(::GetCurrentThread(), TOKEN_QUERY, TRUE, &raw)) {
    require(::GetLastError() == ERROR_NO_TOKEN &&
                ::OpenProcessToken(::GetCurrentProcess(), TOKEN_QUERY, &raw),
            CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK user identity is unavailable");
  }
  UniqueHandle token(raw);
  DWORD size = 0;
  (void)::GetTokenInformation(token.get(), TokenUser, nullptr, 0, &size);
  require(size >= sizeof(TOKEN_USER) && size <= 65536,
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK user identity size is invalid");
  Bytes data(size);
  require(::GetTokenInformation(token.get(), TokenUser, data.data(), size, &size) &&
              ::IsValidSid(reinterpret_cast<TOKEN_USER *>(data.data())->User.Sid),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK user identity is invalid");
  PSID sid = reinterpret_cast<TOKEN_USER *>(data.data())->User.Sid;
  Bytes result(::GetLengthSid(sid));
  require(::CopySid(static_cast<DWORD>(result.size()), result.data(), sid),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK user identity copy failed");
  return result;
}

namespace {

class PrivateSecurity final {
 public:
  explicit PrivateSecurity(const Bytes &sid)
      : acl_(sizeof(ACL) + sizeof(ACCESS_ALLOWED_ACE) - sizeof(DWORD) + sid.size()) {
    require(::InitializeSecurityDescriptor(&descriptor_, SECURITY_DESCRIPTOR_REVISION) &&
                ::InitializeAcl(reinterpret_cast<ACL *>(acl_.data()),
                                static_cast<DWORD>(acl_.size()), ACL_REVISION) &&
                ::AddAccessAllowedAceEx(reinterpret_cast<ACL *>(acl_.data()), ACL_REVISION,
                                        0, FILE_ALL_ACCESS, const_cast<uint8_t *>(sid.data())) &&
                ::SetSecurityDescriptorOwner(&descriptor_, const_cast<uint8_t *>(sid.data()), FALSE) &&
                ::SetSecurityDescriptorDacl(&descriptor_, TRUE,
                                           reinterpret_cast<ACL *>(acl_.data()), FALSE) &&
                ::SetSecurityDescriptorControl(&descriptor_, SE_DACL_PROTECTED, SE_DACL_PROTECTED),
            CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK private security descriptor failed");
  }
  PSECURITY_DESCRIPTOR get() noexcept { return &descriptor_; }
 private:
  SECURITY_DESCRIPTOR descriptor_{};
  Bytes acl_;
};

UniqueHandle create_relative(HANDLE parent, const std::wstring &name, DWORD access,
                             ULONG disposition, ULONG options,
                             PSECURITY_DESCRIPTOR security, DWORD share,
                             bool missing_allowed) {
  require(name.size() <= (std::numeric_limits<USHORT>::max() / sizeof(wchar_t)),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK path is too long");
  UNICODE_STRING object_name{};
  object_name.Buffer = const_cast<wchar_t *>(name.data());
  object_name.Length = static_cast<USHORT>(name.size() * sizeof(wchar_t));
  object_name.MaximumLength = object_name.Length;
  OBJECT_ATTRIBUTES attributes{};
  attributes.Length = sizeof(attributes);
  attributes.RootDirectory = parent;
  attributes.ObjectName = &object_name;
  attributes.Attributes = OBJ_CASE_INSENSITIVE;
  attributes.SecurityDescriptor = security;
  IO_STATUS_BLOCK status_block{};
  HANDLE raw = INVALID_HANDLE_VALUE;
  const NTSTATUS result = ::NtCreateFile(&raw, access | SYNCHRONIZE | READ_CONTROL |
      FILE_READ_ATTRIBUTES, &attributes, &status_block, nullptr, FILE_ATTRIBUTE_NORMAL,
      share, disposition, options | kSynchronous | kOpenReparsePoint, nullptr, 0);
  if (missing_allowed && (result == kNameMissing || result == kPathMissing)) return UniqueHandle{};
  require(result != static_cast<NTSTATUS>(0xc0000043u), CITIZENSDK_ERROR_BUSY,
          "CitizenSDK file has a conflicting open handle");
  require(result >= 0, CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK relative file open failed");
  return UniqueHandle(raw);
}

void verify_kind(HANDLE file, bool directory) {
  FILE_ATTRIBUTE_TAG_INFO attributes{};
  FILE_STANDARD_INFO standard{};
  require(::GetFileType(file) == FILE_TYPE_DISK &&
              ::GetFileInformationByHandleEx(file, FileAttributeTagInfo, &attributes, sizeof(attributes)) &&
              ::GetFileInformationByHandleEx(file, FileStandardInfo, &standard, sizeof(standard)) &&
              (attributes.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) == 0 &&
              ((attributes.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0) == directory &&
              (standard.Directory != FALSE) == directory && !standard.DeletePending &&
              (directory || standard.NumberOfLinks == 1),
          CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK file must be an ordinary local object with one link");
}

void verify_volume(HANDLE file) {
  DWORD flags = 0;
  require(::GetVolumeInformationByHandleW(file, nullptr, 0, nullptr, nullptr, &flags,
                                         nullptr, 0) && (flags & FILE_PERSISTENT_ACLS) != 0,
          CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK storage requires persistent file ACLs");
  std::array<wchar_t, 32768> path{};
  const DWORD length = ::GetFinalPathNameByHandleW(file, path.data(),
      static_cast<DWORD>(path.size()), FILE_NAME_NORMALIZED | VOLUME_NAME_GUID);
  require(length > 0 && length < path.size(), CITIZENSDK_ERROR_UNAVAILABLE,
          "CitizenSDK local volume identity is unavailable");
  const std::wstring resolved(path.data(), length);
  const auto end = resolved.find(L"}\\");
  require(resolved.compare(0, 11, L"\\\\?\\Volume{") == 0 && end != std::wstring::npos,
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK remote volumes are forbidden");
  const UINT type = ::GetDriveTypeW(resolved.substr(0, end + 2).c_str());
  require(type == DRIVE_FIXED || type == DRIVE_REMOVABLE,
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK storage must use a local disk");
  (void)Directory::identity(file);
}

}  // namespace

Directory::Directory(const std::filesystem::path &path, bool private_state)
    : user_sid_(current_user_sid()), private_state_(private_state) {
  // 版本宏只控制编译；实际最低系统必须读 ntdll 返回的 OS 版本，不依赖应用 manifest。 / The version macro only controls the compilation; the actual minimum system must read the OS version returned by ntdll, which does not depend on the application manifest.
  using GetVersion = NTSTATUS(NTAPI *)(OSVERSIONINFOW *);
  const auto address = ::GetProcAddress(::GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion");
  GetVersion get_version = nullptr;
  static_assert(sizeof(get_version) == sizeof(address));
  std::memcpy(&get_version, &address, sizeof(get_version));
  OSVERSIONINFOW version{};
  version.dwOSVersionInfoSize = sizeof(version);
  require(get_version != nullptr && get_version(&version) >= 0 &&
              (version.dwMajorVersion > 10 ||
               (version.dwMajorVersion == 10 && version.dwBuildNumber >= 22000)),
          CITIZENSDK_ERROR_UNSUPPORTED, "CitizenSDK requires Windows 11 or later");
  auto preferred = path;
  preferred.make_preferred();
  std::wstring input = preferred.native();
  // Rust规范路径带有此Win32前缀；去除后仍执行原本地盘符与逐级句柄检查。
  // Rust canonical paths use this prefix; retain local-drive and handle checks.
  if (input.compare(0, 4, L"\\\\?\\") == 0) input.erase(0, 4);
  require(input.size() >= 3 && input.size() < 32760 &&
              ((input[0] >= L'A' && input[0] <= L'Z') || (input[0] >= L'a' && input[0] <= L'z')) &&
              input[1] == L':' && input[2] == L'\\' && input.find(L'\0') == std::wstring::npos &&
              input.find(L'/') == std::wstring::npos,
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK storage root must be a local absolute path");
  PrivateSecurity security(user_sid_);
  handles_.push_back(create_relative(nullptr, L"\\??\\" + input.substr(0, 3),
      FILE_LIST_DIRECTORY | FILE_TRAVERSE, 1, kDirectory, nullptr,
      FILE_SHARE_READ | FILE_SHARE_WRITE, false));
  verify_kind(handle(), true);
  verify_volume(handle());
  std::size_t begin = 3;
  while (begin < input.size()) {
    const std::size_t slash = input.find(L'\\', begin);
    const std::size_t end = slash == std::wstring::npos ? input.size() : slash;
    const auto component = input.substr(begin, end - begin);
    valid_component(component);
    // 每一级都由父 HANDLE 打开，保留祖先句柄且不分享删除，避免验证后换路径。 / EACH LEVEL IS OPENED BY THE PARENT HANDLE, RETAINING THE ANCESTOR HANDLE AND NOT SHARING AND DELETING, TO AVOID CHANGING THE PATH AFTER VERIFICATION.
    auto next = create_relative(handle(), component, FILE_LIST_DIRECTORY | FILE_TRAVERSE,
        private_state_ ? 3 : 1, kDirectory, private_state_ ? security.get() : nullptr,
        FILE_SHARE_READ | FILE_SHARE_WRITE, false);
    verify_kind(next.get(), true);
    handles_.push_back(std::move(next));
    begin = end + 1;
  }
  require(handles_.size() > 1, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK volume root cannot be a data directory");
  verify_volume(handle());
  verify();
}

void Directory::verify_security(HANDLE file) const {
  LocalMemory descriptor;
  PSID owner = nullptr;
  PACL acl = nullptr;
  SECURITY_DESCRIPTOR_CONTROL control{};
  DWORD revision = 0;
  require(::GetSecurityInfo(file, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION |
              DACL_SECURITY_INFORMATION, &owner, nullptr, &acl, nullptr, &descriptor.value) == ERROR_SUCCESS &&
              owner != nullptr && ::IsValidSid(owner) &&
              ::EqualSid(owner, const_cast<uint8_t *>(user_sid_.data())) && acl != nullptr &&
              ::IsValidAcl(acl) && acl->AceCount == 1 &&
              ::GetSecurityDescriptorControl(descriptor.value, &control, &revision) &&
              (control & SE_DACL_PROTECTED) != 0,
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK storage owner or protected DACL differs");
  void *entry = nullptr;
  require(::GetAce(acl, 0, &entry), CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK storage ACE is unavailable");
  const auto *ace = static_cast<ACCESS_ALLOWED_ACE *>(entry);
  require(ace->Header.AceType == ACCESS_ALLOWED_ACE_TYPE && ace->Header.AceFlags == 0 &&
              ace->Header.AceSize >= offsetof(ACCESS_ALLOWED_ACE, SidStart) + 8 &&
              ace->Mask == FILE_ALL_ACCESS && ::IsValidSid(const_cast<DWORD *>(&ace->SidStart)) &&
              ::GetLengthSid(const_cast<DWORD *>(&ace->SidStart)) <=
                  ace->Header.AceSize - offsetof(ACCESS_ALLOWED_ACE, SidStart) &&
              ::EqualSid(const_cast<DWORD *>(&ace->SidStart), const_cast<uint8_t *>(user_sid_.data())),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK storage must have only its user ACE");
}

void Directory::verify() const {
  require(!handles_.empty(), CITIZENSDK_ERROR_STORAGE, "CitizenSDK directory is closed");
  const Bytes effective = current_user_sid();
  require(effective == user_sid_, CITIZENSDK_ERROR_PERMISSION_DENIED,
          "CitizenSDK storage identity changed");
  for (const auto &entry : handles_) verify_kind(entry.get(), true);
  if (private_state_) verify_security(handle());
}

FILE_ID_INFO Directory::identity(HANDLE file) {
  FILE_ID_INFO result{};
  require(::GetFileInformationByHandleEx(file, FileIdInfo, &result, sizeof(result)),
          CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK stable file identity is unavailable");
  return result;
}

bool Directory::same_identity(const FILE_ID_INFO &left, const FILE_ID_INFO &right) noexcept {
  return left.VolumeSerialNumber == right.VolumeSerialNumber &&
      std::memcmp(left.FileId.Identifier, right.FileId.Identifier, sizeof(left.FileId.Identifier)) == 0;
}

void Directory::verify_file(HANDLE file) const {
  verify();
  verify_kind(file, false);
  if (private_state_) verify_security(file);
  require(identity(file).VolumeSerialNumber == identity(handle()).VolumeSerialNumber,
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK file escaped its storage volume");
}

UniqueHandle Directory::open_relative(const std::wstring &name, DWORD access,
                                      ULONG disposition, bool missing_allowed) const {
  valid_component(name);
  verify();
  require(disposition >= 1 && disposition <= 3 &&
              (private_state_ || (disposition == 1 && (access & ~GENERIC_READ) == 0)),
          CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK asset directories are read-only");
  PrivateSecurity security(user_sid_);
  auto result = create_relative(handle(), name, access, disposition,
      kNonDirectory | (private_state_ ? kWriteThrough : 0),
      private_state_ ? security.get() : nullptr,
      private_state_ ? FILE_SHARE_READ | FILE_SHARE_WRITE : FILE_SHARE_READ,
      missing_allowed);
  if (result) verify_file(result.get());
  return result;
}

UniqueHandle Directory::open(const std::wstring &name, DWORD access, ULONG disposition) const {
  return open_relative(name, access, disposition, false);
}

std::optional<UniqueHandle> Directory::find(const std::wstring &name, DWORD access) const {
  auto result = open_relative(name, access, 1, true);
  if (!result) return std::nullopt;
  return std::optional<UniqueHandle>(std::move(result));
}

void Directory::remove(const std::wstring &name) const {
  require(private_state_, CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK assets cannot be deleted");
  auto file = find(name, DELETE | GENERIC_READ | GENERIC_WRITE);
  if (!file) return;
  // 不关闭目标后再使用 DeleteFile(path)：删除对象必须仍是被核验的同一句柄。 / Use DeleteFile(path) without closing the target: the deleted object must still be the same handle as the verified one.
  FILE_DISPOSITION_INFO disposition{TRUE};
  require(::SetFileInformationByHandle(file->get(), FileDispositionInfo, &disposition, sizeof(disposition)),
          CITIZENSDK_ERROR_STORAGE, "CitizenSDK handle-bound deletion failed");
}

std::wstring Directory::utf16(const std::string &value) {
  require(value.size() <= static_cast<std::size_t>(std::numeric_limits<int>::max()) &&
              value.find('\0') == std::string::npos, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK file name is not bounded UTF-8");
  const int size = ::MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, value.data(),
                                       static_cast<int>(value.size()), nullptr, 0);
  require(size > 0, CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK file name is not UTF-8");
  std::wstring result(static_cast<std::size_t>(size), L'\0');
  require(::MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, value.data(),
              static_cast<int>(value.size()), result.data(), size) == size,
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK file name decoding failed");
  return result;
}

Bytes Directory::read(const std::string &name, std::size_t maximum) const {
  auto file = open(utf16(name));
  LARGE_INTEGER size{};
  require(::GetFileSizeEx(file.get(), &size) && size.QuadPart >= 0 &&
              static_cast<uint64_t>(size.QuadPart) <= maximum,
          CITIZENSDK_ERROR_INTEGRITY, "CitizenSDK file exceeds its size bound");
  Bytes result(static_cast<std::size_t>(size.QuadPart));
  std::size_t offset = 0;
  while (offset < result.size()) {
    const DWORD count = static_cast<DWORD>(std::min<std::size_t>(result.size() - offset, 1024 * 1024));
    DWORD actual = 0;
    require(::ReadFile(file.get(), result.data() + offset, count, &actual, nullptr) && actual > 0,
            CITIZENSDK_ERROR_STORAGE, "CitizenSDK file read failed");
    offset += actual;
  }
  verify_file(file.get());
  return result;
}

}  // namespace citizen_sdk::windows

// 管理SDK隐藏调度窗口、UI队列和销毁时待完成回调。 / Manage SDK to hide scheduling windows, UI queues and callbacks to be completed when destroyed.


#include <windows.h>
#include <commctrl.h>
#include <exception>
#include <mutex>
#include <string>
#include <unordered_map>
#include <utility>

namespace citizen_sdk::windows {

struct WindowParent final {
  HWND hwnd{};
  bool alive{false};
  std::shared_ptr<WindowParent> *callback_owner{};
};

struct WindowState final {
  std::mutex lock;
  std::thread::id ui_thread;
  DWORD thread_id{};
  HWND dispatcher{};
  HINSTANCE module{};
  std::wstring class_name;  // 仅非秘密的 Win32 类标识。 / Only non-secret Win32 class identification.
  bool registered{false};
  std::shared_ptr<WindowParent> parent;
  std::unordered_map<UINT_PTR, std::function<void()>> pending;
  UINT_PTR next{1};
  std::size_t leases{};
  std::size_t dispatching{};
  bool enabled{false};
  bool visible{false};
  bool closing{false};
  bool retirement_queued{false};
  bool retiring_ui{false};
  bool retired{false};
};

namespace {
constexpr UINT kInvoke = WM_APP + 1;
constexpr UINT kRetire = WM_APP + 2;

LRESULT CALLBACK parent_proc(HWND hwnd, UINT message, WPARAM wp, LPARAM lp,
                             UINT_PTR identity, DWORD_PTR data) noexcept {
  auto *owner = reinterpret_cast<std::shared_ptr<WindowParent> *>(data);
  const auto parent = *owner;
  if (message == WM_DESTROY) parent->alive = false;
  if (message == WM_NCDESTROY) {
    parent->alive = false;
    parent->hwnd = nullptr;
    parent->callback_owner = nullptr;
    RemoveWindowSubclass(hwnd, parent_proc, identity);
    const LRESULT result = DefSubclassProc(hwnd, message, wp, lp);
    delete owner;
    return result;
  }
  return DefSubclassProc(hwnd, message, wp, lp);
}

bool remove_parent(const std::shared_ptr<WindowParent> &parent) noexcept {
  if (!parent || parent->callback_owner == nullptr) return true;
  if (!RemoveWindowSubclass(parent->hwnd, parent_proc,
                            reinterpret_cast<UINT_PTR>(parent.get()))) {
    return false;
  }
  delete parent->callback_owner;
  parent->callback_owner = nullptr;
  parent->alive = false;
  parent->hwnd = nullptr;
  return true;
}

citizensdk_error_code_t retire_on_ui(WindowState &state) noexcept {
  if (std::this_thread::get_id() != state.ui_thread) return CITIZENSDK_ERROR_BUSY;
  std::shared_ptr<WindowParent> parent;
  HWND dispatcher{};
  {
    std::lock_guard<std::mutex> guard(state.lock);
    state.retirement_queued = false;
    if (state.retired) return CITIZENSDK_OK;
    if (state.leases != 0 || state.dispatching != 0 || !state.pending.empty()) return CITIZENSDK_ERROR_BUSY;
    state.retiring_ui = true;
    parent = state.parent;
    dispatcher = state.dispatcher;
  }
  const auto retryable = [&state]() noexcept {
    std::lock_guard<std::mutex> guard(state.lock);
    state.retiring_ui = false;
    return CITIZENSDK_ERROR_UNAVAILABLE;
  };
  if (!remove_parent(parent)) return retryable();
  if (dispatcher != nullptr) {
    MSG obsolete{};
    // 门禁已拒绝新投递，且 pending 为空；只移除该 SDK 窗口自己的旧通知。 / The access control has rejected the new delivery, and the pending is empty; only the old notification of the SDK window itself is removed.
    while (PeekMessageW(&obsolete, dispatcher, kInvoke, kRetire, PM_REMOVE)) {}
  }
  if (dispatcher != nullptr && !DestroyWindow(dispatcher)) {
    return retryable();
  }
  if (state.registered && !UnregisterClassW(state.class_name.c_str(), state.module)) {
    return retryable();
  }
  state.registered = false;
  std::lock_guard<std::mutex> guard(state.lock);
  state.dispatcher = nullptr;
  state.parent.reset();
  state.retired = true;
  return CITIZENSDK_OK;
}

LRESULT CALLBACK dispatch_proc(HWND hwnd, UINT message, WPARAM wp,
                               LPARAM lp) noexcept {
  auto *state = reinterpret_cast<WindowState *>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
  if (message == WM_NCCREATE) {
    auto *create = reinterpret_cast<CREATESTRUCTW *>(lp);
    state = static_cast<WindowState *>(create->lpCreateParams);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(state));
  }
  if (state != nullptr && message == kInvoke) {
    std::function<void()> action;
    try {
      {
        std::lock_guard<std::mutex> guard(state->lock);
        const auto found = state->pending.find(static_cast<UINT_PTR>(wp));
        if (found == state->pending.end()) return 0;
        action = std::move(found->second);
        state->pending.erase(found);
        ++state->dispatching;
      }
      action();
      {
        std::lock_guard<std::mutex> guard(state->lock);
        --state->dispatching;
      }
    } catch (...) { std::terminate(); }
    return 0;
  }
  if (state != nullptr && message == kRetire) {
    (void)retire_on_ui(*state);
    return 0;
  }
  if (state != nullptr && message == WM_NCDESTROY) {
    std::lock_guard<std::mutex> guard(state->lock);
    // 未经 retire 销毁调度窗口不能静默遗弃唯一的清理回调。 / Destroy the scheduling window without retire. You can't silently abandon the only cleanup callback.
    if (state->leases != 0 || state->dispatching != 0 || !state->pending.empty()) {
      std::terminate();
    }
    state->dispatcher = nullptr;
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
  }
  return DefWindowProcW(hwnd, message, wp, lp);
}

bool post(const std::shared_ptr<WindowState> &state,
          std::function<void()> action) noexcept {
  if (!state || !action) return false;
  try {
    // UI 调用也排队：不能在 WM_DESTROY 栈中执行完成回调并提前释放 WndProc owner。 / UI calls are also queued up: the completion of the callback cannot be executed in the WM_DESTROY stack and the WndProc owner cannot be released in advance.
    std::unique_lock<std::mutex> guard(state->lock);
    if (state->retired || state->retiring_ui || state->dispatcher == nullptr || state->next == 0) return false;
    const UINT_PTR identity = state->next;
    state->next = identity == std::numeric_limits<UINT_PTR>::max() ? 0 : identity + 1;
    state->pending.emplace(identity, std::move(action));
    if (!PostMessageW(state->dispatcher, kInvoke, identity, 0)) {
      action = std::move(state->pending.at(identity));
      state->pending.erase(identity);
      guard.unlock();
      return false;
    }
    return true;
  } catch (...) { return false; }
}
}  // namespace

WindowLease::WindowLease(std::shared_ptr<WindowState> state,
                         std::shared_ptr<WindowParent> parent)
    : state_(std::move(state)), parent_(std::move(parent)) {}
WindowLease::WindowLease(WindowLease &&other) noexcept
    : state_(std::move(other.state_)), parent_(std::move(other.parent_)) {}
WindowLease &WindowLease::operator=(WindowLease &&other) noexcept {
  if (this != &other) { clear(); state_ = std::move(other.state_); parent_ = std::move(other.parent_); }
  return *this;
}
WindowLease::~WindowLease() { clear(); }
void WindowLease::clear() noexcept {
  if (state_) {
    std::lock_guard<std::mutex> guard(state_->lock);
    if (state_->leases == 0) std::terminate();
    --state_->leases;
  }
  parent_.reset();
  state_.reset();
}
bool WindowLease::on_ui_thread() const noexcept {
  return state_ && std::this_thread::get_id() == state_->ui_thread;
}
bool WindowLease::valid() const noexcept {
  return on_ui_thread() && parent_ && parent_->alive;
}
void *WindowLease::get() const noexcept { return valid() ? parent_->hwnd : nullptr; }
bool WindowLease::invoke(std::function<void()> action) const noexcept {
  return post(state_, std::move(action));
}

WindowRef::WindowRef(void *hwnd, std::thread::id ui_thread, bool enabled)
    : state_(std::make_shared<WindowState>()) {
  state_->ui_thread = ui_thread;
  state_->thread_id = GetCurrentThreadId();
  state_->enabled = enabled;
  if (!enabled) {
    require(hwnd == nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
            "chain-only Host must not configure a wallet window");
    state_->retired = true;
    return;
  }
  require(on_ui_thread(), CITIZENSDK_ERROR_BUSY, "wallet Host requires its UI thread");
  try {
  HINSTANCE module{};
  require(GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(&dispatch_proc), &module) != FALSE,
          CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK module is unavailable");
  state_->module = module;
  state_->class_name = L"CitizenSDK.Dispatcher." + std::to_wstring(reinterpret_cast<UINT_PTR>(state_.get()));
  WNDCLASSEXW type{};
  type.cbSize = sizeof(type);
  type.hInstance = module;
  type.lpfnWndProc = dispatch_proc;
  type.lpszClassName = state_->class_name.c_str();
  require(RegisterClassExW(&type) != 0, CITIZENSDK_ERROR_UNAVAILABLE,
          "CitizenSDK dispatcher class is unavailable");
  state_->registered = true;
  state_->dispatcher = CreateWindowExW(0, state_->class_name.c_str(), L"", 0, 0, 0, 0, 0,
                                       HWND_MESSAGE, nullptr, module, state_.get());
  require(state_->dispatcher != nullptr, CITIZENSDK_ERROR_UNAVAILABLE,
          "CitizenSDK dispatcher window is unavailable");
  USEROBJECTFLAGS flags{};
  DWORD required{};
  state_->visible = GetUserObjectInformationW(GetProcessWindowStation(), UOI_FLAGS,
      &flags, sizeof(flags), &required) != FALSE && (flags.dwFlags & WSF_VISIBLE) != 0;
  const auto code = set(hwnd);
  if (code != CITIZENSDK_OK) {
    throw HostError(code, "CitizenSDK parent window is invalid");
  }
  } catch (...) {
    state_->closing = true;
    if (retire_on_ui(*state_) != CITIZENSDK_OK) std::terminate();
    throw;
  }
}

WindowRef::~WindowRef() {
  if (state_ && retire() != CITIZENSDK_OK) std::terminate();
}
bool WindowRef::on_ui_thread() const noexcept {
  return std::this_thread::get_id() == state_->ui_thread;
}
bool WindowRef::available() const noexcept {
  std::lock_guard<std::mutex> guard(state_->lock);
  return state_->enabled && state_->visible && !state_->closing && !state_->retired;
}
bool WindowRef::invoke(std::function<void()> action) const noexcept {
  return post(state_, std::move(action));
}
citizensdk_error_code_t WindowRef::set(void *value) noexcept {
  if (!state_->enabled) return value == nullptr ? CITIZENSDK_OK : CITIZENSDK_ERROR_UNSUPPORTED;
  if (!on_ui_thread()) return CITIZENSDK_ERROR_BUSY;
  try {
    {
      std::lock_guard<std::mutex> guard(state_->lock);
      if (state_->closing || state_->retired) return CITIZENSDK_ERROR_INVALID_STATE;
      if (state_->leases != 0) return CITIZENSDK_ERROR_BUSY;
    }
    const HWND hwnd = static_cast<HWND>(value);
    if (hwnd != nullptr) {
      DWORD process{};
      const DWORD thread = GetWindowThreadProcessId(hwnd, &process);
      if (thread != state_->thread_id || process != GetCurrentProcessId() ||
          GetAncestor(hwnd, GA_ROOT) != hwnd) return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    }
    const auto parent = std::make_shared<WindowParent>();
    parent->hwnd = hwnd;
    parent->alive = true;
    if (hwnd != nullptr) {
      parent->callback_owner = new std::shared_ptr<WindowParent>(parent);
      if (!SetWindowSubclass(hwnd, parent_proc, reinterpret_cast<UINT_PTR>(parent.get()),
                             reinterpret_cast<DWORD_PTR>(parent->callback_owner))) {
        delete parent->callback_owner;
        parent->callback_owner = nullptr;
        return CITIZENSDK_ERROR_UNAVAILABLE;
      }
    }
    if (!remove_parent(state_->parent)) {
      if (!remove_parent(parent)) std::terminate();
      return CITIZENSDK_ERROR_UNAVAILABLE;
    }
    state_->parent = parent;
    return CITIZENSDK_OK;
  } catch (...) { return map_exception(); }
}
WindowLease WindowRef::acquire() const noexcept {
  if (!on_ui_thread()) return {};
  try {
    std::lock_guard<std::mutex> guard(state_->lock);
    if (!state_->enabled || state_->closing || state_->retired ||
        !state_->parent || !state_->parent->alive) return {};
    ++state_->leases;
    return WindowLease(state_, state_->parent);
  } catch (...) { return {}; }
}
citizensdk_error_code_t WindowRef::retire() noexcept {
  try {
    {
      std::lock_guard<std::mutex> guard(state_->lock);
      if (state_->retired) return CITIZENSDK_OK;
      if (state_->retiring_ui) return CITIZENSDK_ERROR_BUSY;
      state_->closing = true;
      if (!on_ui_thread()) {
        if (!state_->retirement_queued) {
          if (!PostMessageW(state_->dispatcher, kRetire, 0, 0)) {
            return CITIZENSDK_ERROR_UNAVAILABLE;
          }
          state_->retirement_queued = true;
        }
        return CITIZENSDK_ERROR_BUSY;
      }
    }
    return retire_on_ui(*state_);
  } catch (...) { return CITIZENSDK_ERROR_INTERNAL; }
}

}  // namespace citizen_sdk::windows
