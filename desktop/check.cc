// Windows resource contracts link the same native objects as the packaged DLL.
#include "windows.cc"

#ifndef CITIZENSDK_CHECK
#error "Select a Windows native contract"
#endif

// 提供Windows测试的安全临时目录和金库夹具。 / Provide secure temporary catalogs and vault fixtures for Windows testing.

#ifndef WINDOWS_SUPPORT_HPP
#define WINDOWS_SUPPORT_HPP

#include <windows.h>
#include <winternl.h>
#include <bcrypt.h>
#include <sddl.h>
#include <array>
#include <cstdlib>
#include <cstdio>
#include <exception>
#include <filesystem>
#include <memory>
#include <stdexcept>
#include <string>

namespace citizen_sdk::windows::test {

// 测试只在调用方给定的中央任务根下创建随机子目录。清理通过同一个 / The test only creates random subdirectories under the central task root given by the caller. Clean up through the same
// 已打开目录句柄逐级进行，不递归跟随路径、链接或 reparse point。 / The open directory handle is carried out step by step, without recursively following the path, link or reparse point.
class TempDirectory final {
 public:
  explicit TempDirectory(const std::string &label) {
    static const bool exception_diagnostics_installed = [] {
      std::set_terminate([]() noexcept {
        if (const auto failure = std::current_exception()) {
          try {
            std::rethrow_exception(failure);
          } catch (const std::exception &error) {
            std::fprintf(stderr, "CitizenSDK Windows test exception: %s\n",
                         error.what());
          } catch (...) {
            std::fputs("CitizenSDK Windows test exception: unknown\n", stderr);
          }
        }
        std::abort();
      });
      return true;
    }();
    (void)exception_diagnostics_installed;
    if (label.empty() || label.find_first_not_of("abcdefghijklmnopqrstuvwxyz0123456789-") != std::string::npos)
      throw std::invalid_argument("CitizenSDK test label is invalid");
    char *configured_value = nullptr;
    std::size_t configured_length = 0;
    if (_dupenv_s(&configured_value, &configured_length,
                  "CITIZENSDK_TEST_WORK_DIR") != 0) {
      throw std::runtime_error("CITIZENSDK_TEST_WORK_DIR is required and has no fallback");
    }
    const std::unique_ptr<char, decltype(&std::free)> configured(
        configured_value, &std::free);
    if (!configured || configured_length <= 1 || configured.get()[0] == '\0')
      throw std::runtime_error("CITIZENSDK_TEST_WORK_DIR is required and has no fallback");
    const auto work = std::filesystem::u8path(configured.get());
    parent_ = std::make_unique<Directory>(work);
    std::array<unsigned char, 16> random{};
    if (BCryptGenRandom(nullptr, random.data(), static_cast<ULONG>(random.size()), BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0)
      throw std::runtime_error("CitizenSDK test random identity is unavailable");
    std::string name = "citizensdk-" + label + "-";
    constexpr char digits[] = "0123456789abcdef";
    for (const auto byte : random) { name += digits[byte >> 4]; name += digits[byte & 15]; }
    name_ = Directory::utf16(name);
    path_ = work / name_;
    const auto sid = current_user_sid();
    LPWSTR sid_text = nullptr;
    if (!ConvertSidToStringSidW(const_cast<uint8_t *>(sid.data()), &sid_text))
      throw std::runtime_error("CitizenSDK test SID conversion failed");
    const std::wstring descriptor = L"O:" + std::wstring(sid_text) + L"D:P(A;;FA;;;" + sid_text + L")";
    LocalFree(sid_text);
    PSECURITY_DESCRIPTOR security = nullptr;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(descriptor.c_str(), SDDL_REVISION_1, &security, nullptr))
      throw std::runtime_error("CitizenSDK test descriptor creation failed");
    UniqueHandle created;
    try { created = relative(parent_->handle(), name_, true, 2, security); }
    catch (...) { LocalFree(security); throw; }
    LocalFree(security);
    identity_ = Directory::identity(created.get());
    // 正常生命周期不持 DELETE access，否则生产目录的 no-share-delete 合同 / Normal lifecycle does not hold DELETE access, otherwise the no-share-delete contract of the production catalog
    // 会产生 Windows sharing violation。清理前才重新取得删除句柄并比对身份。 / It will cause Windows sharing violation. Before cleaning up, the deleted handle was re-obtained and the identity was compared.
    directory_ = std::make_unique<Directory>(path_);
    if (!Directory::same_identity(identity_, Directory::identity(directory_->handle())))
      throw std::runtime_error("CitizenSDK test directory identity changed");
    created.reset();
  }
  TempDirectory(const TempDirectory &) = delete;
  TempDirectory &operator=(const TempDirectory &) = delete;
  ~TempDirectory() noexcept {
    try {
      directory_.reset();
      auto opened = relative(parent_->handle(), name_, true, 1);
      if (Directory::same_identity(identity_, Directory::identity(opened.get()))) {
        cleanup(opened.get());
        FILE_DISPOSITION_INFO disposition{TRUE};
        (void)SetFileInformationByHandle(opened.get(), FileDispositionInfo, &disposition, sizeof(disposition));
      }
    } catch (...) {}
  }
  const std::filesystem::path &path() const noexcept { return path_; }

