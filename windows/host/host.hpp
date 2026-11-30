// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

#ifndef WINDOWS_HOST_HPP
#define WINDOWS_HOST_HPP


// 声明Windows链信任资产的持有和安全读取接口。 / Declare the holding and secure reading interface of Windows chain trust assets.


#include <filesystem>
#include "../../core/cpp/input.hpp"

namespace citizen_sdk::windows {

struct Assets final {
  Bytes network_config;

  static Assets load(const std::filesystem::path &root,const std::string &country);
};

}  // namespace citizen_sdk::windows


// 声明Windows安全目录、句柄持有及有效身份辅助接口。 / Declare the Windows security directory, handle holding and valid identity auxiliary interface.


#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <winternl.h>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace citizen_sdk::windows {

// 当前有效线程 SID（无 impersonation token 才回退进程）；仅供系统适配复用。 / The current valid thread SID (reverts the process without impersonation token); only for system adaptation and reuse.
Bytes current_user_sid();

class UniqueHandle final {
 public:
  explicit UniqueHandle(HANDLE value = INVALID_HANDLE_VALUE) noexcept : value_(value) {}
  UniqueHandle(const UniqueHandle &) = delete;
  UniqueHandle &operator=(const UniqueHandle &) = delete;
  UniqueHandle(UniqueHandle &&other) noexcept : value_(other.release()) {}
  UniqueHandle &operator=(UniqueHandle &&other) noexcept {
    if (this != &other) reset(other.release());
    return *this;
  }
  ~UniqueHandle() { reset(); }
  HANDLE get() const noexcept { return value_; }
  explicit operator bool() const noexcept {
    return value_ != nullptr && value_ != INVALID_HANDLE_VALUE;
  }
  HANDLE release() noexcept { return std::exchange(value_, INVALID_HANDLE_VALUE); }
  void reset(HANDLE value = INVALID_HANDLE_VALUE) noexcept {
    if (*this) (void)::CloseHandle(value_);
    value_ = value;
  }

 private:
  HANDLE value_;
};

// 私有系统适配：不向公共 C/C++ API 暴露 HANDLE、SID 或文件系统路径操作。 / Private system adaptation: Do not expose HANDLE, SID or file system path operations to the public C/C++ API.
class Directory final {
 public:
  explicit Directory(const std::filesystem::path &path, bool private_state = true);
  Directory(const Directory &) = delete;
  Directory &operator=(const Directory &) = delete;
  Directory(Directory &&) noexcept = default;
  Directory &operator=(Directory &&) noexcept = default;
  static Directory assets(const std::filesystem::path &path) { return Directory(path, false); }

  HANDLE handle() const noexcept { return handles_.back().get(); }
  // disposition 使用 NtCreateFile 官方值：FILE_OPEN=1、FILE_CREATE=2、FILE_OPEN_IF=3。 / Disposition uses the official value of NtCreateFile: FILE_OPEN=1, FILE_CREATE=2, FILE_OPEN_IF=3.
  UniqueHandle open(const std::wstring &name, DWORD access = GENERIC_READ,
                    ULONG disposition = 1) const;
  std::optional<UniqueHandle> find(const std::wstring &name,
                                 DWORD access = GENERIC_READ) const;
  Bytes read(const std::string &name, std::size_t maximum) const;
  void remove(const std::wstring &name) const;
  void verify() const;
  void verify_file(HANDLE file) const;
  static FILE_ID_INFO identity(HANDLE file);
  static bool same_identity(const FILE_ID_INFO &left, const FILE_ID_INFO &right) noexcept;
  static std::wstring utf16(const std::string &value);

 private:
  UniqueHandle open_relative(const std::wstring &name, DWORD access,
                             ULONG disposition, bool missing_allowed) const;
  void verify_security(HANDLE file) const;
  std::vector<UniqueHandle> handles_;
  Bytes user_sid_;
  bool private_state_;
};

}  // namespace citizen_sdk::windows

// 声明窗口状态租约、生命周期观察及始终排队的UI调用接口。 / Declaring window status lease, lifecycle observation and always queuing UI call interface.


#include <functional>
#include <memory>
#include <thread>
#include "../../include/citizensdk_types.h"

namespace citizen_sdk::windows {

struct WindowState;
struct WindowParent;

// 租约保活 SDK 调度状态，不保活 HWND。valid() 将主动 rootless 与已销毁 / The lease is guaranteed to live SDK scheduling status, not guaranteed to live HWND. Valid() will actively rootless and destroyed
// 的 owner 区分；invoke() 总是排队，即使 owner 消失仍可完成 UI 线程上的秘密清理。 / The owner distinction; invoke() is always queued up, and even if the owner disappears, it can still complete the secret cleaning on the UI thread.
class WindowLease final {
 public:
  WindowLease() = default;
  WindowLease(const WindowLease &) = delete;
  WindowLease &operator=(const WindowLease &) = delete;
  WindowLease(WindowLease &&other) noexcept;
  WindowLease &operator=(WindowLease &&other) noexcept;
  ~WindowLease();
  void *get() const noexcept;
  bool valid() const noexcept;
  bool on_ui_thread() const noexcept;
  bool invoke(std::function<void()> action) const noexcept;

 private:
  friend class WindowRef;
  WindowLease(std::shared_ptr<WindowState>, std::shared_ptr<WindowParent>);
  void clear() noexcept;
  std::shared_ptr<WindowState> state_;
  std::shared_ptr<WindowParent> parent_;
};

class WindowRef final {
 public:
  WindowRef(void *hwnd, std::thread::id ui_thread, bool enabled = true);
  WindowRef(const WindowRef &) = delete;
  WindowRef &operator=(const WindowRef &) = delete;
  ~WindowRef();
  citizensdk_error_code_t set(void *hwnd) noexcept;
  WindowLease acquire() const noexcept;
  bool on_ui_thread() const noexcept;
  bool available() const noexcept;
  bool invoke(std::function<void()> action) const noexcept;
  // worker 首次请求返回 BUSY；UI 确认注销 subclass 和 dispatcher 后返回 OK。 / Worker returns BUSY for the first request; UI returns OK after confirming the logout of subclass and dispatcher.
  // Host 必须在丢弃最后一个所有者前完成此握手，不能在后台销毁 HWND。 / Host must complete this handshake before discarding the last owner, and cannot destroy HWND in the background.
  citizensdk_error_code_t retire() noexcept;

 private:
  std::shared_ptr<WindowState> state_;
};

}  // namespace citizen_sdk::windows

#endif // WINDOWS_HOST_HPP
