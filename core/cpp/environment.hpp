// 定义桌面Core宿主配置和凭据挑战，传递实际资源与模块选择。 / Define desktop Core host configuration and credentials challenges, and pass on actual resources and module selection.

#ifndef ENVIRONMENT_HPP
#define ENVIRONMENT_HPP

#include "citizensdk_host.h"
#include <array>
#include <filesystem>
#include <functional>
#include <future>
#include <optional>
#include <string>
#include <vector>

namespace citizen_sdk {

// 只传递实际密钥操作事实；宿主拥有输入界面，必须响应cancelled并终结Future。 / Only pass the actual key operation fact; the host has an input interface, which must respond to canceled and end Future.
struct CredentialChallenge {
  uint64_t host_operation_id{};
  std::string key_purpose;
  std::shared_future<void> cancelled;
};

struct Config {
  std::filesystem::path storage_root;
  std::filesystem::path asset_root;
  std::string application_id;
  std::string country_code;
  std::vector<uint8_t> network_config;
  bool isolated_storage = false;
  void *parent = nullptr;
  // 唯一模块选择；平台只装配资源，不复制 Rust 的依赖规则。 / Unique module selection; the platform only assembles resources and does not copy the dependency rules of Rust.
  uint32_t modules = CITIZENSDK_MODULE_FULL;
  // nullopt表示取消；返回的字节由SDK在交付后清零，不接收布尔授权。 / nullopt indicates cancellation; the SDK zeros returned bytes after delivery, and boolean authorization is not accepted.
  std::function<std::future<std::optional<std::vector<uint8_t>>>(
      const CredentialChallenge &)>
      credentialProvider;
};

inline citizensdk_bytes_view_t bytes_view(const std::string &value) noexcept {
  return {reinterpret_cast<const uint8_t *>(value.data()),
          static_cast<uint64_t>(value.size())};
}

} // namespace citizen_sdk

#endif