 private:
  static UniqueHandle relative(HANDLE parent, const std::wstring &name, bool directory,
                               ULONG disposition, PSECURITY_DESCRIPTOR security = nullptr) {
    using Create = NTSTATUS (NTAPI *)(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, PIO_STATUS_BLOCK,
                                      PLARGE_INTEGER, ULONG, ULONG, ULONG, ULONG, PVOID, ULONG);
    const auto create = reinterpret_cast<Create>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtCreateFile"));
    if (!create || name.empty() || name.find_first_of(L"/\\:") != std::wstring::npos || name == L"." || name == L"..")
      throw std::runtime_error("CitizenSDK test relative name is invalid");
    UNICODE_STRING value{};
    value.Buffer = const_cast<PWSTR>(name.data());
    value.Length = static_cast<USHORT>(name.size() * sizeof(wchar_t));
    value.MaximumLength = value.Length;
    OBJECT_ATTRIBUTES attributes{};
    InitializeObjectAttributes(&attributes, &value, OBJ_CASE_INSENSITIVE, parent, security);
    IO_STATUS_BLOCK status{};
    HANDLE handle = INVALID_HANDLE_VALUE;
    const bool creating = disposition == 2;
    const auto result = create(&handle, (creating ? 0 : DELETE) | FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE |
        (directory ? FILE_LIST_DIRECTORY : FILE_READ_DATA), &attributes, &status, nullptr,
        FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ | FILE_SHARE_WRITE | (creating ? 0 : FILE_SHARE_DELETE),
        disposition, FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT |
        (directory ? FILE_DIRECTORY_FILE : FILE_NON_DIRECTORY_FILE), nullptr, 0);
    if (result < 0) throw std::runtime_error("CitizenSDK test relative open failed");
    return UniqueHandle(handle);
  }
  static void cleanup(HANDLE directory) {
    alignas(FILE_ID_BOTH_DIR_INFO) std::array<unsigned char, 65536> buffer{};
    // 每轮只删除一项再从目录句柄重启枚举，不依赖删除后的不稳定枚举游标。 / Only one item is deleted in each round and then the enumeration is restarted from the directory handle, without relying on the deleted unstable enumeration cursor.
    for (;;) {
      if (!GetFileInformationByHandleEx(directory, FileIdBothDirectoryRestartInfo,
                                       buffer.data(), static_cast<DWORD>(buffer.size()))) {
        if (GetLastError() == ERROR_NO_MORE_FILES) return;
        throw std::runtime_error("CitizenSDK test enumeration failed");
      }
      bool removed = false;
      auto *entry = reinterpret_cast<FILE_ID_BOTH_DIR_INFO *>(buffer.data());
      for (;;) {
        const std::wstring name(entry->FileName, entry->FileNameLength / sizeof(wchar_t));
        if (name != L"." && name != L"..") {
          const bool is_directory = (entry->FileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
          auto child = relative(directory, name, is_directory, 1);
          FILE_ATTRIBUTE_TAG_INFO tag{};
          if (!GetFileInformationByHandleEx(child.get(), FileAttributeTagInfo, &tag, sizeof(tag)))
            throw std::runtime_error("CitizenSDK test child identity failed");
          if (is_directory && (tag.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) == 0) cleanup(child.get());
          FILE_DISPOSITION_INFO disposition{TRUE};
          if (!SetFileInformationByHandle(child.get(), FileDispositionInfo, &disposition, sizeof(disposition)))
            throw std::runtime_error("CitizenSDK test child deletion failed");
          removed = true;
          break;
        }
        if (entry->NextEntryOffset == 0) break;
        entry = reinterpret_cast<FILE_ID_BOTH_DIR_INFO *>(reinterpret_cast<unsigned char *>(entry) + entry->NextEntryOffset);
      }
      if (!removed) return;
    }
  }
  std::unique_ptr<Directory> parent_;
  std::unique_ptr<Directory> directory_;
  FILE_ID_INFO identity_{};
  std::wstring name_;
  std::filesystem::path path_;
};
}  // namespace citizen_sdk::windows::test
// 测试只组装实际SQLite资源与Rust客户端，不重建私有仓储规则。 / The test only assembles the actual SQLite resources and Rust client, and does not rebuild the private warehousing rules.
namespace citizen_sdk::windows::test {
class VaultFixture final : public citizen_sdk::VaultStore {
  using Resource = citizen_sdk::Database<SQLiteStore,HostError>;
  std::shared_ptr<Resource> resource_;
  explicit VaultFixture(std::shared_ptr<Resource> resource):citizen_sdk::VaultStore(resource->config()),resource_(std::move(resource)){}
 public:
  explicit VaultFixture(const std::filesystem::path &directory):VaultFixture(std::make_shared<Resource>(directory,true)){}
};
}
#endif

#if CITIZENSDK_CHECK == 1 // assets
// 验证 Windows Host 只读取所选国家精确命名的普通 CitizenChain 资产文件。 / Verify that Windows Host only reads the selected country file.
#include <cassert>
#include <filesystem>
#include <fstream>
#include <string>


#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif

namespace {

void write(const std::filesystem::path &path, const std::string &value) {
  std::ofstream stream(path, std::ios::binary | std::ios::trunc);
  assert(stream.good());
  stream.write(value.data(), static_cast<std::streamsize>(value.size()));
  assert(stream.good());
}

}  // namespace

int main() {
  using citizen_sdk::windows::Assets;
  using citizen_sdk::HostError;

  citizen_sdk::windows::test::TempDirectory temporary("assets");
  const auto directory = temporary.path() / "chains";
  std::filesystem::create_directories(directory);
  write(directory / "citizenchain-cn.json", "network-cn");
  write(directory / "citizenchain-ad.json", "disabled-ad");
  write(directory / "untrusted-extra.json", "ignored");

  const auto assets = Assets::load(directory, "CN");
  assert(std::string(assets.network_config.begin(), assets.network_config.end()) == "network-cn");
  const auto other = Assets::load(directory, "AD");
  assert(std::string(other.network_config.begin(), other.network_config.end()) == "disabled-ad");

  std::filesystem::remove(directory / "citizenchain-cn.json");
  // 硬链接不要求提升权限，仍必须因多链接的同一文件身份而拒绝。 / Hard links do not require upgrade permissions, and must still be rejected because of the identity of the same file of multiple links.
  std::filesystem::create_hard_link(directory / "citizenchain-ad.json",
                                   directory / "citizenchain-cn.json");
  bool symlink_rejected = false;
  try {
    (void)Assets::load(directory, "CN");
  } catch (const HostError &error) {
    symlink_rejected = error.code() == CITIZENSDK_ERROR_INTEGRITY;
  }
  assert(symlink_rejected);

  bool relative_rejected = false;
  try {
    (void)Assets::load("relative-assets", "CN");
  } catch (const HostError &error) {
    relative_rejected = error.code() == CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  assert(relative_rejected);
  return 0;
}
#endif

#if CITIZENSDK_CHECK == 2 // directory
// 在独占测试目录验证Windows ACL、链接拒绝和安全路径访问。 / Verify Windows ACL, link rejection and secure path access in the exclusive test directory.


#include <aclapi.h>
#include <sddl.h>
#include <winioctl.h>
#include <array>
#include <cassert>
#include <cstring>
#include <filesystem>
#include <functional>
#include <string>

#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif

namespace {
using namespace citizen_sdk::windows;

void rejects(const std::function<void()> &action, citizensdk_error_code_t expected) {
  bool rejected = false;
  try { action(); }
  catch (const citizen_sdk::HostError &error) { rejected = error.code() == expected; }
  assert(rejected);
}

citizen_sdk::Bytes security(HANDLE handle) {
  PSECURITY_DESCRIPTOR descriptor = nullptr;
  assert(GetSecurityInfo(handle, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION |
      DACL_SECURITY_INFORMATION, nullptr, nullptr, nullptr, nullptr, &descriptor) == ERROR_SUCCESS);
  const auto *bytes = static_cast<const uint8_t *>(descriptor);
  citizen_sdk::Bytes result(bytes, bytes + GetSecurityDescriptorLength(descriptor));
  LocalFree(descriptor);
  return result;
}

void public_acl(HANDLE handle) {
  PSECURITY_DESCRIPTOR descriptor = nullptr;
  assert(ConvertStringSecurityDescriptorToSecurityDescriptorW(
      L"D:P(A;;FA;;;WD)", SDDL_REVISION_1, &descriptor, nullptr));
  PACL dacl = nullptr;
  BOOL present = FALSE, defaulted = FALSE;
  assert(GetSecurityDescriptorDacl(descriptor, &present, &dacl, &defaulted) && present && dacl);
  assert(SetSecurityInfo(handle, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION |
      PROTECTED_DACL_SECURITY_INFORMATION, nullptr, nullptr, dacl, nullptr) == ERROR_SUCCESS);
  LocalFree(descriptor);
}

void junction(const std::filesystem::path &path, const std::filesystem::path &target) {
  // 使用 Windows 官方 mount-point reparse 布局，不依赖 symlink 管理员特权。 / Use the official Windows mount-point reparse layout without relying on symlink administrator privileges.
  assert(CreateDirectoryW(path.c_str(), nullptr));
  UniqueHandle handle(CreateFileW(path.c_str(), GENERIC_WRITE, FILE_SHARE_READ |
      FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING,
      FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
  assert(handle);
  struct MountPoint {
    ULONG tag;
    USHORT data_length, reserved;
    USHORT substitute_offset, substitute_length, print_offset, print_length;
    wchar_t paths[2048];
  } data{};
  auto native_target = target;
  native_target.make_preferred();
  const std::wstring printed = native_target.native();
  const std::wstring substitute = L"\\??\\" + printed;
  assert(substitute.size() + printed.size() + 2 <= std::size(data.paths));
  data.tag = IO_REPARSE_TAG_MOUNT_POINT;
  data.substitute_length = static_cast<USHORT>(substitute.size() * sizeof(wchar_t));
  data.print_offset = static_cast<USHORT>((substitute.size() + 1) * sizeof(wchar_t));
  data.print_length = static_cast<USHORT>(printed.size() * sizeof(wchar_t));
  data.data_length = static_cast<USHORT>(8 + data.print_offset + data.print_length + sizeof(wchar_t));
  std::memcpy(data.paths, substitute.data(), data.substitute_length);
  std::memcpy(reinterpret_cast<uint8_t *>(data.paths) + data.print_offset,
              printed.data(), data.print_length);
  DWORD returned = 0;
  assert(DeviceIoControl(handle.get(), FSCTL_SET_REPARSE_POINT, &data,
      static_cast<DWORD>(8 + data.data_length), nullptr, 0, &returned, nullptr));
}
}  // namespace

int main() {
  using namespace citizen_sdk::windows;
  test::TempDirectory temporary("directory");
  const auto root = temporary.path() / "state";
  Directory directory(root);
  directory.verify();
  // C:/ 由 std::filesystem 官方分隔符正规化；不应误拒 cygpath -m 输入。 / C:/ is formalized by the official separator std::filesystem; cygpath -m input should not be mistakenly rejected.
  Directory slashes(std::filesystem::u8path(root.generic_u8string()));
  assert(Directory::same_identity(Directory::identity(directory.handle()),
                                 Directory::identity(slashes.handle())));
  // 通过与Rust canonicalize相同的系统入口取得规范路径，仍须访问同一目录对象。
  // Resolve the canonical DOS path through the same system API used by Rust.
  std::array<wchar_t, 32768> canonical_path{};
  const DWORD canonical_size = GetFinalPathNameByHandleW(
      directory.handle(), canonical_path.data(), static_cast<DWORD>(canonical_path.size()),
      FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
  assert(canonical_size > 0 && canonical_size < canonical_path.size());
  Directory canonical(std::filesystem::path(std::wstring(canonical_path.data(), canonical_size)));
  assert(Directory::same_identity(Directory::identity(directory.handle()),
                                 Directory::identity(canonical.handle())));
  for (const auto *path : {L"\\\\server\\share\\state", L"\\\\?\\UNC\\server\\share\\state",
                          L"\\\\.\\C:\\state", L"\\??\\C:\\state",
                          L"\\\\?\\GLOBALROOT\\Device\\HarddiskVolume1\\state",
                          L"\\\\?\\C:relative", L"\\\\?\\1:\\state", L"\\\\?\\"}) {
    rejects([&] { Directory invalid(path); }, CITIZENSDK_ERROR_INVALID_ARGUMENT);
  }
  const auto unicode = Directory::utf16(u8"公开状态-公民-😀.bin");
  {
    auto file = directory.open(unicode, GENERIC_READ | GENERIC_WRITE, 2);
    const std::array<uint8_t, 5> input{0, 1, 2, 3, 255};
    DWORD written = 0;
    assert(WriteFile(file.get(), input.data(), static_cast<DWORD>(input.size()), &written, nullptr));
    assert(written == input.size() && FlushFileBuffers(file.get()));
    directory.verify_file(file.get());
  }
  assert((directory.read(u8"公开状态-公民-😀.bin", 5) == citizen_sdk::Bytes{0, 1, 2, 3, 255}));
  rejects([&] { (void)directory.read(u8"公开状态-公民-😀.bin", 4); }, CITIZENSDK_ERROR_INTEGRITY);
  assert(!directory.find(L"missing.bin"));
  for (const auto *name : {L"", L".", L"..", L"a/b", L"a\\b", L"x:stream", L"NUL",
                           L"COM1.txt", L"LPT\u00b2", L"x.", L"x ", L"a*"}) {
    rejects([&] { (void)directory.open(name); }, CITIZENSDK_ERROR_INVALID_ARGUMENT);
  }
  rejects([&] { (void)directory.open(std::wstring(1, static_cast<wchar_t>(0xd800))); },
          CITIZENSDK_ERROR_INVALID_ARGUMENT);
  rejects([] { (void)Directory::utf16(std::string("a\0b", 3)); }, CITIZENSDK_ERROR_INVALID_ARGUMENT);
  rejects([] { (void)Directory::utf16(std::string("\xc0\xaf", 2)); }, CITIZENSDK_ERROR_INVALID_ARGUMENT);
  rejects([&] { Directory relative("relative"); }, CITIZENSDK_ERROR_INVALID_ARGUMENT);
  rejects([&] { Directory traversing(root / ".." / "escape"); }, CITIZENSDK_ERROR_INVALID_ARGUMENT);
  const std::wstring canonical_root(canonical_path.data(), canonical_size);
  rejects([&] { Directory traversing(std::filesystem::path(canonical_root + L"\\..\\escape")); },
          CITIZENSDK_ERROR_INVALID_ARGUMENT);

  // 同一个文件对象的额外硬链接须拒绝，包括已经打开后的 link count 变化。 / Additional hard links of the same file object must be rejected, including the change of link count after it has been opened.
  {
    auto file = directory.open(L"hard.bin", GENERIC_READ | GENERIC_WRITE, 2);
  }
  std::filesystem::create_hard_link(root / "hard.bin", root / "hard-alias.bin");
  rejects([&] { (void)directory.open(L"hard.bin"); }, CITIZENSDK_ERROR_PERMISSION_DENIED);

  const auto target = temporary.path() / "junction-target";
  { Directory created(target); }
  const auto link = temporary.path() / "junction";
  junction(link, target);
  rejects([&] { Directory linked(link); }, CITIZENSDK_ERROR_PERMISSION_DENIED);
  rejects([&] { Directory nested(link / "must-not-create"); }, CITIZENSDK_ERROR_PERMISSION_DENIED);
  assert(!std::filesystem::exists(target / "must-not-create"));

  // 活动祖先/主文件禁止 rename；关闭后普通 rename 仍可由宿主执行。 / Rename is prohibited from the active ancestor/master file; after closing, ordinary rename can still be executed by the host.
  std::error_code rename_error;
  std::filesystem::rename(root, temporary.path() / "renamed", rename_error);
  assert(rename_error);
  {
    auto file = directory.open(unicode);
    std::filesystem::rename(root / unicode, root / "renamed.bin", rename_error);
    assert(rename_error);
    rejects([&] { directory.remove(unicode); }, CITIZENSDK_ERROR_BUSY);
  }
  directory.remove(unicode);
  assert(!directory.find(unicode));

  const auto wide = temporary.path() / "wide-state";
  { Directory created(wide); }
  UniqueHandle wide_handle(CreateFileW(wide.c_str(), WRITE_DAC | READ_CONTROL,
      FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, nullptr));
  assert(wide_handle);
  public_acl(wide_handle.get());
  const auto before = security(wide_handle.get());
  rejects([&] { Directory rejected(wide); }, CITIZENSDK_ERROR_PERMISSION_DENIED);
  assert(security(wide_handle.get()) == before);  // 不偷偷收紧现存用户数据权限。 / Don't secretly tighten the existing user data permissions.
  wide_handle.reset();

  const auto installed = temporary.path() / "assets";
  { Directory created(installed); auto file = created.open(L"citizenchain-cn.json", GENERIC_READ | GENERIC_WRITE, 2); }
  auto assets = Directory::assets(installed);
  assert(assets.read("citizenchain-cn.json", 1024).empty());
  rejects([&] { (void)assets.open(L"new", GENERIC_READ | GENERIC_WRITE, 3); }, CITIZENSDK_ERROR_PERMISSION_DENIED);
  rejects([&] { assets.remove(L"citizenchain-cn.json"); }, CITIZENSDK_ERROR_PERMISSION_DENIED);
  return 0;
}
#endif

#if CITIZENSDK_CHECK == 3 // sqlite
// 生产SQLite VFS、文件权限及事务资源验收；公共业务测试归Rust Store。 / Validate production SQLite VFS, file permissions, and transaction resources; Rust Store owns public business tests.
#include <cassert>
#include <functional>
#include <cstdio>
#include <algorithm>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <string>
#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <atomic>
#include <limits>
#include <thread>
#include <sqlite3.h>


#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif

namespace {
// 直接调用生产C资源回调；锁由同平台VFS的另一真实连接持有。 / Directly call the production C resource callback; the lock is held by another real connection of VFS on the same platform.
void verify_wal(const std::filesystem::path &directory) {
  using Owner = citizen_sdk::windows::SQLiteStore;
  citizen_sdk::Database<Owner, citizen_sdk::HostError> database(directory);
  struct Probe {
    citizensdk_store_v1_t config;
    std::function<citizensdk_error_code_t()> job;
    static citizensdk_error_code_t run(void *context) { return static_cast<Probe *>(context)->job(); }
    citizensdk_error_code_t execute(const char *sql) {
      const std::string text(sql); uint64_t changes{};
      return config.execute(config.context,{reinterpret_cast<const uint8_t *>(text.data()),static_cast<uint64_t>(text.size())},nullptr,0,&changes);
    }
    static citizensdk_error_code_t row(void *context,const citizensdk_sql_value_t *values,uint64_t count) {
      assert(count == 1 && values && values[0].kind == 1);
      *static_cast<int64_t *>(context)=values[0].integer; return CITIZENSDK_OK;
    }
    int64_t integer(const char *sql) {
      const std::string text(sql); int64_t value=-1;
      assert(config.query(config.context,{reinterpret_cast<const uint8_t *>(text.data()),static_cast<uint64_t>(text.size())},nullptr,0,1,64,row,&value)==CITIZENSDK_OK);
      return value;
    }
  } probe{database.config(),{}};
  const auto run=[&](std::function<citizensdk_error_code_t()> job) {
    probe.job=std::move(job); assert(probe.config.run(probe.config.context,Probe::run,&probe)==CITIZENSDK_OK);
  };
  run([&] { assert(probe.execute("CREATE TABLE probe(item_value INTEGER)")==CITIZENSDK_OK); return CITIZENSDK_OK; });
  Owner locker(directory,"public-state.sqlite3");
  locker.run([&](sqlite3 *db) {
    assert(sqlite3_exec(db,"BEGIN IMMEDIATE",nullptr,nullptr,nullptr)==SQLITE_OK);
    run([&] {
      assert(probe.execute("PRAGMA busy_timeout=10")==CITIZENSDK_OK);
      assert(probe.config.wal(probe.config.context)==CITIZENSDK_ERROR_STORAGE);
      assert(probe.integer("PRAGMA busy_timeout")==10); return CITIZENSDK_OK;
    });
    assert(sqlite3_exec(db,"ROLLBACK",nullptr,nullptr,nullptr)==SQLITE_OK);
  });
  run([&] {
    assert(probe.config.begin(probe.config.context)==CITIZENSDK_OK);
    assert(probe.config.wal(probe.config.context)==CITIZENSDK_ERROR_STORAGE);
    assert(probe.execute("INSERT INTO probe VALUES(7)")==CITIZENSDK_OK);
    assert(probe.config.end(probe.config.context,0)==CITIZENSDK_OK);
    assert(probe.integer("SELECT count(*) FROM probe")==0);
    assert(probe.config.wal(probe.config.context)==CITIZENSDK_OK);
    assert(probe.integer("PRAGMA busy_timeout")==10);
    assert(probe.integer("SELECT count(*) FROM pragma_journal_mode WHERE journal_mode='wal'")==1);
    return CITIZENSDK_OK;
  });
}

void make_private(const std::filesystem::path &path) {
  citizen_sdk::windows::Directory created(path);
}

void touch(const std::filesystem::path &path) {
  citizen_sdk::windows::Directory directory(path.parent_path());
  auto file = directory.open(path.filename().native(), GENERIC_READ | GENERIC_WRITE, 3);
  assert(file);
}

void widen_test_file(const std::filesystem::path &path) {
  // 夹具须同时持有读取与设置 DACL 权限；生产存储仍拒绝放宽后的文件。 / Fixtures must have read and set DACL permissions at the same time; production storage still refuses to release files.
  citizen_sdk::windows::UniqueHandle file(CreateFileW(path.c_str(), READ_CONTROL | WRITE_DAC,
      FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr));
  assert(file);
  PSECURITY_DESCRIPTOR descriptor = nullptr;
  assert(ConvertStringSecurityDescriptorToSecurityDescriptorW(
      L"D:P(A;;FA;;;WD)", SDDL_REVISION_1, &descriptor, nullptr));
  PACL dacl = nullptr;
  BOOL present = FALSE, defaulted = FALSE;
  assert(GetSecurityDescriptorDacl(descriptor, &present, &dacl, &defaulted) && present && dacl);
  const DWORD result = SetSecurityInfo(file.get(), SE_FILE_OBJECT,
      DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
      nullptr, nullptr, dacl, nullptr);
  if (result != ERROR_SUCCESS)
    std::fprintf(stderr, "CitizenSDK Windows public-store ACL widen failed code=%lu\n",
                 static_cast<unsigned long>(result));
  assert(result == ERROR_SUCCESS);
  LocalFree(descriptor);
}

void expect_permission_denied(const std::filesystem::path &directory,const char *file_name) {
  bool rejected = false;
  try {
    citizen_sdk::windows::SQLiteStore store(directory, file_name);
  } catch (const citizen_sdk::HostError &error) {
    rejected = error.code() == CITIZENSDK_ERROR_PERMISSION_DENIED;
  }
  assert(rejected);
}

class SavedTestDacl final {
 public:
  explicit SavedTestDacl(const std::filesystem::path &path)
      : handle_(CreateFileW(path.c_str(), READ_CONTROL | WRITE_DAC,
            FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr)) {
    assert(handle_);
    assert(GetSecurityInfo(handle_.get(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION,
        nullptr, nullptr, &dacl_, nullptr, &descriptor_) == ERROR_SUCCESS);
    assert(descriptor_ && dacl_);
  }
  SavedTestDacl(const SavedTestDacl &) = delete;
  SavedTestDacl &operator=(const SavedTestDacl &) = delete;
  ~SavedTestDacl() { LocalFree(descriptor_); }
  void restore() {
    // 仅恢复本测试刚改动的中央临时对象；生产代码绝不修补用户 ACL。 / Only restore the central temporary object that has just been modified in this test; the production code will never patch the user ACL.
    const DWORD result = SetSecurityInfo(handle_.get(), SE_FILE_OBJECT,
        DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
        nullptr, nullptr, dacl_, nullptr);
    if (result != ERROR_SUCCESS)
      std::fprintf(stderr, "CitizenSDK Windows public-store ACL restore failed code=%lu\n",
                   static_cast<unsigned long>(result));
    assert(result == ERROR_SUCCESS);
  }
 private:
  citizen_sdk::windows::UniqueHandle handle_;
  PSECURITY_DESCRIPTOR descriptor_{};
  PACL dacl_{};
};

class InspectableSQLiteStore final : public citizen_sdk::windows::SQLiteStore {
 public:
  InspectableSQLiteStore(const std::filesystem::path &directory, bool secure)
      : SQLiteStore(directory, secure ? "secure-contract.sqlite3" : "public-contract.sqlite3") {
    read([&](sqlite3 *db) {
      execute(db,"PRAGMA journal_mode=WAL");execute(db,"PRAGMA synchronous=FULL");
      execute(db,"PRAGMA busy_timeout=5000");execute(db,"PRAGMA foreign_keys=ON");
      execute(db,"PRAGMA trusted_schema=OFF");execute(db,"PRAGMA temp_store=MEMORY");
      execute(db,secure ? "PRAGMA secure_delete=ON" : "PRAGMA secure_delete=OFF");
      execute(db,"CREATE TABLE IF NOT EXISTS contract_record (identity INTEGER PRIMARY KEY CHECK(identity = 1), value BLOB NOT NULL CHECK(typeof(value) = 'blob'))");
    });
  }

  void write_blob(const citizen_sdk::Bytes &value) {
    (void)transaction([&](sqlite3 *database) {
      Statement query(database,"INSERT OR REPLACE INTO contract_record(identity,value) VALUES(1,?)");
      query.bind(1,value);query.step_done();return 0;
    });
  }
  citizen_sdk::Bytes blob() {
    return read([](sqlite3 *database) {
      Statement query(database,"SELECT value FROM contract_record WHERE identity=1");
      assert(query.step_row_or_done());auto bytes=query.bytes(0,20*1024*1024);
      assert(!query.step_row_or_done());return bytes;
    });
  }
  int64_t integer_pragma(const char *sql) {
    return read([&](sqlite3 *database) {
      Statement statement(database, sql);
      assert(statement.step_row_or_done());
      const int64_t value = statement.integer(0, 0, 1000000);
      assert(!statement.step_row_or_done());
      return value;
    });
  }

  std::string text_pragma(const char *sql) {
    return read([&](sqlite3 *database) {
      Statement statement(database, sql);
      assert(statement.step_row_or_done());
      const std::string value = statement.text(0, 64);
      assert(!statement.step_row_or_done());
      return value;
    });
  }

  void write_value(uint8_t value) {
    (void)transaction([&](sqlite3 *database) {
      Statement query(database,"INSERT OR REPLACE INTO contract_record(identity,value) VALUES(1,?)");
      query.bind(1,citizen_sdk::Bytes{value});query.step_done();return 0;
    });
  }
  uint8_t value() {
    return read([](sqlite3 *database) {
      Statement query(database,"SELECT value FROM contract_record WHERE identity=1");
      assert(query.step_row_or_done());const auto bytes=query.bytes(0,1);
      assert(bytes.size()==1&&!query.step_row_or_done());return bytes[0];
    });
  }
  void increment(unsigned count) {
    for(unsigned i=0;i<count;++i)(void)transaction([&](sqlite3 *database) {
      Statement query(database,"SELECT value FROM contract_record WHERE identity=1");
      assert(query.step_row_or_done());const auto bytes=query.bytes(0,1);assert(bytes.size()==1&&!query.step_row_or_done());
      Statement write(database,"UPDATE contract_record SET value=? WHERE identity=1");
      write.bind(1,citizen_sdk::Bytes{static_cast<uint8_t>(bytes[0]+1)});write.step_done();return 0;
    });
  }
  void rollback_fixture() {
    bool rejected = false;
    std::atomic<bool> rollback_requested{true};
    try {
      (void)transaction([&](sqlite3 *database) -> bool {
        if (rollback_requested.exchange(false, std::memory_order_relaxed)) {
          execute(database, "INSERT INTO contract_record(identity,value) VALUES(1,X'01')");
          throw citizen_sdk::HostError(CITIZENSDK_ERROR_CANCELLED, "test precommit failure");
        }
        return false;
      });
    } catch (const citizen_sdk::HostError &error) {
      rejected = error.code() == CITIZENSDK_ERROR_CANCELLED;
    }
    assert(rejected);
    assert(integer_pragma("SELECT count(*) FROM contract_record") == 0);
  }

  sqlite3_file *borrowed_file_for_test() {
    return read([](sqlite3 *database) {
      sqlite3_file *file = nullptr;
      assert(sqlite3_file_control(database, "main", SQLITE_FCNTL_FILE_POINTER, &file) == SQLITE_OK);
      assert(file && file->pMethods);
      return file;
    });
  }
};



void verify_vfs_release_and_growth(const std::filesystem::path &directory) {
  // 使用真实 SQLite 连接的生产 VFS，不另写锁实现，也不暴露句柄到 SDK API。 / Production VFS that uses real SQLite connections does not write locks to implement separately, and does not expose the handle to SDK API.
  InspectableSQLiteStore first(directory, false), second(directory, false);
  auto *left = first.borrowed_file_for_test();
  auto *right = second.borrowed_file_for_test();
  void volatile *mapped = nullptr, *shared = nullptr;
  assert(left->pMethods->xShmMap(left, 0, 32768, 1, &mapped) == SQLITE_OK && mapped);
  assert(right->pMethods->xShmMap(right, 0, 32768, 1, &shared) == SQLITE_OK && shared);
  constexpr int lock = SQLITE_SHM_LOCK | SQLITE_SHM_EXCLUSIVE;
  constexpr int unlock = SQLITE_SHM_UNLOCK | SQLITE_SHM_EXCLUSIVE;
  assert(left->pMethods->xShmLock(left, 0, 1, lock) == SQLITE_OK);
  assert(right->pMethods->xShmLock(right, 0, 1, lock) == SQLITE_BUSY);
  const auto shm_path = directory / "public-contract.sqlite3-shm";
  {
    SavedTestDacl original(shm_path);
    widen_test_file(shm_path);
    assert(right->pMethods->xShmLock(right, 1, 1, lock) != SQLITE_OK);
    // 已持锁在 ACL 变化后必须真实释放；SQLite 可能忽略 EndWrite 的返回值。 / The locked one must be really released after the ACL changes; SQLite may ignore the return value of EndWrite.
    assert(left->pMethods->xShmLock(left, 0, 1, unlock) == SQLITE_OK);
    original.restore();
    assert(right->pMethods->xShmLock(right, 0, 1, lock) == SQLITE_OK);
    assert(right->pMethods->xShmLock(right, 0, 1, unlock) == SQLITE_OK);
  }

  int left_before = -1, right_before = -1;
  assert(left->pMethods->xFileControl(left, SQLITE_FCNTL_LOCKSTATE, &left_before) == SQLITE_OK);
  assert(right->pMethods->xFileControl(right, SQLITE_FCNTL_LOCKSTATE, &right_before) == SQLITE_OK);
  assert(left_before >= SQLITE_LOCK_NONE && left_before <= SQLITE_LOCK_SHARED);
  assert(right_before >= SQLITE_LOCK_NONE && right_before <= SQLITE_LOCK_SHARED);
  assert(left->pMethods->xLock(left, SQLITE_LOCK_SHARED) == SQLITE_OK);
  assert(right->pMethods->xLock(right, SQLITE_LOCK_SHARED) == SQLITE_OK);
  assert(left->pMethods->xLock(left, SQLITE_LOCK_RESERVED) == SQLITE_OK);
  assert(right->pMethods->xLock(right, SQLITE_LOCK_RESERVED) == SQLITE_BUSY);
  const auto database_path = directory / "public-contract.sqlite3";
  {
    SavedTestDacl original(database_path);
    widen_test_file(database_path);
    assert(left->pMethods->xUnlock(left, left_before) == SQLITE_OK);
    original.restore();
    assert(right->pMethods->xLock(right, SQLITE_LOCK_RESERVED) == SQLITE_OK);
    assert(right->pMethods->xUnlock(right, right_before) == SQLITE_OK);
  }

  // 第 64 页只需约 2 MiB SHM，直接覆盖旧的任意 64 页行为上限。 / Page 64 only needs about 2 MiB SHM, which directly overwrites the old upper limit of any 64-page behavior.
  mapped = nullptr; shared = nullptr;
  assert(left->pMethods->xShmMap(left, 64, 32768, 1, &mapped) == SQLITE_OK && mapped);
  assert(right->pMethods->xShmMap(right, 64, 32768, 0, &shared) == SQLITE_OK && shared == mapped);
  // SQLite的扩展标记按零/非零解释，不要求调用方只传数值1。 / The extension mark of SQLite is interpreted as zero/non-zero, and the caller is not required to only pass the value 1.
  shared = nullptr;
  assert(right->pMethods->xShmMap(right, 64, 32768, 2, &shared) == SQLITE_OK && shared == mapped);
  assert(left->pMethods->xShmMap(left, -1, 32768, 1, &mapped) == SQLITE_IOERR_SHMMAP && !mapped);
  assert(left->pMethods->xShmMap(left, 65, 0, 1, &mapped) == SQLITE_IOERR_SHMMAP && !mapped);
  assert(first.integer_pragma("SELECT count(*) FROM contract_record") == 0);
  assert(second.integer_pragma("SELECT count(*) FROM contract_record") == 0);
}


citizen_sdk::windows::UniqueHandle child(const std::wstring &arguments, bool inherit) {
  using citizen_sdk::windows::UniqueHandle;
  std::array<wchar_t, 32768> executable{};
  const DWORD length = GetModuleFileNameW(nullptr, executable.data(), static_cast<DWORD>(executable.size()));
  assert(length > 0 && length < executable.size());
  std::wstring command = L"\"" + std::wstring(executable.data(), length) + L"\" " + arguments;
  STARTUPINFOW startup{};
  startup.cb = sizeof(startup);
  PROCESS_INFORMATION process{};
  assert(CreateProcessW(executable.data(), command.data(), nullptr, nullptr,
      inherit ? TRUE : FALSE, 0, nullptr, nullptr, &startup, &process));
  UniqueHandle thread(process.hThread);
  return UniqueHandle(process.hProcess);
}

void completed(HANDLE process) {
  assert(WaitForSingleObject(process, 60000) == WAIT_OBJECT_0);
  DWORD code = 99;
  assert(GetExitCodeProcess(process, &code) && code == 0);
}

}
int wmain(int argc,wchar_t **argv){
 if(argc>=3){
  InspectableSQLiteStore store(std::filesystem::path(argv[2]),false);
  if(std::wstring(argv[1])==L"--commit-child"){store.write_value(73);ExitProcess(0);}
  if(std::wstring(argv[1])==L"--writer"&&argc==5){
   auto ready=reinterpret_cast<HANDLE>(static_cast<uintptr_t>(std::stoull(argv[3])));
   auto start=reinterpret_cast<HANDLE>(static_cast<uintptr_t>(std::stoull(argv[4])));
   assert(SetEvent(ready));assert(WaitForSingleObject(start,30000)==WAIT_OBJECT_0);store.increment(40);return 0;
  }
  return 2;
 }
 assert(argc==1);
 citizen_sdk::windows::test::TempDirectory temporary("sqlite");
 verify_vfs_release_and_growth(temporary.path()/"growth");
 for(const char *file_name:{"public-state.sqlite3","secure-state.sqlite3"}) {
  citizen_sdk::windows::test::TempDirectory files("file-security");
  // reparse point 的组件与子目录拒绝由 directory_test 的真实 junction 覆盖。 / The components and subdirectories of reparse point refuse to be overwritten by the real junction of directory_test.
  const auto database_directory = files.path() / "database-directory";
  make_private(database_directory);
  make_private(database_directory /
                                    file_name);
  expect_permission_denied(database_directory,file_name);

  const auto database_hardlink = files.path() / "database-hardlink";
  make_private(database_hardlink);
  const auto hardlink_source = files.path() / "hardlink-source";
  touch(hardlink_source);
  std::filesystem::create_hard_link(
      hardlink_source, database_hardlink / file_name);
  expect_permission_denied(database_hardlink,file_name);

  for (const char *companion : {"-journal", "-wal", "-shm"}) {
    const auto companion_directory_state =
        files.path() /
        (std::string("companion-directory") + companion + "-state");
    make_private(companion_directory_state);
    make_private(
        companion_directory_state /
            (std::string(file_name) + companion));
    expect_permission_denied(companion_directory_state,file_name);

    const auto companion_hardlink_state =
        files.path() /
        (std::string("companion-hardlink") + companion + "-state");
    make_private(companion_hardlink_state);
    const auto companion_hardlink_source =
        files.path() /
        (std::string("companion-hardlink") + companion + "-source");
    touch(companion_hardlink_source);
    std::filesystem::create_hard_link(
        companion_hardlink_source,
        companion_hardlink_state /
            (std::string(file_name) + companion));
    expect_permission_denied(companion_hardlink_state,file_name);
  }

  const auto unsafe_state = files.path() / "unsafe-state";
  make_private(unsafe_state);
  const auto unsafe_database = unsafe_state / file_name;
  touch(unsafe_database);
  widen_test_file(unsafe_database);
  expect_permission_denied(unsafe_state,file_name);


 }
 // 真实事务跨越首个WAL-index页，不能只模拟内存映射调用。 / The actual transaction spans the first WAL-index page; mocking memory-mapping calls alone is insufficient.
 { InspectableSQLiteStore first(temporary.path()/"large",false),second(temporary.path()/"large",false);
   const citizen_sdk::Bytes large(20*1024*1024,31);first.write_blob(large);assert(second.blob()==large); }
 // 验证生产VFS继续绑定已打开的目录身份。 / Verify that the production VFS continues to bind the open directory identity.
 verify_wal(temporary.path()/"wal");
 const auto bound=temporary.path()/"bound", original=temporary.path()/"original";
 { InspectableSQLiteStore store(bound,false);store.write_value(21);
 std::error_code error;std::filesystem::rename(bound,original,error);assert(error);
 store.write_value(22); }
 std::filesystem::rename(bound,original);
 { InspectableSQLiteStore store(original,false);assert(store.value()==22); }
 const auto concurrent=temporary.path()/"process";
 { InspectableSQLiteStore store(concurrent,false);store.write_value(0);
   SECURITY_ATTRIBUTES attributes{sizeof(SECURITY_ATTRIBUTES),nullptr,TRUE};
   citizen_sdk::windows::UniqueHandle ready(CreateEventW(&attributes,TRUE,FALSE,nullptr)),start(CreateEventW(&attributes,TRUE,FALSE,nullptr));assert(ready&&start);
   auto process=child(L"--writer \""+concurrent.native()+L"\" "+std::to_wstring(reinterpret_cast<uintptr_t>(ready.get()))+L" "+std::to_wstring(reinterpret_cast<uintptr_t>(start.get())),true);
   assert(WaitForSingleObject(ready.get(),30000)==WAIT_OBJECT_0);assert(SetEvent(start.get()));store.increment(40);completed(process.get());assert(store.value()==80);
 }
 const auto crashed=temporary.path()/"unclean";
 auto process=child(L"--commit-child \""+crashed.native()+L"\"",false);completed(process.get());
 { InspectableSQLiteStore store(crashed,false);assert(store.value()==73); }
 { InspectableSQLiteStore fixture(temporary.path()/"rollback-public",false); fixture.rollback_fixture(); }
 { InspectableSQLiteStore fixture(temporary.path()/"rollback-secure",true); fixture.rollback_fixture(); }
 return 0;
}
#endif

#if CITIZENSDK_CHECK == 4 // vault
// 以真实Rust仓储和生产状态机验证金库代际、跨进程锁及退役。 / Verify the intergenerational, cross-process locking and retirement of vaults with real Rust warehousing and production status machines.

#include <windows.h>
#include <bcrypt.h>
#include <algorithm>
#include <chrono>
#include <future>
#include <stdexcept>
#include <vector>
#include <array>
#include <cassert>
#include <cstring>
#include <functional>
#include <map>
#include <string>
#include <utility>

#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif

namespace {
using namespace citizen_sdk::windows;

template <class Function>
void fails(citizensdk_error_code_t expected, Function &&function) {
  bool rejected = false;
  try { function(); }
  catch (const citizen_sdk::HostError &error) { rejected = error.code() == expected; }
  assert(rejected);
}

AuthenticationResult authenticated() {
  constexpr uint8_t value[] = {'s', 'y', 'n', 't', 'h', 'e', 't', 'i', 'c'};
  return {CITIZENSDK_OK, citizen_sdk::SensitiveBytes(value, sizeof(value))};
}

citizen_sdk::VaultObject synthetic_object(const citizen_sdk::WalletKey &key) {
  BCRYPT_RSAKEY_BLOB header{BCRYPT_RSAPUBLIC_MAGIC, 2048, 3, 256, 0, 0};
  citizen_sdk::Bytes public_blob(sizeof(header) + 3 + 256, 0);
  std::memcpy(public_blob.data(), &header, sizeof(header));
  public_blob[sizeof(header)] = 1;
  public_blob[sizeof(header) + 2] = 1;
  public_blob[sizeof(header) + 3] = 0x80;
  public_blob.back() = 1;
  citizen_sdk::VaultObject object;object.key_name=cng_key_name(key, "");object.public_blob=std::move(public_blob);
  object.name=citizen_sdk::Bytes{1,2,3,4};object.auth_salt=citizen_sdk::Bytes(key.generation.begin(),key.generation.end());return object;
}

struct FakeSystem final {
  CngAvailability available{CngAvailability::kAvailable};
  bool authentication_available{true};
  bool cancel{false};
  bool delete_fails{false};
  bool enumerate_fails{false};
  bool decrypt_fails{false};
  unsigned created{};
  unsigned deleted{};
  unsigned decrypted{};
  unsigned prompted{};
  std::map<std::string, citizen_sdk::VaultObject> keys;
  std::function<void()> on_create;
  std::function<void()> on_unlock;
  std::function<void()> on_decrypt;

  SecretVaultServices services() {
    return {
      [this] { return available; },
      [this] {
        if (enumerate_fails) throw citizen_sdk::HostError(CITIZENSDK_ERROR_UNAVAILABLE, "合成系统枚举失败");
        std::vector<std::string> names;
        for (const auto &entry : keys) names.push_back(entry.first);
        return names;
      },
      [this] { return authentication_available; },
      [this](uint64_t id) {
        assert(id != 0); ++prompted;
        if (on_unlock) on_unlock();
        return cancel ? CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED : CITIZENSDK_OK;
      },
      [this](uint64_t host_operation_id) {
        assert(host_operation_id != 0);
        ++prompted;
        return cancel ? AuthenticationResult{CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED, {}}
                      : authenticated();
      },
      [this](uint64_t host_operation_id) {
        assert(host_operation_id != 0);
        ++prompted;
        if (on_unlock) on_unlock();
        return cancel ? AuthenticationResult{CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED, {}}
                      : authenticated();
      },
      [this](const citizen_sdk::WalletKey &key, const citizen_sdk::SensitiveBytes &password) {
        assert(!password.empty());
        ++created;
        const auto object = synthetic_object(key);
        keys.emplace(object.key_name, object);
        if (on_create) on_create();
        return object;
      },
      [this](const citizen_sdk::VaultObject &object) {
        return keys.count(object.key_name) == 1;
      },
      [](const citizen_sdk::VaultObject &, const uint8_t *input) {
        assert(input != nullptr);
        return citizen_sdk::Bytes(256, 0x2a);
      },
      [this](const citizen_sdk::VaultObject &object, const citizen_sdk::Bytes &wrapped,
              const citizen_sdk::SensitiveBytes &password, uint8_t *output) {
        assert(keys.count(object.key_name) == 1 && wrapped.size() == 256 && !password.empty());
        ++decrypted;
        std::fill_n(output, 32, 0x3c);
        if (on_decrypt) on_decrypt();
        if (decrypt_fails) throw citizen_sdk::HostError(CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, "synthetic failure");
      },
      [this](const citizen_sdk::WalletKey &key, const std::optional<citizen_sdk::VaultObject> &) {
        ++deleted;
        if (delete_fails) throw citizen_sdk::HostError(CITIZENSDK_ERROR_UNAVAILABLE, "synthetic deletion failure");
        keys.erase(cng_key_name(key, ""));
      }
    };
  }
};

void expect(bool value) {
  if (!value) throw std::runtime_error("CitizenSDK generation serialization test failed");
}

int retire_child(int count, wchar_t **arguments) {
  if (count != 6) return 2;
  citizen_sdk::WalletKey wallet{};
  const std::wstring generation(arguments[3]);
  if (generation.size() != 32) return 2;
  for (std::size_t index = 0; index < 16; ++index) {
    const auto digit = [](wchar_t value) -> int {
      if (value >= L'0' && value <= L'9') return value - L'0';
      if (value >= L'a' && value <= L'f') return value - L'a' + 10;
      return -1;
    };
    const int high = digit(generation[index * 2]);
    const int low = digit(generation[index * 2 + 1]);
    if (high < 0 || low < 0) return 2;
    wallet.generation[index] = static_cast<uint8_t>((high << 4) | low);
  }
  UniqueHandle blocked(::OpenEventW(EVENT_MODIFY_STATE, FALSE, arguments[4]));
  UniqueHandle proceed(::OpenEventW(SYNCHRONIZE, FALSE, arguments[5]));
  if (!blocked || !proceed) return 2;
  bool busy = false;
  try { GenerationLock denied(wallet,"",0); }
  catch (const citizen_sdk::HostError &error) { busy = error.code() == CITIZENSDK_ERROR_BUSY; }
  if (!busy || !::SetEvent(blocked.get()) ||
      ::WaitForSingleObject(proceed.get(), 30000) != WAIT_OBJECT_0) return 3;
  try {
    citizen_sdk::windows::test::VaultFixture store{std::filesystem::path(arguments[2])};
    FakeSystem system;
    auto services = system.services();
    bool deleted = false;
    services.delete_key = [&](const citizen_sdk::WalletKey &key, const std::optional<citizen_sdk::VaultObject> &object) {
      // 进入物理删除时必须已经看到父进程写完的对象与本次退休墓碑。 / When entering the physical deletion, you must have seen the object written by the parent process and the retirement tombstone.
      expect(object.has_value() && !store.is_generation_active(key));
      deleted = true;
    };
    SecretVault vault(store, std::move(services), "");
    std::array<uint8_t, 16> operation{};
    operation[0] = 10;
    vault.retire_wallet_kek(wallet, operation);
    expect(deleted && !store.load_vault_object(wallet));
    return 0;
  } catch (...) { return 4; }
}

void cross_process_retirement(citizen_sdk::VaultStore &store, const std::filesystem::path &directory) {
  citizen_sdk::WalletKey wallet{};
  expect(::BCryptGenRandom(nullptr, wallet.generation.data(),
      static_cast<ULONG>(wallet.generation.size()), BCRYPT_USE_SYSTEM_PREFERRED_RNG) >= 0);
  const std::string narrow_generation = cng_key_name(wallet, "").substr(11);
  const std::wstring generation(narrow_generation.begin(), narrow_generation.end());
  const std::wstring event_root = L"Local\\citizensdk.test." +
      std::to_wstring(::GetCurrentProcessId()) + L"." + generation;
  const std::wstring blocked_name = event_root + L".blocked";
  const std::wstring proceed_name = event_root + L".proceed";
  UniqueHandle blocked(::CreateEventW(nullptr, TRUE, FALSE, blocked_name.c_str()));
  UniqueHandle proceed(::CreateEventW(nullptr, TRUE, FALSE, proceed_name.c_str()));
  expect(blocked && proceed);
  std::array<wchar_t, 32768> executable{};
  const DWORD length = ::GetModuleFileNameW(nullptr, executable.data(),
                                           static_cast<DWORD>(executable.size()));
  expect(length > 0 && length < executable.size());
  std::wstring command = L"\"" + std::wstring(executable.data(), length) +
      L"\" --retire \"" + directory.native() + L"\" " + generation +
      L" \"" + blocked_name + L"\" \"" + proceed_name + L"\"";
  FakeSystem system;
  SecretVault vault(store, system.services(), "");
  UniqueHandle process;
  UniqueHandle thread;
  system.on_create = [&] {
    STARTUPINFOW startup{};
    startup.cb = static_cast<DWORD>(sizeof(startup));
    PROCESS_INFORMATION information{};
    expect(::CreateProcessW(executable.data(), command.data(), nullptr, nullptr, FALSE,
        CREATE_NO_WINDOW, nullptr, nullptr, &startup, &information));
    process.reset(information.hProcess);
    thread.reset(information.hThread);
    // 子进程确实尝试取得同一 production mutex 并返回 BUSY，而非仅依赖延时猜测。 / The child process does try to get the same production mutex and return BUSY, instead of relying only on the delay guess.
    expect(::WaitForSingleObject(blocked.get(), 30000) == WAIT_OBJECT_0);
  };
  std::array<uint8_t, 16> operation{};
  operation[0] = 9;
  try {
    vault.ensure_wallet_kek(101, wallet, operation);
    expect(store.load_vault_object(wallet).has_value());
    expect(::SetEvent(proceed.get()));
    expect(::WaitForSingleObject(process.get(), 30000) == WAIT_OBJECT_0);
    DWORD exit_code = 1;
    expect(::GetExitCodeProcess(process.get(), &exit_code) && exit_code == 0);
    expect(!store.is_generation_active(wallet) && !store.load_vault_object(wallet));
  } catch (...) {
    (void)::SetEvent(proceed.get());
    if (process && ::WaitForSingleObject(process.get(), 30000) != WAIT_OBJECT_0) {
      (void)::TerminateProcess(process.get(), 5);
      (void)::WaitForSingleObject(process.get(), 30000);
    }
    throw;
  }
}

}  // namespace


namespace {
// 仅使用合成凭据；不访问真实钱包和设备认证界面。 / Only use synthetic credentials; do not access the real wallet and device authentication interface.
void headless_credential_contract() {
  using namespace citizen_sdk::windows;
  UserAuth auth;
  assert(!auth.available());
  assert(auth.create_vault_password(41).code == CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED);
  assert(auth.unlock_vault_password(0).code == CITIZENSDK_ERROR_INVALID_ARGUMENT);
  struct Provider final {
    UserAuth *auth{};
    std::vector<uint8_t> bytes = std::vector<uint8_t>(12, 'a');
    uint64_t id{};
    uint32_t purpose{};
    unsigned cancellations{}, references{};
    bool provider_idle{true};
    bool hold{}, revoke{}, cancelled{}, throws{};
    std::promise<void> accepted;
    citizensdk_error_code_t response{};
  } provider;
  provider.auth = &auth;
  citizensdk_credential_provider_v1_t binding{
      sizeof(citizensdk_credential_provider_v1_t), CITIZENSDK_ABI_VERSION, &provider,
      +[](void *context, const citizensdk_credential_challenge_v1_t *challenge) {
        auto &p = *static_cast<Provider *>(context);
        assert(challenge->struct_size == sizeof(*challenge) && challenge->abi_version == CITIZENSDK_ABI_VERSION);
        assert(challenge->reserved == 0 && challenge->host_operation_id != 0);
        p.id = challenge->host_operation_id; p.purpose = challenge->key_purpose;
        if (p.throws) throw std::runtime_error("synthetic provider failure");
        if (p.hold) { p.accepted.set_value(); return; }
        const uint8_t nonnull_empty = 0;
        p.response = p.auth->respond(p.id, p.cancelled ? citizensdk_bytes_view_t{nullptr, 0}
            : citizensdk_bytes_view_t{p.bytes.empty() ? &nonnull_empty : p.bytes.data(),
                                     static_cast<uint64_t>(p.bytes.size())});
        if (p.revoke) assert(p.auth->cancel(p.id) == CITIZENSDK_OK);
      },
      +[](void *context, uint64_t id) {
        auto &p = *static_cast<Provider *>(context);
        assert(id == p.id); ++p.cancellations;
      },
      +[](void *context) { ++static_cast<Provider *>(context)->references; },
      +[](void *context) { --static_cast<Provider *>(context)->references; },
      +[](void *context) -> uint8_t {
        return static_cast<Provider *>(context)->provider_idle ? 1 : 0;
      }};
  auto malformed = binding;
  malformed.cancel = nullptr;
  assert(auth.configure(&malformed) == CITIZENSDK_ERROR_INVALID_ARGUMENT);
  assert(!auth.available());
  assert(auth.configure(&binding) == CITIZENSDK_OK && auth.available());
  assert(provider.references == 1);
  auto created = auth.create_vault_password(41);
  assert(provider.id == 41 && provider.purpose == 1);
  assert(created.code == CITIZENSDK_OK && created.password.size() == 12);
  provider.bytes[0] = 'b';
  assert(created.password.data()[0] == 'a'); // 回调返回后独立持有可擦除副本。 / Hold an erasable copy independently after returning the callback.
  created.password.clear();
  assert(auth.respond(41, {provider.bytes.data(), 12}) == CITIZENSDK_ERROR_INVALID_STATE);
  provider.bytes.assign(1024, 'a');
  auto unlocked = auth.unlock_vault_password(42);
  assert(provider.id == 42 && provider.purpose == 2);
  assert(unlocked.code == CITIZENSDK_OK && unlocked.password.size() == 1024);
  unlocked.password.clear();
  for (const auto length : {0, 11, 1025}) {
    provider.bytes.assign(static_cast<std::size_t>(length), 'a');
    provider.bytes.reserve(1); // 非NULL空输入不能冒充null取消。 / Non-NULL empty input cannot be canceled as null.
    const auto invalid = auth.unlock_vault_password(43);
    assert(invalid.code == CITIZENSDK_ERROR_INVALID_ARGUMENT);
    assert(provider.response == CITIZENSDK_ERROR_INVALID_ARGUMENT);
  }
  provider.bytes.assign(12, 'a');
  provider.bytes[2] = 0xc0;
  assert(auth.unlock_vault_password(44).code == CITIZENSDK_ERROR_INVALID_ARGUMENT);
  provider.bytes[2] = 0;
  assert(auth.unlock_vault_password(45).code == CITIZENSDK_ERROR_INVALID_ARGUMENT);
  provider.bytes[2] = 'a';
  provider.cancelled = true;
  assert(auth.unlock_vault_password(46).code == CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED);
  provider.cancelled = false;
  provider.revoke = true;
  auto revoked = auth.unlock_vault_password(47);
  assert(revoked.code == CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED && revoked.password.empty());
  provider.revoke = false;
  provider.throws = true;
  assert(auth.unlock_vault_password(48).code == CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED);
  provider.throws = false;
  // Host隔离、真实请求号、取消和迟到回包不以UI是否显示为判断依据。 / Host isolation, real request number, cancellation and late return package are not judged by whether the UI is displayed.
  provider.hold = true;
  auto accepted = provider.accepted.get_future();
  auto pending = std::async(std::launch::async, [&] { return auth.unlock_vault_password(49); });
  assert(accepted.wait_for(std::chrono::seconds(2)) == std::future_status::ready);
  assert(!auth.idle());
  assert(auth.configure(nullptr) == CITIZENSDK_ERROR_BUSY);
  assert(auth.unlock_vault_password(49).code == CITIZENSDK_ERROR_CONFLICT);
  UserAuth other;
  assert(other.respond(49, {provider.bytes.data(), 12}) == CITIZENSDK_ERROR_INVALID_STATE);
  auth.cancel_all();
  assert(pending.wait_for(std::chrono::seconds(2)) == std::future_status::ready);
  auto stopped = pending.get();
  assert(stopped.code == CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED && stopped.password.empty());
  assert(auth.respond(49, {provider.bytes.data(), 12}) == CITIZENSDK_ERROR_INVALID_STATE);
  assert(auth.idle() && provider.cancellations == 3);
  provider.provider_idle = false;
  assert(!auth.idle()); // 已取消Core等待，不等于提供者异步资源排空。 / Cancelling the Core wait does not mean provider asynchronous resources have drained.
  assert(auth.configure(nullptr) == CITIZENSDK_ERROR_BUSY);
  provider.provider_idle = true;
  assert(auth.configure(nullptr) == CITIZENSDK_OK && !auth.available());
  assert(provider.references == 0);
}
}  // namespace

int wmain(int count, wchar_t **arguments) {
  if (count > 1 && std::wstring(arguments[1]) == L"--retire") return retire_child(count, arguments);
  headless_credential_contract();
  using namespace citizen_sdk::windows;
  citizen_sdk::windows::test::TempDirectory temporary("secret-vault");
  citizen_sdk::windows::test::VaultFixture store(temporary.path() / "state");
  citizen_sdk::windows::test::VaultFixture other_store(temporary.path() / "state");
  FakeSystem system;
  SecretVault vault(store, system.services(), "");
  SecretVault other(other_store, system.services(), "");
  std::array<uint8_t, 16> operation{};
  operation[0] = 7;
  auto competing = operation;
  competing[0] = 8;
  citizen_sdk::WalletKey wallet{};
  wallet.generation[0] = 1;
  std::array<uint8_t, 32> output{};
  const auto zero = [&] {
    return std::all_of(output.begin(), output.end(), [](uint8_t byte) { return byte == 0; });
  };

  assert(vault.availability() == CITIZENSDK_HOST_VAULT_AVAILABLE);
  system.authentication_available = false;
  assert(vault.availability() == CITIZENSDK_HOST_VAULT_NO_STRONG_USER_AUTHENTICATION);
  fails(CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, [&] { vault.ensure_wallet_kek(101, wallet, operation); });
  assert(system.created == 0);
  system.authentication_available = true;
  system.available = CngAvailability::kUnsupported;
  assert(vault.availability() == CITIZENSDK_HOST_VAULT_UNSUPPORTED);
  system.available = CngAvailability::kUnavailable;
  assert(vault.availability() == CITIZENSDK_HOST_VAULT_UNAVAILABLE);
  system.available = CngAvailability::kAvailable;
  assert(!vault.has_wallet_kek(wallet));
  assert(!vault.has_any_wallet_key(0));
  system.enumerate_fails = true;
  fails(CITIZENSDK_ERROR_UNAVAILABLE, [&] { (void)vault.has_any_wallet_key(0); });
  system.enumerate_fails = false;
  output.fill(0xa5);
  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { vault.unwrap_dek(1, wallet, citizen_sdk::Bytes(256), output.data()); });
  assert(zero() && vault.idle());
  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { vault.wrap_dek(102, wallet, operation, output.data()); });
  assert(!store.is_generation_active(wallet) && system.created == 0);

  system.cancel = true;
  fails(CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED, [&] { vault.ensure_wallet_kek(101, wallet, operation); });
  assert(system.created == 0 && !store.load_vault_object(wallet));
  system.cancel = false;
  vault.ensure_wallet_kek(101, wallet, operation);
  assert(vault.has_wallet_kek(wallet) && system.created == 1);
  assert(vault.has_any_wallet_key(0) && !vault.has_any_wallet_key(UINT32_MAX));
  // 独立认证一次，不读取旧DEK；取消和重试各自拥有独立认证结果。 / Independent authentication once, do not read the old DEK; cancel and retry to have independent authentication results.
  const unsigned before_add = system.prompted;
  vault.authorize_add_accounts(111, wallet, competing);
  assert(system.prompted == before_add + 1 && system.decrypted == 0 && vault.idle());
  system.cancel = true;
  fails(CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED, [&] { vault.authorize_add_accounts(112, wallet, competing); });
  system.cancel = false;
  vault.authorize_add_accounts(113, wallet, competing);
  assert(system.prompted == before_add + 3 && system.decrypted == 0 && vault.idle());
  const unsigned prompts = system.prompted;
  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { other.ensure_wallet_kek(101, wallet, competing); });
  assert(system.created == 1 && system.deleted == 0 && system.prompted == prompts);
  vault.ensure_wallet_kek(101, wallet, operation);
  assert(system.created == 1);

  // 新追加操作复用原钥，不能触发创建认证或改变创建归属。 / The new additional operation reuses the original key, which cannot trigger the creation of authentication or change the creation attribution.
  const citizen_sdk::Bytes wrapped = vault.wrap_dek(102, wallet, competing, output.data());
  assert(system.created == 1 && system.prompted == prompts);
  assert(wrapped.size() == 256);
  vault.unwrap_dek(2, wallet, wrapped, output.data());
  assert(output[0] == 0x3c && vault.idle());
  system.cancel = true;
  fails(CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED, [&] { vault.unwrap_dek(3, wallet, wrapped, output.data()); });
  assert(zero() && vault.idle());
  system.cancel = false;
  system.decrypt_fails = true;
  fails(CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, [&] { vault.unwrap_dek(4, wallet, wrapped, output.data()); });
  assert(zero() && vault.idle());
  system.decrypt_fails = false;

  // 同一操作重入不能消费/结束原操作的租约；拒绝路径仍清空它自己的输出。 / The same operation re-enters the lease that cannot consume/end the original operation; the rejection path still emptys its own output.
  system.on_unlock = [&] {
    std::array<uint8_t, 32> another_output{};
    another_output.fill(0xa5);
    fails(CITIZENSDK_ERROR_CONFLICT, [&] { vault.unwrap_dek(5, wallet, wrapped, another_output.data()); });
    assert(!vault.idle() && std::all_of(another_output.begin(), another_output.end(),
        [](uint8_t byte) { return byte == 0; }));
  };
  vault.unwrap_dek(5, wallet, wrapped, output.data());
  system.on_unlock = {};
  assert(vault.idle());

  // 合成认证回调同步重入另一实例退休：禁止解封旧 key，墓碑阻止再次 ensure。 / Synthetic authentication callback synchronously re-enters another instance to retire: it is forbidden to unblock the old key, and the tombstone prevents it from being ensured again.
  const unsigned decryptions = system.decrypted;
  system.on_unlock = [&] { other.retire_wallet_kek(wallet, competing); };
  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { vault.unwrap_dek(6, wallet, wrapped, output.data()); });
  system.on_unlock = {};
  assert(zero() && system.decrypted == decryptions && vault.idle() && !vault.has_wallet_kek(wallet));
  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { vault.ensure_wallet_kek(101, wallet, operation); });

  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { vault.wrap_dek(102, wallet, competing, output.data()); });

