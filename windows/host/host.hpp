// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。

#ifndef WINDOWS_HOST_HPP
#define WINDOWS_HOST_HPP


// 声明Windows链信任资产的持有和安全读取接口。


#include <filesystem>
#include "../../core/cpp/input.hpp"

namespace citizen_sdk::windows {

struct Assets final {
  Bytes manifest;
  Bytes chain_spec;
  Bytes light_sync_state;

  static Assets load(const std::filesystem::path &root);
};

}  // namespace citizen_sdk::windows


// 声明Windows安全目录、句柄持有及有效身份辅助接口。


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

// 当前有效线程 SID（无 impersonation token 才回退进程）；仅供系统适配复用。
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

// 私有系统适配：不向公共 C/C++ API 暴露 HANDLE、SID 或文件系统路径操作。
class Directory final {
 public:
  explicit Directory(const std::filesystem::path &path, bool private_state = true);
  Directory(const Directory &) = delete;
  Directory &operator=(const Directory &) = delete;
  Directory(Directory &&) noexcept = default;
  Directory &operator=(Directory &&) noexcept = default;
  static Directory assets(const std::filesystem::path &path) { return Directory(path, false); }

  HANDLE handle() const noexcept { return handles_.back().get(); }
  // disposition 使用 NtCreateFile 官方值：FILE_OPEN=1、FILE_CREATE=2、FILE_OPEN_IF=3。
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

// 声明窗口状态租约、生命周期观察及始终排队的UI调用接口。


#include <functional>
#include <memory>
#include <thread>
#include "../../include/citizensdk_types.h"

namespace citizen_sdk::windows {

struct WindowState;
struct WindowParent;

// 租约保活 SDK 调度状态，不保活 HWND。valid() 将主动 rootless 与已销毁
// 的 owner 区分；invoke() 总是排队，即使 owner 消失仍可完成 UI 线程上的秘密清理。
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
  // worker 首次请求返回 BUSY；UI 确认注销 subclass 和 dispatcher 后返回 OK。
  // Host 必须在丢弃最后一个所有者前完成此握手，不能在后台销毁 HWND。
  citizensdk_error_code_t retire() noexcept;

 private:
  std::shared_ptr<WindowState> state_;
};

}  // namespace citizen_sdk::windows

#endif // WINDOWS_HOST_HPP
