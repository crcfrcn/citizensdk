// 校验桌面绑定输入并定义可公开的宿主错误。 / Check the desktop binding input and define the host error that can be made public.

#ifndef INPUT_HPP
#define INPUT_HPP

#include "citizensdk.h"
#include <cstddef>
#include <cstdint>
#include <exception>
#include <new>
#include <regex>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace citizen_sdk {
class HostError final : public std::runtime_error {
public:
  HostError(citizensdk_error_code_t code, std::string message)
      : std::runtime_error(std::move(message)), code_(code) {}
  citizensdk_error_code_t code() const noexcept { return code_; }

private:
  citizensdk_error_code_t code_;
};

inline void require(bool value, citizensdk_error_code_t code,
                    const char *message) {
  if (!value)
    throw HostError(code, message);
}
using Bytes = std::vector<uint8_t>;

// 桌面捕获窗口独立持有公共UR会话；这里只适配字节接口，不实现分帧或恢复算法。 / The desktop capture window holds a public UR session independently; only the byte interface is adapted here, and the split-frame or recovery algorithm is not implemented.
class QrReceiver final {
  uint32_t handle_{};
public:
  QrReceiver() : handle_(citizensdk_qr_transport_open(2, nullptr, 0)) {
    require(handle_ != 0, CITIZENSDK_ERROR_UNAVAILABLE, "二维码接收会话创建失败");
  }
  QrReceiver(const QrReceiver &) = delete;
  QrReceiver &operator=(const QrReceiver &) = delete;
  ~QrReceiver() { close(); }
  void close() noexcept {
    const auto handle = handle_; handle_ = 0;
    if (handle) citizensdk_qr_transport_close(handle);
  }
  Bytes receive(const uint8_t *bytes, size_t size) {
    require(handle_ != 0, CITIZENSDK_ERROR_CANCELLED, "二维码接收会话已关闭");
    require(bytes != nullptr && size > 0, CITIZENSDK_ERROR_INVALID_ARGUMENT, "二维码输入为空");
    if (size < 3 || (bytes[0] != 'u' && bytes[0] != 'U') ||
        (bytes[1] != 'r' && bytes[1] != 'R') || bytes[2] != ':') return Bytes(bytes, bytes + size);
    Bytes packet(2048);
    auto count = citizensdk_qr_transport_step(handle_, bytes, size, packet.data(), packet.size());
    if (count < -1 && count >= -(2 * 1024 * 1024 + 2048)) {
      packet.resize(static_cast<size_t>(-count));
      count = citizensdk_qr_transport_step(handle_, bytes, size, packet.data(), packet.size());
    }
    require(count >= 2 && static_cast<size_t>(count) <= packet.size(), CITIZENSDK_ERROR_INTEGRITY, "二维码接收输出无效");
    require(packet[0] != 255, CITIZENSDK_ERROR_DECODE, "二维码传输校验失败");
    if (packet[0] == 0) return {};
    require(packet[0] == 2, CITIZENSDK_ERROR_INTEGRITY, "二维码接收状态无效");
    Bytes result(packet.begin() + 2, packet.begin() + count);
    close(); handle_ = citizensdk_qr_transport_open(2, nullptr, 0);
    require(handle_ != 0, CITIZENSDK_ERROR_UNAVAILABLE, "二维码接收会话创建失败");
    return result;
  }
};
inline citizensdk_error_code_t map_exception() noexcept {
  try {
    throw;
  } catch (const HostError &e) {
    return e.code();
  } catch (const std::bad_alloc &) {
    return CITIZENSDK_ERROR_UNAVAILABLE;
  } catch (...) {
    return CITIZENSDK_ERROR_INTERNAL;
  }
}
inline Bytes copy_view(citizensdk_bytes_view_t value, uint64_t maximum,
                       const char *message) {
  require(value.len <= maximum && (value.len == 0 || value.data),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, message);
  if (value.len == 0)
    return {};
  return Bytes(value.data, value.data + static_cast<size_t>(value.len));
}
namespace input_limits {

inline constexpr uint64_t kMaximumAssetBytes = UINT64_C(128) * 1024 * 1024;
inline constexpr uint64_t kMaximumPathBytes = 4096;
inline constexpr std::size_t kMaximumUnlockPasswordBytes = 1024;
inline std::string validate_application_id(citizensdk_bytes_view_t value) {
  require(value.len <= 253 && (value.len == 0 || value.data != nullptr),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "application_id is too long");
  const std::string identifier(
      value.len == 0 ? "" : reinterpret_cast<const char *>(value.data),
      static_cast<size_t>(value.len));
  static const std::regex pattern(
      R"(^[a-z][a-z0-9]*(\.[a-z][a-z0-9]*(?:-[a-z0-9]+)*)+$)",
      std::regex::ECMAScript);
  require(identifier.size() >= 3 && std::regex_match(identifier, pattern),
          CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "application_id must be a lowercase reverse-DNS identifier");
  return identifier;
}

} // namespace input_limits
} // namespace citizen_sdk

#endif