  wallet.generation[0] = 2;
  vault.ensure_wallet_kek(101, wallet, operation);
  system.on_decrypt = [&] { other.retire_wallet_kek(wallet, competing); };
  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { vault.unwrap_dek(7, wallet, wrapped, output.data()); });
  system.on_decrypt = {};
  assert(zero() && vault.idle());

  wallet.generation[0] = 3;
  vault.ensure_wallet_kek(101, wallet, operation);
  system.delete_fails = true;
  fails(CITIZENSDK_ERROR_UNAVAILABLE, [&] { vault.retire_wallet_kek(wallet, operation); });
  assert(!store.is_generation_active(wallet) && store.load_vault_object(wallet) &&
      system.keys.count(cng_key_name(wallet, "")) == 1 && !vault.has_wallet_kek(wallet));
  assert(vault.has_any_wallet_key(0)); // 元数据退休但系统删除失败，钥仍实际存在。 / The metadata is retired, but the system fails to delete it, and the key still exists.
  system.delete_fails = false;
  vault.retire_wallet_kek(wallet, operation);
  assert(!store.load_vault_object(wallet) && system.keys.count(cng_key_name(wallet, "")) == 0);
  vault.retire_wallet_kek(wallet, operation);

  // 模拟 PCP 已持久化但对象行尚未写入便崩溃；generation 定址仍能清理。 / The simulation PCP has been persisted, but the object row collapses before it is written; generation addressing can still be cleaned up.
  wallet.generation[0] = 4;
  assert(store.ensure_generation(wallet, operation));
  const auto orphan = synthetic_object(wallet);
  system.keys.emplace(orphan.key_name, orphan);
  assert(vault.has_any_wallet_key(0)); // 即使对象行尚未写入，也从系统枚举发现实际钥。 / Even if the object row has not been written, the actual key can be found from the system enumeration.
  vault.retire_wallet_kek(wallet, operation);
  assert(system.keys.count(orphan.key_name) == 0 && !store.ensure_generation(wallet, operation));

  // 对象已被同操作写入：生产 CAS 重复/写后错误路径确认同一提交，不删除成功方。 / The object has been written by the same operation: the error path after the production CAS is repeated/written confirms the same submission, and the successful party is not deleted.
  wallet.generation[0] = 5;
  const unsigned deletions = system.deleted;
  system.on_create = [&] { other_store.store_vault_object_if_owned(wallet, operation, synthetic_object(wallet)); };
  vault.ensure_wallet_kek(101, wallet, operation);
  system.on_create = {};
  assert(vault.has_wallet_kek(wallet) && system.deleted == deletions);
  vault.retire_wallet_kek(wallet, operation);

  // CNG 返回后 ownership 被撤销：条件写入失败，不能在失败方路径擅自删 key。 / Ownership is revoked after CNG is returned: the conditional writing failed, and the key cannot be deleted without authorization in the failed path.
  wallet.generation[0] = 6;
  system.on_create = [&] { other_store.retire_generation(wallet, competing); };
  const unsigned before_failure = system.deleted;
  fails(CITIZENSDK_ERROR_KEY_INVALIDATED, [&] { vault.ensure_wallet_kek(101, wallet, operation); });
  system.on_create = {};
  assert(system.deleted == before_failure && system.keys.count(cng_key_name(wallet, "")) == 1);
  vault.retire_wallet_kek(wallet, operation);
  assert(system.keys.empty() && vault.idle() && other.idle());
  assert(!vault.has_any_wallet_key(0));
  const std::string unknown = "citizensdk." + std::string(32, 'f');
  system.keys.emplace(unknown, citizen_sdk::VaultObject{});
  fails(CITIZENSDK_ERROR_INTEGRITY, [&] { (void)vault.has_any_wallet_key(0); });
  system.keys.erase(unknown);
  auto first = wallet; first.generation[0] = 7;
  auto second = wallet; second.generation[0] = 8;
  vault.ensure_wallet_kek(103, first, operation);
  vault.ensure_wallet_kek(104, second, competing);
  vault.retire_wallet_kek(first, operation);
  assert(vault.has_any_wallet_key(0));
  vault.retire_wallet_kek(second, competing);
  assert(!vault.has_any_wallet_key(0));
  try { cross_process_retirement(store, temporary.path() / "state"); }
  catch (...) { return 1; }
  return 0;
}
#endif

#if CITIZENSDK_CHECK == 5 // cng
// 验证TPM提供程序属性、错误映射及显式隔离硬件授权入口。 / Verify TPM provider attributes, error mapping and explicit isolation hardware authorization entrance.

#include <windows.h>
#include <bcrypt.h>
#include <ncrypt.h>
#include <algorithm>
#include <array>
#include <cassert>
#include <cstdio>
#include <cstring>
#include <optional>
#include <stdexcept>
#include <string>

#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif

namespace {
using namespace citizen_sdk::windows;

void expect(bool condition) {
  if (!condition) throw std::runtime_error("CitizenSDK isolated TPM contract failed");
}

citizen_sdk::SensitiveBytes test_password() {
  // 公开合成输入，不是生产口令、账户材料或可恢复真实机密的夹具。 / Public synthetic input is not the production of passwords, account materials or fixtures that can recover real secrets.
  constexpr uint8_t input[] = {'s', 'y', 'n', 't', 'h', 'e', 't', 'i', 'c', '-', 't', 'p', 'm'};
  return citizen_sdk::SensitiveBytes(input, sizeof(input));
}

bool isolated_tpm_enabled() {
  wchar_t value[128]{};
  const DWORD length = ::GetEnvironmentVariableW(L"CITIZENSDK_WINDOWS_ISOLATED_TPM_TEST",
                                                  value, 128);
  return length > 0 && length < 128 &&
      std::wstring(value, length) == L"isolated-tpm-and-dictionary-attack-budget";
}

struct NcryptHandle final {
  NCRYPT_HANDLE value{};
  ~NcryptHandle() { if (value != 0) (void)::NCryptFreeObject(value); }
};

void require_authentication_failure(SECURITY_STATUS status) {
  const auto mapped = map_cng_error(static_cast<uint32_t>(status), CITIZENSDK_ERROR_INTERNAL);
  // 锁定、坏格式或丢失 key 不算认证检查通过，避免“全都坏了”形成假阳性。 / Pinned, bad format or lost key is not considered to pass the authentication check, to avoid "all broken" to form a false positive.
  expect(status != ERROR_SUCCESS && mapped.code == CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED &&
      !mapped.dictionary_attack_lockout);
}

void unauthorized_decrypt(NCRYPT_PROV_HANDLE provider, const citizen_sdk::VaultObject &object,
                          const citizen_sdk::Bytes &wrapped, bool wrong_password) {
  NcryptHandle key;
  const std::wstring name(object.key_name.begin(), object.key_name.end());
  const SECURITY_STATUS opened = ::NCryptOpenKey(provider, &key.value, name.c_str(), 0,
                                                NCRYPT_SILENT_FLAG);
  if (opened != ERROR_SUCCESS) {
    require_authentication_failure(opened);
    return;
  }
  if (wrong_password) {
    // 仅隔离 opt-in 路径提交一次错误授权；生产 availability/open/sign 不运行此探针。 / Only the isolated opt-in path submits an error authorization once; production availability/open/sign does not run this probe.
    wchar_t wrong[] = L"synthetic-wrong-authorization";
    const SECURITY_STATUS set = ::NCryptSetProperty(key.value, NCRYPT_PIN_PROPERTY,
        reinterpret_cast<PBYTE>(wrong), static_cast<DWORD>(sizeof(wrong)), NCRYPT_SILENT_FLAG);
    ::SecureZeroMemory(wrong, sizeof(wrong));
    if (set != ERROR_SUCCESS) {
      require_authentication_failure(set);
      return;
    }
  }
  citizen_sdk::SensitiveBytes output(32);
  BCRYPT_OAEP_PADDING_INFO padding{BCRYPT_SHA256_ALGORITHM, nullptr, 0};
  DWORD written = 0;
  require_authentication_failure(::NCryptDecrypt(key.value,
      const_cast<PBYTE>(wrapped.data()), static_cast<DWORD>(wrapped.size()),
      &padding, output.data(), 32, &written, NCRYPT_PAD_OAEP_FLAG | NCRYPT_SILENT_FLAG));
}

int cold_process_child(int count, wchar_t **arguments) {
  // 子模式也独立检查 opt-in，不能因父进程的参数或缺少环境变量静默跳过后返回成功。 / The sub-mode also checks opt-in independently, and cannot return success after silently skipping due to the parameters of the parent process or the lack of environment variables.
  if (count != 5 || std::wstring(arguments[1]) != L"--isolated-decrypt" ||
      !isolated_tpm_enabled()) return 2;
  try {
    const std::wstring name(arguments[2]);
    const std::wstring ciphertext(arguments[3]);
    const std::wstring mode(arguments[4]);
    const auto hex_digit = [](wchar_t value) -> int {
      if (value >= L'0' && value <= L'9') return value - L'0';
      if (value >= L'a' && value <= L'f') return value - L'a' + 10;
      return -1;
    };
    expect(name.size() == 43 && name.compare(0, 11, L"citizensdk.") == 0 &&
        std::all_of(name.begin() + 11, name.end(),
            [&](wchar_t value) { return hex_digit(value) >= 0; }) &&
        ciphertext.size() == 512 && (mode == L"no-pin" || mode == L"wrong-pin"));
    citizen_sdk::Bytes wrapped(256);
    for (std::size_t index = 0; index < wrapped.size(); ++index) {
      const int high = hex_digit(ciphertext[index * 2]);
      const int low = hex_digit(ciphertext[index * 2 + 1]);
      expect(high >= 0 && low >= 0);
      wrapped[index] = static_cast<uint8_t>((high << 4) | low);
    }
    citizen_sdk::VaultObject object;
    object.key_name.reserve(name.size());
    for (const wchar_t value : name) object.key_name.push_back(static_cast<char>(value));
    NcryptHandle provider;
    expect(::NCryptOpenStorageProvider(&provider.value,
        MS_PLATFORM_KEY_STORAGE_PROVIDER, 0) == ERROR_SUCCESS);
    // 冷进程没有父进程的 provider/key 句柄与正确口令；只打开公开名称并尝试一次解密。 / The cold process does not have the provider/key handle and correct password of the parent process; only open the public name and try to decrypt it once.
    // 只有明确的认证拒绝才成功，锁定、启动失败、无 key 或其它错误均不能冒充通过。 / Only a clear authentication rejection can be successful, and pinned, startup failure, no key or other errors cannot be impersonated to pass.
    unauthorized_decrypt(provider.value, object, wrapped, mode == L"wrong-pin");
    return 0;
  } catch (...) { return 1; }
}

void cold_process_rejection(const citizen_sdk::VaultObject &object, const citizen_sdk::Bytes &wrapped,
                            bool wrong_password) {
  expect(isolated_tpm_enabled() && wrapped.size() == 256);
  std::array<wchar_t, 32768> executable{};
  const DWORD length = ::GetModuleFileNameW(nullptr, executable.data(),
                                           static_cast<DWORD>(executable.size()));
  expect(length > 0 && length < executable.size());
  std::wstring ciphertext;
  ciphertext.reserve(wrapped.size() * 2);
  constexpr wchar_t digits[] = L"0123456789abcdef";
  for (const uint8_t byte : wrapped) {
    ciphertext.push_back(digits[byte >> 4]);
    ciphertext.push_back(digits[byte & 15]);
  }
  // 命令行仅携带公开 key_name 与 RSA 封装密文；不传 DEK、PIN、口令或账户秘密。 / The command line only carries public key_name and RSA encapsulated cidtext; DEK, PIN, password or account secrets are not transmitted.
  const std::wstring name(object.key_name.begin(), object.key_name.end());
  std::wstring command = L"\"" + std::wstring(executable.data(), length) +
      L"\" --isolated-decrypt " + name + L" " + ciphertext +
      (wrong_password ? L" wrong-pin" : L" no-pin");
  STARTUPINFOW startup{};
  startup.cb = static_cast<DWORD>(sizeof(startup));
  PROCESS_INFORMATION information{};
  expect(::CreateProcessW(executable.data(), command.data(), nullptr, nullptr, FALSE,
      CREATE_NO_WINDOW, nullptr, nullptr, &startup, &information));
  UniqueHandle process(information.hProcess);
  UniqueHandle thread(information.hThread);
  const DWORD waited = ::WaitForSingleObject(process.get(), 30000);
  if (waited != WAIT_OBJECT_0) {
    // 只终止本次启动且尚未结束的测试子进程；超时从不视作认证拒绝。 / Only terminate the test sub-process that has been started this time and has not been completed; the timeout is never regarded as an authentication rejection.
    (void)::TerminateProcess(process.get(), 3);
    (void)::WaitForSingleObject(process.get(), 30000);
    expect(false);
  }
  DWORD exit_code = 1;
  expect(::GetExitCodeProcess(process.get(), &exit_code) && exit_code == 0);
}

void isolated_tpm_contract() {
  Cng cng("");
  expect(cng.availability() == CngAvailability::kAvailable);
  citizen_sdk::WalletKey wallet{};
  expect(::BCryptGenRandom(nullptr, wallet.generation.data(),
      static_cast<ULONG>(wallet.generation.size()), BCRYPT_USE_SYSTEM_PREFERRED_RNG) >= 0);
  std::optional<citizen_sdk::VaultObject> object;
  bool deleted = false;
  try {
    citizen_sdk::SensitiveBytes password = test_password();
    object = cng.create_key(wallet, password);
    expect(cng.validate_key(*object));
    citizen_sdk::SensitiveBytes input(32);
    expect(::BCryptGenRandom(nullptr, input.data(), 32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) >= 0);
    const citizen_sdk::Bytes wrapped = cng.encrypt_dek(*object, input.data());
    expect(wrapped.size() == 256);
    const auto positive = [&] {
      citizen_sdk::SensitiveBytes output(32);
      cng.decrypt_dek(*object, wrapped, password, output.data());
      expect(std::memcmp(output.data(), input.data(), 32) == 0);
    };
    positive();
    // warm 后同 provider 重开、跨 provider 重开、显式错误授权都必须被拒绝。 / After warm, the same provider reopening, cross-provider reopening, and explicit error authorization must be rejected.
    // 每个负向之后再跑正确口令，不能把 TPM 全局锁定误判为安全认证。 / Run the correct password after each negative direction, and do not misjudge TPM global pinned as security authentication.
    NcryptHandle provider;
    expect(::NCryptOpenStorageProvider(&provider.value, MS_PLATFORM_KEY_STORAGE_PROVIDER, 0) == ERROR_SUCCESS);
    unauthorized_decrypt(provider.value, *object, wrapped, false);
    positive();
    unauthorized_decrypt(provider.value, *object, wrapped, true);
    positive();
    {
      NcryptHandle another;
      expect(::NCryptOpenStorageProvider(&another.value, MS_PLATFORM_KEY_STORAGE_PROVIDER, 0) == ERROR_SUCCESS);
      unauthorized_decrypt(another.value, *object, wrapped, false);
    }
    positive();
    // 再用两个独立冷进程覆盖无授权/错误授权；每次后续正向检查保护 DA 失败判定。 / Then use two independent cold processes to override unauthorized/error authorization; each subsequent positive check protects DA failure judgment.
    cold_process_rejection(*object, wrapped, false);
    positive();
    cold_process_rejection(*object, wrapped, true);
    positive();
    const citizen_sdk::VaultObject recovered = cng.create_key(wallet, password);
    expect(recovered.key_name == object->key_name && recovered.public_blob == object->public_blob &&
        recovered.name == object->name && recovered.auth_salt == object->auth_salt);
    citizen_sdk::VaultObject changed = *object;
    changed.name.back() ^= 1;
    bool rejected = false;
    try { (void)cng.validate_key(changed); }
    catch (const citizen_sdk::HostError &error) { rejected = error.code() == CITIZENSDK_ERROR_KEY_INVALIDATED; }
    expect(rejected);
    cng.delete_key(wallet, object);
    deleted = true;
    cng.delete_key(wallet, object);  // 精确删除可重试，不扫描其它 key。 / Accurate deletion can be retryed, and other keys are not scanned.
  } catch (...) {
    // 异常退出也只清理本测试随机 generation 的 key，不清 TPM、不重置 DA、不枚举。 / Abnormal exit only cleans up the key of the random generation of this test, does not clear TPM, does not reset DA, and does not enumeration.
    if (!deleted) { try { cng.delete_key(wallet, object); } catch (...) {} }
    throw;
  }
}

}  // namespace

int wmain(int count, wchar_t **arguments) {
  // 硬件正向合同独立返回CTest跳过码；普通合同不能将未执行记为通过。 / The hardware returns the CTest skip code to the contract independently; the ordinary contract cannot be recorded as unexecuted as passed.
  if (count == 2 && std::wstring(arguments[1]) == L"--hardware") {
    if (!isolated_tpm_enabled()) return 77;
    try { isolated_tpm_contract(); } catch (...) { return 1; }
    return 0;
  }
  if (count > 1) return cold_process_child(count, arguments);
  using namespace citizen_sdk::windows;
  constexpr auto failure = CITIZENSDK_ERROR_INTEGRITY;
  const auto success = map_cng_error(ERROR_SUCCESS, failure);
  assert(success.code == CITIZENSDK_OK && !success.dictionary_attack_lockout);
  for (const auto status : {TPM_E_PCP_AUTHENTICATION_FAILED, TPM_E_KEY_NOT_AUTHENTICATED,
                            TPM_20_E_BAD_AUTH, TPM_20_E_AUTH_FAIL, NTE_SILENT_CONTEXT}) {
    const auto mapped = map_cng_error(static_cast<uint32_t>(status), failure);
    assert(mapped.code == CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED && !mapped.dictionary_attack_lockout);
  }
  for (const auto status : {TPM_E_LOCKED_OUT, TPM_20_E_LOCKOUT, TPM_E_PCP_AUTHENTICATION_IGNORED}) {
    const auto mapped = map_cng_error(static_cast<uint32_t>(status), failure);
    assert(mapped.code == CITIZENSDK_ERROR_UNAVAILABLE && mapped.dictionary_attack_lockout);
  }
  assert(map_cng_error(static_cast<uint32_t>(NTE_USER_CANCELLED), failure).code ==
      CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED);
  assert(map_cng_error(static_cast<uint32_t>(NTE_BAD_KEYSET), failure).code ==
      CITIZENSDK_ERROR_KEY_INVALIDATED);
  assert(map_cng_error(static_cast<uint32_t>(NTE_EXISTS), failure).code == CITIZENSDK_ERROR_CONFLICT);
  assert(map_cng_error(0xdeadbeefu, failure).code == failure);

  const CngKeyProperties valid{2048, 0, NCRYPT_ALLOW_DECRYPT_FLAG, 0,
      NCRYPT_PCP_ENCRYPTION_KEY, true, false};
  validate_cng_key_properties(valid);
  for (int field = 0; field < 7; ++field) {
    auto changed = valid;
    switch (field) {
      case 0: changed.length = 1024; break;
      case 1: changed.key_type = NCRYPT_MACHINE_KEY_FLAG; break;
      case 2: changed.key_usage |= NCRYPT_ALLOW_SIGNING_FLAG; break;
      case 3: changed.export_policy = NCRYPT_ALLOW_EXPORT_FLAG; break;
      case 4: changed.pcp_key_usage = NCRYPT_PCP_GENERIC_KEY; break;
      case 5: changed.password_required = false; break;
      case 6: changed.export_allowed = true; break;
    }
    bool rejected = false;
    try { validate_cng_key_properties(changed); }
    catch (const citizen_sdk::HostError &error) { rejected = error.code() == CITIZENSDK_ERROR_INTEGRITY; }
    assert(rejected);
  }

  // 格式边界使用公开合成模数；这不是可用 RSA key，也不宣称执行过 TPM。 / The format boundary uses open synthetic modulus; this is not an available RSA key, nor does it claim to have performed TPM.
  const BCRYPT_RSAKEY_BLOB header{BCRYPT_RSAPUBLIC_MAGIC, 2048, 3, 256, 0, 0};
  citizen_sdk::Bytes public_blob(sizeof(header) + 3 + 256, 0);
  std::memcpy(public_blob.data(), &header, sizeof(header));
  public_blob[sizeof(header)] = 1;
  public_blob[sizeof(header) + 2] = 1;
  public_blob[sizeof(header) + 3] = 0x80;
  public_blob.back() = 1;
  validate_cng_public_blob(public_blob);
  for (int field = 0; field < 6; ++field) {
    auto changed = public_blob;
    switch (field) {
      case 0: changed.pop_back(); break;
      case 1: changed.push_back(0); break;
      case 2: changed[0] ^= 1; break;
      case 3: changed[sizeof(header) + 2] = 3; break;
      case 4: changed[sizeof(header) + 3] = 0; break;
      case 5: changed.back() = 0; break;
    }
    bool invalid = false;
    try { validate_cng_public_blob(changed); }
    catch (const citizen_sdk::HostError &error) { invalid = error.code() == CITIZENSDK_ERROR_INTEGRITY; }
    assert(invalid);
  }

  citizen_sdk::WalletKey wallet{};
  wallet.generation[0] = 0x12;
  assert(cng_key_name(wallet, "") == "citizensdk.12000000000000000000000000000000");
  wallet.wallet_index = 1;
  bool rejected = false;
  try { (void)cng_key_name(wallet, ""); }
  catch (const citizen_sdk::HostError &error) { rejected = error.code() == CITIZENSDK_ERROR_INVALID_ARGUMENT; }
  assert(rejected);
  std::array<uint8_t, 32> output{};
  output.fill(0xa5);
  rejected = false;
  try { Cng("").decrypt_dek(citizen_sdk::VaultObject{}, citizen_sdk::Bytes{}, citizen_sdk::SensitiveBytes{}, output.data()); }
  catch (const citizen_sdk::HostError &error) { rejected = error.code() == CITIZENSDK_ERROR_INVALID_ARGUMENT; }
  assert(rejected && std::all_of(output.begin(), output.end(), [](uint8_t byte) { return byte == 0; }));
  // 合法密文长度但命名空间错误时仍须拒绝并清零，不打开真实TPM。
  output.fill(0xa5);
  rejected = false;
  try { Cng("").decrypt_dek(citizen_sdk::VaultObject{}, citizen_sdk::Bytes(256, 0), citizen_sdk::SensitiveBytes{}, output.data()); }
  catch (const citizen_sdk::HostError &error) { rejected = error.code() == CITIZENSDK_ERROR_INTEGRITY; }
  assert(rejected && std::all_of(output.begin(), output.end(), [](uint8_t byte) { return byte == 0; }));
  return 0;
}
#endif

#if CITIZENSDK_CHECK == 6 // auth
// 平台无关部分直接验证生产UserAuth的回调状态所有权；不冒充WBF/TPM实机。 / The unrelated part of the platform directly verifies the ownership of the callback state of the production UserAuth; it does not pretend to be a WBF/TPM real machine.
#include <cassert>
#include <future>
#include <chrono>
namespace citizen_sdk::windows {
struct UserAuthTest {
  static int ownership() {
    UserAuth owner;
    auto state=std::make_shared<UserAuth::Biometric>();
    std::weak_ptr<UserAuth::Biometric> lifetime=state;
    state->session=1;state->verify_accepted=true;
    owner.biometric_.emplace(71,state);
    state.reset(); // 模拟认证调用栈已经返回，仅实际UserAuth容器保有OS借用。 / The simulated authentication call stack has been returned, and only the actual UserAuth container retains the OS for borrowing.
    owner.prune_biometrics_locked();assert(!lifetime.expired());
    auto callback=owner.biometric_.at(71)->shared_from_this();
    callback->verified=true;callback->matched=true;
    callback->close_completed=true;callback->closed=false; // CLOSE失败不能变成idle。 / CLOSE failure can't become an idle.
    callback.reset();owner.prune_biometrics_locked();assert(!lifetime.expired());
    callback=owner.biometric_.at(71)->shared_from_this();
    callback->closed=true; // CLOSE成功也不能覆盖尚未确认的Wait排空屏障。 / A successful CLOSE cannot override a Wait draining barrier that has not yet been confirmed.
    callback.reset();owner.prune_biometrics_locked();assert(!lifetime.expired());
    callback=owner.biometric_.at(71)->shared_from_this();callback->callbacks_drained=true;
    owner.prune_biometrics_locked();assert(!lifetime.expired()); // 回调本身仍在借用。 / The callback itself is still being borrowed.
    callback.reset();
    std::promise<void> release;auto permit=release.get_future().share();
    std::atomic_bool entered{false},exited{false};
    owner.biometric_.at(71)->worker=std::thread([held=owner.biometric_.at(71),permit,&entered,&exited]{
      entered.store(true);permit.wait();exited.store(true);
    });
    const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(2);
    while(!entered.load()){assert(std::chrono::steady_clock::now()<deadline);std::this_thread::yield();}
    owner.prune_biometrics_locked();assert(!lifetime.expired()); // 不能join仍在等待OS排空的线程。 / Do not join a thread still awaiting OS draining.
    release.set_value();
    while(lifetime.use_count()!=1){assert(std::chrono::steady_clock::now()<deadline);std::this_thread::yield();}
    owner.prune_biometrics_locked();assert(lifetime.expired()&&exited.load());
    // 无会话接纳的失败可直接回收，不留下永久busy。 / Failures without session acceptance can be directly recovered, leaving no permanent busy.
    owner.biometric_.emplace(72,std::make_shared<UserAuth::Biometric>());
    owner.prune_biometrics_locked();assert(owner.biometric_.empty());
    return 0;
  }
};
}

#ifndef CITIZENSDK_WBF_STATE_ONLY
// 非UI凭据与真实Win32隐藏消息派发合同；合成凭据不冒充真实TPM验收。 / Non-UI credentials and real Win32 hidden message distribution contract; synthetic credentials do not pretend to be real TPM acceptance.
#include <windows.h>
#include <array>
#include <atomic>
#include <functional>
#include <thread>

#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif
namespace csw = citizen_sdk::windows;
namespace {
void pump_until(const std::function<bool()> &complete) {
  const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(10);
  while (!complete()) {
    assert(std::chrono::steady_clock::now() < deadline);
    MSG message{};
    while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
      assert(message.message != WM_QUIT);
      TranslateMessage(&message); DispatchMessageW(&message);
    }
    MsgWaitForMultipleObjects(0, nullptr, FALSE, 5, QS_ALLINPUT);
  }
}
HWND parent_window() {
  HWND parent = CreateWindowExW(0, L"STATIC", L"CitizenSDK contract owner",
      WS_OVERLAPPEDWINDOW, 0, 0, 700, 700, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
  assert(parent != nullptr);
  return parent;
}
}  // namespace

int main() {
  assert(csw::UserAuthTest::ownership()==0);
  const auto ui = std::this_thread::get_id();
  {
    csw::WindowRef inert(nullptr, ui, false);
    csw::UserAuth auth;
    assert(!auth.available());
    assert(auth.unlock_vault_password(71).code == CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED);
    std::thread worker([&] { assert(inert.retire() == CITIZENSDK_OK); });
    worker.join();
  }
  // 前台派发前已经登记取消，拒绝后不打开WBF会话、不产生系统提示。 / The front desk has registered for cancellation before distribution. After rejection, the WBF session will not be opened and the system prompt will not be generated.
  {
    csw::UserAuth foreground;
    std::promise<void> entered;auto started=entered.get_future();
    auto request=std::async(std::launch::async,[&]{
      return foreground.authorize_add_accounts(73,[&](const std::atomic_bool &cancelled){
        entered.set_value();
        const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(2);
        while(!cancelled.load()&&std::chrono::steady_clock::now()<deadline)std::this_thread::yield();
        return false;
      });
    });
    assert(started.wait_for(std::chrono::seconds(2))==std::future_status::ready);
    assert(!foreground.idle());assert(foreground.cancel(73)==CITIZENSDK_OK);
    assert(request.get()==CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED);assert(foreground.idle());
    assert(foreground.authorize_add_accounts(74,[](const std::atomic_bool &){return false;})==CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED);
    assert(foreground.idle());
  }
  HWND parent = parent_window();
  csw::WindowRef reference(parent, ui);
  assert(reference.on_ui_thread());
  {
    auto lease = reference.acquire();
    assert(lease.valid() && lease.get() == parent);
    assert(reference.set(nullptr) == CITIZENSDK_ERROR_BUSY);
    csw::WindowLease moved(std::move(lease));
    assert(!lease.valid() && moved.valid());
  }
  std::thread wrong_thread([&] {
    assert(reference.set(parent) == CITIZENSDK_ERROR_BUSY);
    assert(!reference.acquire().valid());
  });
  wrong_thread.join();
  // SDK认证不再依赖父窗口；窗口仍只验证下面的线程派发/销毁归属。 / SDK authentication no longer relies on the parent window; the window still only verifies the ownership of the following thread distribution/destruction.
  csw::UserAuth auth;
  struct Provider final {
    csw::UserAuth *auth;
    uint64_t operation{};
    uint32_t purpose{};
    unsigned references{}, cancellations{};
    bool busy{false};
    std::promise<void> requested;
  } provider{&auth};
  citizensdk_credential_provider_v1_t callbacks{
      sizeof(citizensdk_credential_provider_v1_t), CITIZENSDK_ABI_VERSION, &provider,
      +[](void *context, const citizensdk_credential_challenge_v1_t *request) {
        auto &provider = *static_cast<Provider *>(context);
        provider.operation = request->host_operation_id;
        provider.purpose = request->key_purpose;
        provider.requested.set_value();
      },
      +[](void *context, uint64_t id) {
        auto &provider = *static_cast<Provider *>(context);
        assert(id == provider.operation);
        ++provider.cancellations;
      },
      +[](void *context) { ++static_cast<Provider *>(context)->references; },
      +[](void *context) { --static_cast<Provider *>(context)->references; },
      +[](void *context) -> uint8_t { return static_cast<Provider *>(context)->busy ? 0 : 1; }};
  assert(auth.configure(&callbacks) == CITIZENSDK_OK && provider.references == 1);
  const auto receive = [&](bool create, uint64_t id) {
    provider.requested = std::promise<void>();
    auto requested = provider.requested.get_future();
    auto result = std::async(std::launch::async, [&auth, create, id] {
      return create ? auth.create_vault_password(id) : auth.unlock_vault_password(id);
    });
    assert(requested.wait_for(std::chrono::seconds(2)) == std::future_status::ready);
    assert(provider.operation == id && provider.purpose == (create ? 1U : 2U));
    return result;
  };
  auto unlock = receive(false, 71);
  assert(!auth.idle());
  assert(auth.cancel(72) == CITIZENSDK_ERROR_INVALID_STATE);
  assert(auth.cancel(71) == CITIZENSDK_OK);
  std::array<uint8_t, 12> synthetic{};
  synthetic.fill('a');
  assert(auth.respond(71, {synthetic.data(), synthetic.size()}) == CITIZENSDK_ERROR_INVALID_STATE);
  auto cancelled = unlock.get();
  assert(cancelled.code == CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED && cancelled.password.empty());
  assert(provider.cancellations == 1);

  auto create = receive(true, 72);
  assert(auth.respond(72, {synthetic.data(), synthetic.size()}) == CITIZENSDK_OK);
  auto created = create.get();
  assert(created.code == CITIZENSDK_OK && created.password.size() == synthetic.size());
  synthetic.fill(0);
  assert(created.password.data()[0] == 'a');
  created.password.clear();
  provider.busy = true;
  assert(!auth.idle()); // 原生等待已返回，提供者资源未排空时仍不能释放context。 / Even after the native wait returns, retain context until provider resources have drained.
  assert(auth.configure(nullptr) == CITIZENSDK_ERROR_BUSY);
  provider.busy = false;
  assert(auth.configure(nullptr) == CITIZENSDK_OK && provider.references == 0);
  assert(DestroyWindow(parent));
  parent = nullptr;
  assert(!reference.acquire().valid());
  // 只有显式 set(nullptr) 才允许重新开启 rootless，而不是把销毁的 owner 偷换为空。 / Only explicit set(nullptr) allows rootless to be turned on again, instead of emptying the destroyed owner.
  assert(reference.set(nullptr) == CITIZENSDK_OK);
  {
    auto rootless = reference.acquire();
    assert(rootless.valid() && rootless.get() == nullptr);
    std::atomic<bool> invoked{false};
    std::thread worker([&] { assert(rootless.invoke([&] { invoked.store(true); })); });
    worker.join();
    assert(!invoked.load());
    pump_until([&] { return invoked.load(); });
  }
  citizensdk_error_code_t first_retire{};
  std::thread retire([&] { first_retire = reference.retire(); });
  retire.join();
  assert(first_retire == CITIZENSDK_ERROR_BUSY);
  assert(!reference.available());
  assert(reference.retire() == CITIZENSDK_OK);
  assert(reference.retire() == CITIZENSDK_OK);
  assert(!reference.invoke([] {}));
  return 0;
}

#endif // CITIZENSDK_WBF_STATE_ONLY
#endif

#if CITIZENSDK_CHECK == 7 // wallet
// 验证Core钱包输入、敏感缓冲清零及非界面资源所有权。 / Verify Core wallet input, sensitive buffer zeroing and non-interface resource ownership.

#include <array>
#include <cassert>
#include <cstring>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#ifdef NDEBUG
#error "CitizenSDK contract assertions must remain enabled"
#endif

namespace {
citizensdk_bytes_view_t view(const std::string &value) {
  return {reinterpret_cast<const uint8_t *>(value.data()), value.size()};
}
citizensdk_wallet_input_validation_v1_t validation(uint32_t kind, const std::string &input, uint32_t count = 0) {
  citizensdk_wallet_input_validation_v1_t result{};
  result.struct_size = sizeof(result); result.abi_version = CITIZENSDK_ABI_VERSION;
  assert(citizensdk_validate_wallet_input(kind, view(input), count, &result) == CITIZENSDK_OK);
  return result;
}
}

int main() {
  citizensdk_request_id_t citizenpay_request = 0;
  assert(citizensdk_citizenpay(0, view("{}"), &citizenpay_request) != CITIZENSDK_OK);
  assert(citizenpay_request == 0);

  const auto empty = validation(1, "");
  assert(empty.reason == 0 && empty.position == UINT32_MAX);
  assert(validation(1, "public-test").reason == 0);
  assert(validation(1, "short").reason == 7);
  assert(validation(1, "public test").reason == 5);
  assert(validation(1, std::string(1025, 'x')).reason == 1);
  // 全零合成熵对应的公开BIP39向量，不读取真实钱包。 / The public BIP39 vector corresponding to all zero synthetic entropy does not read the real wallet.
  for (const auto &entry : std::vector<std::pair<uint32_t, std::string>>{{12, "about"}, {18, "agent"}, {24, "art"}}) {
    std::string sentence;
    for (uint32_t i = 1; i < entry.first; ++i) sentence += "abandon ";
    sentence += entry.second;
    const auto valid = validation(2, sentence, entry.first);
    assert(valid.reason == 0 && valid.position == UINT32_MAX);
    assert(validation(2, "notawalletword" + sentence.substr(7), entry.first).reason == 3);
    sentence.replace(sentence.rfind(' ') + 1, std::string::npos, "abandon");
    assert(validation(2, sentence, entry.first).reason == 4);
  }
  auto rejected = validation(1, "");
  rejected.reason = 77; rejected.position = 88;
  for (const uint32_t count : {0U, 15U, 21U, 25U}) {
    assert(citizensdk_validate_wallet_input(2, {nullptr, 0}, count, &rejected) == CITIZENSDK_ERROR_INVALID_ARGUMENT);
    assert(rejected.reason == 77 && rejected.position == 88);
  }
  rejected.struct_size = 0;
  assert(citizensdk_validate_wallet_input(1, {nullptr, 0}, 0, &rejected) == CITIZENSDK_ERROR_INVALID_ARGUMENT);
  assert(rejected.reason == 77 && rejected.position == 88);
  assert(citizensdk_validate_wallet_input(1, {nullptr, 0}, 0, nullptr) == CITIZENSDK_ERROR_INVALID_ARGUMENT);

  uint64_t required = 0;
  const std::string prefix = "aban";
  assert(citizensdk_wallet_word_suggestions(view(prefix), nullptr, 0, &required) == CITIZENSDK_OK);
  assert(required == 7);
  std::array<uint8_t, 7> candidate{};
  assert(citizensdk_wallet_word_suggestions(view(prefix), candidate.data(), candidate.size(), &required) == CITIZENSDK_OK);
  assert(std::string(reinterpret_cast<const char *>(candidate.data()), candidate.size()) == "abandon");
  candidate.fill(0xa5);
  assert(citizensdk_wallet_word_suggestions(view(prefix), candidate.data(), 6, &required) == CITIZENSDK_ERROR_INVALID_ARGUMENT);
  for (auto byte : candidate) assert(byte == 0xa5);

  std::array<uint8_t, 32> synthetic{}; synthetic.fill(7);
  citizen_sdk::SensitiveBytes owned(synthetic.data(), synthetic.size());
  synthetic.fill(0);
  assert(owned.size() == 32 && owned.data()[0] == 7);
  auto moved = std::move(owned);
  assert(owned.empty() && moved.size() == 32);
  moved.clear(); assert(moved.empty());
  bool null_rejected = false;
  try { citizen_sdk::SensitiveBytes invalid(nullptr, 32); }
  catch (const std::invalid_argument &) { null_rejected = true; }
  assert(null_rejected);
  synthetic.fill(9);
  citizen_sdk::secure_zero(synthetic.data(), synthetic.size());
  for (auto byte : synthetic) assert(byte == 0);

  return 0;
}
#endif

#if CITIZENSDK_CHECK == 8 // input
// Validate the native input bound before copying a requested byte range.
#include <cassert>
#include <cstdio>
#include <exception>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <set>
#include <string>


#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif

int main() {
  try {
  using citizen_sdk::HostError;
  using citizen_sdk::copy_view;

  bool null_rejected = false;
  try {
    (void)copy_view({nullptr, 1}, 8, "null fixture");
  } catch (const HostError &error) {
    null_rejected = error.code() == CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  assert(null_rejected);

  const uint8_t fixture[] = {1, 2, 3};
  assert((copy_view({fixture, 3}, 3, "fixture") ==
          citizen_sdk::Bytes{1, 2, 3}));
  bool oversized_rejected = false;
  try {
    (void)copy_view({fixture, 3}, 2, "oversized fixture");
  } catch (const HostError &error) {
    oversized_rejected = error.code() == CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  assert(oversized_rejected);

  return 0;
  } catch (const std::exception &error) {
    std::fprintf(stderr, "CitizenSDK Windows input contract exception: %s\n",
                 error.what());
    return 1;
  }
}
#endif

#if CITIZENSDK_CHECK == 9 // qr-image
// 验证真实二维码识别、旋转、行跨度、多码和损坏输入。 / Verify the real QR code recognition, rotation, line span, multi-code and damaged input.


#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstdint>
#include <string>
#include <vector>

// Release 同样执行检查，不能使用被 NDEBUG 删除的 assert 表达式。 / Release also performs checks, and the assert expression deleted by NDEBUG cannot be used.
#define CHECK(condition) do { if (!(condition)) { \
  std::fprintf(stderr, "QR image contract failed at line %d\n", __LINE__); \
  std::exit(EXIT_FAILURE); } } while (false)

static void check_status(citizensdk_qr_image_status_t actual,
                         citizensdk_qr_image_status_t expected) {
  if (actual != expected) {
    std::fprintf(stderr, "QR image status %d, expected %d\n", actual, expected);
    std::exit(EXIT_FAILURE);
  }
}

void expect_text(const std::vector<uint8_t>& image, uint32_t width,
                        uint32_t height, uint32_t stride, const std::string& text) {
  size_t size = 0;
  const auto status = citizensdk_qr_image_decode_luminance(image.data(), image.size(), width,
      height, stride, nullptr, 0, &size);
  if (status != CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL)
    std::fprintf(stderr, "QR fixture width=%u height=%u stride=%u bytes=%zu\n",
        width, height, stride, text.size());
  check_status(status, CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
  std::vector<uint8_t> decoded(size);
  CHECK(citizensdk_qr_image_decode_luminance(image.data(), image.size(), width,
      height, stride, decoded.data(), decoded.size(), &size) == CITIZENSDK_QR_IMAGE_OK);
  CHECK(std::string(decoded.begin(), decoded.end()) == text);
}


// 识别、旋转、跨度、多码和损坏输入保留原断言。 / Identification, rotation, span, multi-code and damaged input retain the original assertions.
void decode_contract(const std::vector<uint8_t>& image, uint32_t width,
                     uint32_t height, const std::string& text) {
  size_t decoded_size = 0;
  check_status(citizensdk_qr_image_decode_luminance(
             image.data(), image.size(), width, height, width, nullptr, 0,
             &decoded_size), CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
  std::vector<uint8_t> decoded(decoded_size);
  CHECK(citizensdk_qr_image_decode_luminance(
             image.data(), image.size(), width, height, width, decoded.data(),
             decoded.size(), &decoded_size) == CITIZENSDK_QR_IMAGE_OK);
  CHECK(std::string(decoded.begin(), decoded.end()) == text);
  const char* version = citizensdk_qr_image_zxing_version();
  CHECK(version != nullptr && std::string(version) == "3.1.1");

  auto rotated = image;
  CHECK(width == height);
  for (int orientation = 0; orientation < 3; ++orientation) {
    auto source = rotated;
    for (uint32_t y = 0; y < height; ++y)
      for (uint32_t x = 0; x < width; ++x)
        rotated[static_cast<size_t>(x) * width + height - y - 1] =
            source[static_cast<size_t>(y) * width + x];
    expect_text(rotated, width, height, width, text);
  }
  auto inverted = image;
  for (auto& value : inverted) value = static_cast<uint8_t>(255U - value);
  expect_text(inverted, width, height, width, text);

  // 相机行填充以及最后一行不含 padding 的视图必须正确读取。 / The camera row filling and the view without padding in the last row must be read correctly.
  const uint32_t stride = width + 17;
  std::vector<uint8_t> padded(static_cast<size_t>(height - 1) * stride + width, 0x39);
  for (uint32_t y = 0; y < height; ++y)
    std::copy_n(image.data() + static_cast<size_t>(y) * width, width,
        padded.data() + static_cast<size_t>(y) * stride);
  expect_text(padded, width, height, stride, text);
  padded.pop_back();
  CHECK(citizensdk_qr_image_decode_luminance(padded.data(), padded.size(), width,
      height, stride, nullptr, 0, &decoded_size) == CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT);
  CHECK(decoded_size == 0);

  auto blurred = image;
  for (uint32_t y = 1; y + 1 < height; ++y) {
    for (uint32_t x = 1; x + 1 < width; ++x) {
      unsigned total = 0;
      for (uint32_t dy = y - 1; dy <= y + 1; ++dy)
        for (uint32_t dx = x - 1; dx <= x + 1; ++dx)
          total += image[static_cast<size_t>(dy) * width + dx];
      blurred[static_cast<size_t>(y) * width + x] = static_cast<uint8_t>(total / 9U);
    }
  }
  expect_text(blurred, width, height, width, text);
  std::vector<uint8_t> blank(64 * 64, 255);
  CHECK(citizensdk_qr_image_decode_luminance(blank.data(), blank.size(), 64, 64,
      64, nullptr, 0, &decoded_size) == CITIZENSDK_QR_IMAGE_NO_CODE);
  const uint32_t two_width = width * 2 + 32;
  std::vector<uint8_t> two(static_cast<size_t>(two_width) * height, 255);
  for (uint32_t y = 0; y < height; ++y) {
    auto* row = two.data() + static_cast<size_t>(y) * two_width;
    const auto* source = image.data() + static_cast<size_t>(y) * width;
    std::copy_n(source, width, row);
    std::copy_n(source, width, row + width + 32);
  }
  CHECK(citizensdk_qr_image_decode_luminance(two.data(), two.size(), two_width,
      height, two_width, nullptr, 0, &decoded_size) == CITIZENSDK_QR_IMAGE_MULTIPLE_CODES);
  // 同一个识别实现可以投影多码；精确单码入口仍拒绝歧义，不静默改变旧C调用语义。 / Multiple codes can be projected in the same recognition implementation; the precise single code entrance still rejects ambiguity and does not silently change the old C call semantics.
  CHECK(citizensdk_qr_image_decode_luminance_all(two.data(), two.size(), two_width,
      height, two_width, nullptr, 0, &decoded_size) == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
  CHECK(decoded_size == 4 + 2 * (4 + text.size()));
  std::vector<uint8_t> packed(decoded_size);
  CHECK(citizensdk_qr_image_decode_luminance_all(two.data(), two.size(), two_width,
      height, two_width, packed.data(), packed.size(), &decoded_size) == CITIZENSDK_QR_IMAGE_OK);
  size_t offset = 0;
  auto read_u32 = [&]() {
    CHECK(offset + 4 <= packed.size());
    uint32_t value = 0;
    for (unsigned index = 0; index < 4; ++index) value |= static_cast<uint32_t>(packed[offset++]) << (index * 8);
    return value;
  };
  CHECK(read_u32() == 2);
  for (unsigned index = 0; index < 2; ++index) {
    const auto size = read_u32();
    CHECK(size == text.size() && offset + size <= packed.size());
    CHECK(std::string(reinterpret_cast<const char *>(packed.data() + offset), size) == text);
    offset += size;
  }
  CHECK(offset == packed.size());
  std::vector<uint8_t> insufficient(3, 0xa5);
  CHECK(citizensdk_qr_image_decode_luminance_all(two.data(), two.size(), two_width,
      height, two_width, insufficient.data(), insufficient.size(), &decoded_size) == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
  CHECK(std::all_of(insufficient.begin(), insufficient.end(), [](uint8_t value) { return value == 0xa5; }));
  CHECK(citizensdk_qr_image_decode_luminance_all(blank.data(), blank.size(), 64, 64,
      64, nullptr, 0, &decoded_size) == CITIZENSDK_QR_IMAGE_NO_CODE);
  CHECK(decoded_size == 0);
  CHECK(citizensdk_qr_image_decode_luminance(image.data(), image.size(), 4097,
      1, 4097, nullptr, 0, &decoded_size) == CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT);
  CHECK(citizensdk_qr_image_decode_luminance(image.data(), image.size(), width,
      height, width, nullptr, 1, &decoded_size) == CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT);
  std::vector<uint8_t> short_output(text.size() - 1, 0x5a);
  CHECK(citizensdk_qr_image_decode_luminance(image.data(), image.size(), width,
      height, width, short_output.data(), short_output.size(), &decoded_size) ==
      CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
  CHECK(decoded_size == text.size() && std::all_of(short_output.begin(), short_output.end(),
      [](uint8_t value) { return value == 0x5a; }));
}

// 验证真实二维码编码容量及中文、转义字符的逐字节回读。 / Verify the real QR code encoding capacity and the byte-by-byte rereading of Chinese and escaped characters.


#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstdint>
#include <string>
#include <vector>
#include <utility>



void expect_text(const std::vector<uint8_t>&, uint32_t, uint32_t, uint32_t, const std::string&);
void decode_contract(const std::vector<uint8_t>&, uint32_t, uint32_t, const std::string&);

// 编码成功、边界及逐字节回读与原解码套件共用真实图像库。 / Encoding success, boundary and byte-by-byte backreading share the real image library with the original decoding suite.
int main() {
  const std::string text =
      R"({"p":"QR_V1","k":5,"b":{"n":"0x0000000000000000000000000000000000000000000000000000000000000000"}})";
  uint32_t width = 0;
  uint32_t height = 0;
  size_t pixels = 0;
  CHECK(citizensdk_qr_image_encode_text(
             reinterpret_cast<const uint8_t *>(text.data()), text.size(), 4,
             nullptr, 0, &width, &height, &pixels) ==
         CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
  CHECK(width > 0 && height > 0 && pixels == width * height);
  std::vector<uint8_t> image(pixels);
  CHECK(citizensdk_qr_image_encode_text(
             reinterpret_cast<const uint8_t *>(text.data()), text.size(), 4,
             image.data(), image.size(), &width, &height, &pixels) ==
         CITIZENSDK_QR_IMAGE_OK);

  decode_contract(image, width, height, text);
  const uint8_t invalid_utf8[] = {0xc0, 0xaf};
  CHECK(citizensdk_qr_image_encode_text(invalid_utf8, 2, 4, nullptr, 0,
      &width, &height, &pixels) == CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT);
  CHECK(width == 0 && height == 0 && pixels == 0);
  for (uint32_t scale : {0U, 17U})
    CHECK(citizensdk_qr_image_encode_text(reinterpret_cast<const uint8_t*>(text.data()),
        text.size(), scale, nullptr, 0, &width, &height, &pixels) ==
        CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT);
  const std::string oversized(2332, 'x');
  CHECK(citizensdk_qr_image_encode_text(reinterpret_cast<const uint8_t*>(oversized.data()),
      oversized.size(), 4, nullptr, 0, &width, &height, &pixels) ==
      CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT);
  // 中文与反斜杠不允许被 ECI 前缀、转义或字符集猜测改变。 / Chinese and backslashes are not allowed to be changed by ECI prefix, escape or character set guess.
  for (const std::string &value : {std::string(u8"公民二维码\\路径"), std::string("ascii"),
                                 std::string("embedded\0nul", 12)}) {
    CHECK(citizensdk_qr_image_encode_text(reinterpret_cast<const uint8_t*>(value.data()),
        value.size(), 4, nullptr, 0, &width, &height, &pixels) ==
        CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
    std::vector<uint8_t> encoded(pixels);
    CHECK(citizensdk_qr_image_encode_text(reinterpret_cast<const uint8_t*>(value.data()),
        value.size(), 4, encoded.data(), encoded.size(), &width, &height, &pixels) ==
        CITIZENSDK_QR_IMAGE_OK);
    expect_text(encoded, width, height, width, value);
  }
  if (std::getenv("CITIZENSDK_PERFORMANCE") != nullptr) {
    // 同一真实ZXing调用；分尺寸采样，旋转/多码边界仍由原解码套件验收。 / The same real ZXing call; size sampling, rotation/multi-code boundary is still accepted by the original decoding suite.
    for (uint32_t scale : {2U, 4U, 8U}) {
      std::vector<int64_t> encodes, decodes;
      for (unsigned round = 0; round < 20; ++round) {
        CHECK(citizensdk_qr_image_encode_text(reinterpret_cast<const uint8_t*>(text.data()), text.size(), scale, nullptr, 0, &width, &height, &pixels) == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL);
        std::vector<uint8_t> encoded(pixels);
        auto begin = std::chrono::steady_clock::now();
        CHECK(citizensdk_qr_image_encode_text(reinterpret_cast<const uint8_t*>(text.data()), text.size(), scale, encoded.data(), encoded.size(), &width, &height, &pixels) == CITIZENSDK_QR_IMAGE_OK);
        encodes.push_back(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now() - begin).count());
        begin = std::chrono::steady_clock::now();
        expect_text(encoded, width, height, width, text);
        decodes.push_back(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now() - begin).count());
      }
      for (auto entry : {std::make_pair("encode", encodes), std::make_pair("decode", decodes)}) {
        std::sort(entry.second.begin(), entry.second.end());
        std::printf("sdk-baseline zxing operation=%s scale=%u rounds=20 p50_ns=%lld p95_ns=%lld max_ns=%lld pixels=%zu\n", entry.first, scale,
          static_cast<long long>(entry.second[9]), static_cast<long long>(entry.second[18]), static_cast<long long>(entry.second[19]), pixels);
      }
    }
  }
  std::puts("CitizenSDK QR image contracts passed");
  return 0;
}
#endif
