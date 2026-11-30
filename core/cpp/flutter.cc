// 实现Linux和Windows共用的Flutter会话、资源调用及事件接线。 / Realize Flutter sessions, resource calls and event wiring shared by Linux and Windows.

#include "flutter.hpp"

#if defined(_WIN32) // 系统差异 / System differences
#include <bcrypt.h>
#include <windows.h>
#else // 系统差异 / System differences
#include <sys/random.h>
#endif // 系统差异 / System differences
#include <array>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cctype>
#include <future>
#include <fstream>
#include <iterator>
#if defined(_WIN32) // 系统差异 / System differences
#else               // 系统差异 / System differences
#include <cerrno>
#endif // 系统差异 / System differences
#include "citizensdk_qr.h"
#include "request.hpp"
#include <exception>
#include <limits>
#include <map>
#include <mutex>
#include <optional>
#include <thread>
#include <utility>
#include <vector>

namespace citizen_sdk::flutter {
#if defined(_WIN32) // 系统差异 / System differences

bool allow_close_without_core(bool close_attempted,
                              citizensdk_lifecycle_t checkpoint_state,
                              citizensdk_error_code_t host_status,
                              citizensdk_handle_t core) {
  if (host_status == CITIZENSDK_OK) {
    if (core == 0)
      throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                            "CitizenSDK Host returned an empty Core handle");
    return false;
  }
  if (host_status == CITIZENSDK_ERROR_NOT_READY && core == 0 &&
      close_attempted &&
      (checkpoint_state == CITIZENSDK_LIFECYCLE_CREATED ||
       checkpoint_state == CITIZENSDK_LIFECYCLE_START_FAILED ||
       checkpoint_state == CITIZENSDK_LIFECYCLE_STOPPED))
    return true;
  throw ContractFailure(host_status,
                        "CitizenSDK Host Core ownership is unavailable");
}

#else  // 系统差异 / System differences
#endif // 系统差异 / System differences
namespace {

citizensdk_bytes_view_t view(const std::vector<uint8_t> &bytes) noexcept {
  return {bytes.empty() ? nullptr : bytes.data(),
          static_cast<uint64_t>(bytes.size())};
}

template <typename Call>
std::vector<uint8_t> qr_core_output(Call call, uint64_t maximum = 65536) {
  uint64_t required = 0;
  auto code = call(nullptr, 0, &required);
  if (code != CITIZENSDK_OK)
    throw ContractFailure(code, "CitizenSDK QR output query failed");
  if (required == 0 || required > maximum)
    throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                          "CitizenSDK QR output length is invalid");
  std::vector<uint8_t> output(static_cast<std::size_t>(required));
  code = call(output.data(), required, &required);
  if (code != CITIZENSDK_OK)
    throw ContractFailure(code, "CitizenSDK QR output copy failed");
  if (required != output.size())
    throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                          "CitizenSDK QR output length changed");
  return output;
}

// 只检查真实Core结果的ABI/类型/错误阶段，不从展示文本推断成功。 / Only check the ABI/type/error stage of the real Core results, and do not infer success from the display text.
void require_result(citizensdk_result_handle_t result,
                    citizensdk_result_kind_t kind) {
  citizensdk_result_info_t info{};
  info.struct_size = sizeof(info);
  info.abi_version = CITIZENSDK_ABI_VERSION;
  const auto code = citizensdk_result_get_info(result, &info);
  if (code != CITIZENSDK_OK)
    throw ContractFailure(code, "Core result inspection failed");
  if (info.struct_size != sizeof(info) ||
      info.abi_version != CITIZENSDK_ABI_VERSION)
    throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                          "Core result ABI is invalid");
  if (info.error_code != CITIZENSDK_OK) {
    citizensdk_failure_stage_t stage{};
    const auto stage_code = citizensdk_result_get_failure_stage(result, &stage);
    if (stage_code != CITIZENSDK_OK)
      throw ContractFailure(stage_code, "Core result stage query failed");
    throw ContractFailure(info.error_code, "Core operation failed", stage);
  }
  if (info.kind != kind)
    throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                          "Core result kind is invalid");
}

std::string random_session_id();

// 此适配器不包含链/钱包算法。 每一种被接受的方法都去 直接到原生C/C++绑定使用的相同已安装的主机/核心。
// This adapter contains no chain/wallet algorithm. Every accepted method goes
// directly to the same installed Host/Core used by the native C/C++ binding.
class Resources final : public std::enable_shared_from_this<Resources> {
public:
  using Completion =
      std::function<void(citizensdk_request_id_t, std::function<Value()>)>;
  using ResourceObserver = std::function<void(std::string, Value)>;
  Resources(const Config &config, Scheduler queue, TextureFactory textures)
      : schedule_(std::move(queue)), textures_(std::move(textures)) {
    const auto storage = config.storage_root.u8string();
    citizensdk_host_config_v1_t options{};
    options.struct_size = sizeof(options);
    options.abi_version = CITIZENSDK_HOST_ABI_VERSION;
    options.storage_root_utf8 = bytes_view(storage);
    options.country_code = bytes_view(config.country_code);
    options.network_config = view(config.network_config);
    options.isolated_storage = config.isolated_storage ? 1 : 0;
    options.application_id_utf8 = bytes_view(config.application_id);
    options.parent = config.parent;
    throw_if_error(citizensdk_host_create(&options, config.modules, &host_),
                   "Host资源创建失败");
    try {
      detail::install_credential_provider(host_, config);
      throw_if_error(citizensdk_host_create_sdk(host_, &core_), "Core创建失败");
    } catch (...) {
      retire();
      throw;
    }
  }
  ~Resources() { retire(); }
  citizensdk_handle_t ffi_handle() { return core_; }
  citizensdk_error_code_t accept_request_sequence(uint64_t sequence) {
    if (!host_)
      return CITIZENSDK_ERROR_INVALID_STATE;
    const auto core = core_;
    if (core == 0 && close_attempted_)
      return CITIZENSDK_OK;
    return citizensdk_accept_request_sequence(core, sequence);
  }
  void require_open() {
    if (!host_ || core_ == 0)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE, "Host closed");
  }
  void observe_resources(ResourceObserver observer) {
    std::lock_guard<std::mutex> guard(private_keys_->lock);
    private_keys_->observer = std::move(observer);
  }
  void private_key(const DecodedRequest &r,
                   PrivateKeyResource::Completion completion) {
    if (!host_ || core_ == 0)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE,
                            "CitizenSDK Host is closed");
    const auto registry = private_keys_;
    if (r.method == Method::open_private_key) {
      const auto id = random_session_id();
      const std::weak_ptr<PrivateKeys> weak = registry;
      auto resource = std::make_shared<PrivateKeyResource>(
          core_, id, std::move(completion), [weak, id](bool granted) {
            ResourceObserver observer;
            if (const auto owner = weak.lock()) {
              {
                std::lock_guard<std::mutex> guard(owner->lock);
                observer = owner->observer;
                if (!granted)
                  owner->values.erase(id);
              }
              if (observer)
                observer(granted ? "privateKeyClosed" : "",
                         granted ? Value::list({Value::string(id)})
                                 : Value::list({}));
            }
          });
      {
        std::lock_guard<std::mutex> guard(registry->lock);
        if (!registry->values.emplace(id, resource).second)
          throw ContractFailure(CITIZENSDK_ERROR_CONFLICT,
                                "Private key identity collision");
      }
      citizensdk_request_id_t request = 0;
      citizensdk_error_code_t code;
      try {
        code = detail::submit_request(
            host_,
            [resource, account = r.account_id](citizensdk_handle_t core,
                                               citizensdk_request_id_t *out) {
              const auto receiver = resource->receiver();
              uint64_t secret = 0;
              const auto status = citizensdk_private_key_open(
                  core, &account, &receiver, &secret, out);
              if (status == CITIZENSDK_OK)
                resource->bind(secret);
              return status;
            },
            [resource](citizensdk_request_id_t,
                       citizensdk_result_handle_t result) {
              detail::EventResultScope owned(result);
              citizensdk_error_code_t status = CITIZENSDK_OK;
              try {
                require_result(result, CITIZENSDK_RESULT_EMPTY);
              }
              catch (const ContractFailure &error) {
                status = error.code;
              } catch (...) {
                status = CITIZENSDK_ERROR_INTERNAL;
              }
              resource->terminal(status);
            },
            [resource](citizensdk_handle_t) { resource->request_close(); },
            &request);
      } catch (...) {
        resource->terminal(CITIZENSDK_ERROR_INTERNAL);
        return;
      }
      if (code != CITIZENSDK_OK)
        resource->terminal(code);
      return;
    }
    std::shared_ptr<PrivateKeyResource> resource;
    {
      std::lock_guard<std::mutex> guard(registry->lock);
      const auto found = registry->values.find(r.resource_id);
      if (found == registry->values.end())
        throw ContractFailure(
            CITIZENSDK_ERROR_NOT_FOUND,
            "Private key resource is not owned by this session");
      resource = found->second;
    }
    if (r.method == Method::reveal_private_key) {
      resource->reveal(std::move(completion));
      return;
    }
    if (r.method != Method::close_private_key)
      throw ContractFailure(CITIZENSDK_ERROR_UNSUPPORTED,
                            "Unsupported private key control");
    const auto id = r.resource_id;
    const std::weak_ptr<PrivateKeys> weak = registry;
    resource->close([weak, resource, id, completion = std::move(completion)](
                        std::function<Value()> project) {
      completion([weak, resource, id, project = std::move(project)] {
        auto value = project();
        if (!resource->is_closed())
          throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                                "Private key close has no real terminal");
        if (const auto owner = weak.lock()) {
          std::lock_guard<std::mutex> guard(owner->lock);
          const auto found = owner->values.find(id);
          if (found != owner->values.end() && found->second == resource)
            owner->values.erase(found);
        }
        return value;
      });
    });
  }
  void close_private_keys() {
    std::vector<std::shared_ptr<PrivateKeyResource>> resources;
    {
      std::lock_guard<std::mutex> guard(private_keys_->lock);
      for (const auto &entry : private_keys_->values)
        resources.push_back(entry.second);
    }
    std::exception_ptr first;
    for (const auto &resource : resources) {
      try {
        resource->request_close();
      } catch (...) {
        if (!first)
          first = std::current_exception();
      }
    }
    if (first)
      std::rethrow_exception(first);
  }
  bool private_keys_closed() {
    std::lock_guard<std::mutex> guard(private_keys_->lock);
    for (const auto &entry : private_keys_->values)
      if (!entry.second->is_closed())
        return false;
    return true;
  }
  void capture(const DecodedRequest &r,
               PrivateKeyResource::Completion completion) {
    if (r.method == Method::qr_decode_image) {
      if (image_jobs_ >= 4)
        throw ContractFailure(CITIZENSDK_ERROR_QUEUE_FULL,
                              "图片解码任务已达上限");
      ++image_jobs_;
      const auto self = shared_from_this();
      try {
        std::thread worker([self, bytes = r.payload, purpose = r.qr_purpose,
                            completion = std::move(completion)]() mutable {
          std::optional<Value> result;
          std::exception_ptr failure;
          try {
            const auto packet = qr_core_output(
                [&](uint8_t *buffer, uint64_t capacity, uint64_t *required) {
                  return citizensdk_host_decode_qr_image(
                      self->host_, view(bytes), purpose, buffer, capacity,
                      required);
                },
                4U * 1024U * 1024U + 260);
            std::size_t offset = 0;
            const auto read_u32 = [&]() {
              if (packet.size() - offset < 4)
                throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                                      "图片结果长度被截断");
              uint32_t value = 0;
              for (unsigned shift = 0; shift < 32; shift += 8)
                value |= static_cast<uint32_t>(packet[offset++]) << shift;
              return value;
            };
            const auto count = read_u32();
            if (count > 64)
              throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                                    "图片二维码数量超限");
            Value::List documents;
            for (uint32_t index = 0; index < count; ++index) {
              const auto length = read_u32();
              if (length == 0 || length > 65536 ||
                  packet.size() - offset < length)
                throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                                      "图片文档大小无效");
              documents.push_back(Value::string(std::string(
                  reinterpret_cast<const char *>(packet.data() + offset),
                  length)));
              offset += length;
            }
            if (offset != packet.size())
              throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                                    "图片结果有多余字节");
            result = Value::list({Value::list(std::move(documents))});
          } catch (...) {
            failure = std::current_exception();
          }
          // 有限worker拥有Host至两个同步投影返回；关闭仍由同一路由等待此终态。 / The limited worker has Host to return to two synchronous projections; the shutdown is still waiting for this terminal state by the same route.
          --self->image_jobs_;
          completion([result = std::move(result), failure]() mutable {
            if (failure)
              std::rethrow_exception(failure);
            return std::move(*result);
          });
        });
        worker.detach();
      } catch (...) {
        --image_jobs_;
        throw;
      }
      return;
    }
    if (r.method == Method::open_qr_capture) {
      if (!textures_)
        throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE,
                              "Flutter纹理注册器不可用");
      if (captures_.size() >= 4)
        throw ContractFailure(CITIZENSDK_ERROR_QUEUE_FULL, "采集资源已达上限");
      const auto id = random_session_id();
      const std::weak_ptr<Resources> weak = shared_from_this();
      auto resource = std::make_shared<CaptureResource>(
          host_, id, r.qr_purpose, schedule_, textures_,
          [weak](std::string type, Value value) {
            if (const auto owner = weak.lock())
              owner->resource_event(std::move(type), std::move(value));
          },
          [weak, id](bool granted) {
            if (const auto owner = weak.lock()) {
              owner->captures_.erase(id);
              owner->resource_event(granted ? "qrCaptureClosed" : "",
                                    granted ? Value::list({Value::string(id)})
                                            : Value::list({}));
            }
          });
      if (!captures_.emplace(id, resource).second)
        throw ContractFailure(CITIZENSDK_ERROR_CONFLICT, "采集资源编号冲突");
      try {
        resource->open(std::move(completion));
      } catch (...) {
        captures_.erase(id);
        throw;
      }
      return;
    }
    const auto found = captures_.find(r.resource_id);
    if (found == captures_.end())
      throw ContractFailure(CITIZENSDK_ERROR_NOT_FOUND, "采集资源不属于本实例");
    const auto resource = found->second;
    resource->control(r.method, r.torch, std::move(completion));
  }
  void close_captures() {
    std::vector<std::shared_ptr<CaptureResource>> resources;
    for (const auto &entry : captures_)
      resources.push_back(entry.second);
    std::exception_ptr failure;
    for (const auto &resource : resources) {
      try {
        resource->request_close();
      } catch (...) {
        if (!failure)
          failure = std::current_exception();
      }
    }
    if (failure)
      std::rethrow_exception(failure);
  }
  bool captures_closed() {
    return captures_.empty() && image_jobs_.load() == 0;
  }
  void resource_event(std::string type, Value value) {
    ResourceObserver observer;
    {
      std::lock_guard<std::mutex> guard(private_keys_->lock);
      observer = private_keys_->observer;
    }
    if (observer)
      observer(std::move(type), std::move(value));
  }
  void cancel_credential(uint64_t id) {
    const auto code = citizensdk_host_cancel_credential(host_, id);
    if (code != CITIZENSDK_OK && code != CITIZENSDK_ERROR_INVALID_STATE &&
        code != CITIZENSDK_ERROR_NOT_FOUND)
      throw ContractFailure(code, "CitizenSDK credential cancellation failed");
  }
  bool cancel(citizensdk_request_id_t request) {
#if defined(_WIN32) // 系统差异 / System differences
    require_open();
#else  // 系统差异 / System differences
#endif // 系统差异 / System differences
    const auto code = citizensdk_cancel_request(core_, request);
    if (code != CITIZENSDK_OK && code != CITIZENSDK_ERROR_NOT_FOUND &&
        code != CITIZENSDK_ERROR_INVALID_HANDLE)
      throw ContractFailure(code, "CitizenSDK request cancellation failed");
    return code == CITIZENSDK_OK;
  }
  citizensdk_lifecycle_t lifecycle_state() {
#if defined(_WIN32) // 系统差异 / System differences
    if (!host_)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE, "Host retired");
    citizensdk_handle_t core = 0;
    const auto status = citizensdk_host_sdk(host_, &core);
    if (allow_close_without_core(close_attempted_, checkpoint_state_, status,
                                 core))
      return checkpoint_state_;
#else  // 系统差异 / System differences
    if (!host_)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE, "Host retired");
    const auto core = core_;
    if (core == 0 && close_attempted_)
      return checkpoint_state_;
#endif // 系统差异 / System differences
    citizensdk_lifecycle_t state{};
    const auto code = citizensdk_get_lifecycle(core, &state);
    if (code)
      throw ContractFailure(code, "Core lifecycle failed");
    return state;
  }
  citizensdk_error_code_t stop(Completion completion,
                               citizensdk_request_id_t *out) {
    const auto self = shared_from_this();
    return detail::submit_request(
        host_, citizensdk_stop,
        [self, completion = std::move(completion)](uint64_t id,
                                                   uint64_t result) {
          auto owned = std::make_shared<detail::EventResultScope>(result);
          completion(id, [self, owned] {
            require_result(owned->value, CITIZENSDK_RESULT_EMPTY);
            return Value::list({lifecycle(self->lifecycle_state())});
          });
        },
        [](uint64_t) {}, out);
  }
  void close() {
    if (!close_attempted_) {
      checkpoint_state_ = lifecycle_state();
      if (checkpoint_state_ != CITIZENSDK_LIFECYCLE_CREATED &&
          checkpoint_state_ != CITIZENSDK_LIFECYCLE_STOPPED &&
          checkpoint_state_ != CITIZENSDK_LIFECYCLE_START_FAILED)
        throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE,
                              "Core requires stop");
      close_attempted_ = true;
    }
    const auto code = citizensdk_host_destroy(host_);
    if (code != CITIZENSDK_OK) {
      citizensdk_handle_t current{};
      const auto status = citizensdk_host_sdk(host_, &current);
      if (status == CITIZENSDK_OK)
        core_ = current;
      else if (status == CITIZENSDK_ERROR_NOT_READY)
        core_ = 0;
      throw_if_error(code, "Host关闭尚未完成");
    }
    host_ = 0;
    core_ = 0;
  }
  void retire() noexcept {
    if (host_) {
      const auto code = citizensdk_host_abandon(host_);
      if (code != CITIZENSDK_OK && code != CITIZENSDK_ERROR_INVALID_HANDLE)
        std::terminate();
      host_ = 0;
      core_ = 0;
    }
  }

private:
  struct PrivateKeys final {
    std::mutex lock;
    std::map<std::string, std::shared_ptr<PrivateKeyResource>> values;
    ResourceObserver observer;
  };
  std::shared_ptr<PrivateKeys> private_keys_{std::make_shared<PrivateKeys>()};
  citizensdk_host_handle_t host_{};
  citizensdk_handle_t core_{};
  Scheduler schedule_;
  TextureFactory textures_;
  std::map<std::string, std::shared_ptr<CaptureResource>> captures_;
  std::atomic<uint32_t> image_jobs_{0};
  bool close_attempted_{};
  citizensdk_lifecycle_t checkpoint_state_{CITIZENSDK_LIFECYCLE_CREATED};
};
std::string random_session_id() {
  std::array<uint8_t, 16> bytes{};
#if defined(_WIN32) // 系统差异 / System differences
  // Windows 系统 CSPRNG；session 只是公开路由标识，不是钱包/登录凭据。 / Windows system CSPRNG; session is just a public routing identification, not a wallet/login credentials.
  if (::BCryptGenRandom(nullptr, bytes.data(), static_cast<ULONG>(bytes.size()),
                        BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0)
    throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE,
                          "CitizenSDK session entropy is unavailable");
#else  // 系统差异 / System differences
  std::size_t done = 0;
  while (done < bytes.size()) {
    const auto count = getrandom(bytes.data() + done, bytes.size() - done, 0);
    if (count < 0 && errno == EINTR)
      continue;
    if (count <= 0)
      throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE,
                            "CitizenSDK session entropy is unavailable");
    done += static_cast<std::size_t>(count);
  }
#endif // 系统差异 / System differences
  static constexpr char hex[] = "0123456789abcdef";
  std::string value;
  value.reserve(32);
  for (const auto byte : bytes) {
    value.push_back(hex[static_cast<std::size_t>(byte >> 4)]);
    value.push_back(hex[static_cast<std::size_t>(byte & 15)]);
  }
  return value;
}
Reply failure(citizensdk_error_code_t code, const std::string &message,
              const DecodedRequest &request,
              citizensdk_failure_stage_t stage = 0) {
  const bool open = request.method == Method::open;
  return {false,
          error_details(code, message,
                        open ? std::optional<std::string>{} : request.session,
                        open ? std::optional<int64_t>{} : request.sequence,
                        method_name(request.method), stage),
          code, message};
}
Reply success(const DecodedRequest &request, Value payload) {
  return {true,
          response(request.session, request.sequence, std::move(payload)),
          CITIZENSDK_OK,
          {}};
}
} // namespace

PrivateKeyResource::PrivateKeyResource(citizensdk_handle_t core, std::string id,
                                       Completion opened, Closed closed)
    : PrivateKeyResource(
          core, std::move(id), std::move(opened), std::move(closed),
          {citizensdk_private_key_reveal, citizensdk_private_key_cancel,
           citizensdk_private_key_finish}) {}

PrivateKeyResource::PrivateKeyResource(citizensdk_handle_t core, std::string id,
                                       Completion opened, Closed closed,
                                       PrivateKeyControls controls)
    : core_(core), controls_(std::move(controls)), id_(std::move(id)),
      opened_(std::move(opened)), closed_(std::move(closed)) {
  if (!controls_.reveal || !controls_.cancel || !controls_.finish)
    throw ContractFailure(CITIZENSDK_ERROR_INVALID_ARGUMENT,
                          "Private key control table is incomplete");
}

citizensdk_private_key_receiver_v1_t PrivateKeyResource::receiver() noexcept {
  return {sizeof(citizensdk_private_key_receiver_v1_t),
          CITIZENSDK_ABI_VERSION,
          this,
          receive,
          settled,
          authorizing};
}

void PrivateKeyResource::bind(uint64_t secret) {
  bool revoked;
  {
    std::lock_guard<std::mutex> guard(lock_);
    if (secret == 0 || (secret_ != 0 && secret_ != secret))
      std::terminate();
    secret_ = secret;
    revoked = revoked_;
  }
  if (revoked) {
    try {
      request_close();
    } catch (...) { /* 保留所有权，Host关闭钩子继续请求。 / All rights reserved, Host closes the hook to continue the request. */
    }
  }
}

int32_t PrivateKeyResource::authorizing(void *raw, uint64_t secret,
                                        uint64_t operation) noexcept {
  auto *self = static_cast<PrivateKeyResource *>(raw);
  if (!self || secret == 0 || operation == 0)
    return CITIZENSDK_ERROR_INTEGRITY;
  try {
    std::lock_guard<std::mutex> guard(self->lock_);
    if (self->revoked_ || self->terminal_)
      return CITIZENSDK_ERROR_CANCELLED;
    if (!self->revealing_ || self->host_operation_ != 0 ||
        (self->secret_ != 0 && self->secret_ != secret))
      return CITIZENSDK_ERROR_INTEGRITY;
    self->secret_ = secret;
    self->host_operation_ = operation;
    // 此OK仅接纳准确授权关联；后续实际Vault仍须使用真实凭据完成解密，绝非认证成功。 / This OK only accepts accurate authorization associations; the subsequent actual Vault still needs to use real credentials to complete the decryption, which is by no means successful authentication.
    return CITIZENSDK_OK;
  } catch (...) {
    return CITIZENSDK_ERROR_INTERNAL;
  }
}

int32_t PrivateKeyResource::receive(void *raw, uint64_t secret,
                                    citizensdk_bytes_view_t bytes) noexcept {
  auto *self = static_cast<PrivateKeyResource *>(raw);
  if (!self || secret == 0 || !bytes.data || bytes.len != 32)
    return CITIZENSDK_ERROR_INTEGRITY;
  try {
    std::lock_guard<std::mutex> guard(self->lock_);
    if (self->revoked_ || self->terminal_)
      return CITIZENSDK_ERROR_CANCELLED;
    if (self->secret_ != secret || !self->revealing_ ||
        self->host_operation_ == 0 || self->received_)
      return CITIZENSDK_ERROR_INTEGRITY;
    self->bytes_.emplace(bytes.data, 32);
    self->received_ = true;
    return CITIZENSDK_OK;
  } catch (...) {
    return CITIZENSDK_ERROR_INTERNAL;
  }
}

void PrivateKeyResource::settled(void *raw, uint64_t secret,
                                 int32_t code) noexcept {
  if (!raw)
    std::terminate();
  try {
    static_cast<PrivateKeyResource *>(raw)->stage(secret, code);
  } catch (...) {
    std::terminate();
  } // 不能跨C边界抛出或丢弃仍由Core借用的context。 / The context that is still borrowed by Core cannot be thrown or discarded across the C boundary.
}

void PrivateKeyResource::deliver_failure(Completion completion,
                                         citizensdk_error_code_t code) {
  if (!completion)
    return;
  const auto self = shared_from_this();
  completion([self, code]() -> Value {
    // producer由平台线程领取；不在receiver借用回调内反调Core。 / Producer is collected by the platform thread; Core is not reversed in the receiver's callback.
    try {
      self->request_close();
    } catch (...) { /* 打开/查看交付原错误，关闭仍可重试。 / Opening/revealing delivers the original error; closure remains retryable. */
    }
    throw ContractFailure(code,
                          "Private key resource did not become available");
  });
}

void PrivateKeyResource::stage(uint64_t secret, citizensdk_error_code_t code) {
  Completion completion;
  bool opening = false;
  {
    std::lock_guard<std::mutex> guard(lock_);
    if (secret == 0 || (secret_ != 0 && secret_ != secret))
      code = CITIZENSDK_ERROR_INTEGRITY;
    else
      secret_ = secret;
    if (!prepared_) {
      prepared_ = true;
      opening = true;
      completion = std::move(opened_);
    } else if (revealing_) {
      completion = std::move(revealed_);
      if (code == CITIZENSDK_OK && !received_)
        code = CITIZENSDK_ERROR_INTEGRITY;
    }
    if (revoked_ && code == CITIZENSDK_OK)
      code = CITIZENSDK_ERROR_CANCELLED;
    if (code != CITIZENSDK_OK) {
      revoked_ = true;
      bytes_.reset();
    }
  }
  if (!completion)
    return;
  if (code != CITIZENSDK_OK) {
    deliver_failure(std::move(completion), code);
    return;
  }
  const auto self = shared_from_this();
  completion([self, opening] {
    return opening ? self->grant() : self->take_secret();
  });
}

Value PrivateKeyResource::grant() {
  auto value = Value::list({Value::string(id_)});
  std::lock_guard<std::mutex> guard(lock_);
  if (revoked_ || terminal_)
    throw ContractFailure(CITIZENSDK_ERROR_CANCELLED,
                          "Private key resource was revoked");
  granted_ = true;
  return value;
}

Value PrivateKeyResource::take_secret() {
  std::lock_guard<std::mutex> guard(lock_);
  if (revoked_ || terminal_)
    throw ContractFailure(CITIZENSDK_ERROR_CANCELLED,
                          "Private key delivery was revoked");
  if (delivered_ || !bytes_ || bytes_->value.size() != 32)
    throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                          "Private key delivery is invalid");
  // 只在平台线程最终领取时交付，排队阶段不持有脱离撤销控制的明文结果。 / Deliver only when the platform thread finally claims the result; do not queue plaintext results outside revocation control.
  auto result = Value::list({Value::sensitive_bytes(std::move(bytes_->value))});
  bytes_.reset();
  delivered_ = true;
  return result;
}

void PrivateKeyResource::reveal(Completion completion) {
  uint64_t secret;
  {
    std::lock_guard<std::mutex> guard(lock_);
    if (!prepared_ || revealing_ || revoked_ || terminal_)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE,
                            "Private key resource is not ready for reveal");
    revealing_ = true;
    revealed_ = std::move(completion);
    secret = secret_;
  }
  const auto code = controls_.reveal(core_, secret);
  if (code != CITIZENSDK_OK) {
    Completion rejected;
    {
      std::lock_guard<std::mutex> guard(lock_);
      rejected = std::move(revealed_);
      revoked_ = true;
    }
    deliver_failure(std::move(rejected), code);
  }
}

void PrivateKeyResource::request_close() {
  uint64_t secret;
  {
    std::lock_guard<std::mutex> guard(lock_);
    revoked_ = true;
    bytes_.reset();
    if (terminal_)
      return;
    secret = secret_;
  }
  if (secret == 0)
    return; // 接纳仍未返回；bind负责补发已登记的关闭。 / The acceptance has not been returned; bind is responsible for reissing the registered closure.
  const auto cancel = controls_.cancel(core_, secret);
  if (cancel != CITIZENSDK_OK && cancel != CITIZENSDK_ERROR_NOT_FOUND)
    throw ContractFailure(cancel, "Private key cancellation failed");
  const auto finish = controls_.finish(core_, secret);
  if (finish != CITIZENSDK_OK && finish != CITIZENSDK_ERROR_NOT_FOUND)
    throw ContractFailure(finish, "Private key finish was not accepted");
  // NOT_FOUND也必须等待该请求真实terminal，不能在这里补造closed。 / NOT_FOUND must also wait for the real terminal of the request, and closed cannot be made up here.
}

void PrivateKeyResource::close(Completion completion) {
  const auto delivered = std::make_shared<std::atomic<bool>>(false);
  Completion once = [completion = std::move(completion),
                     delivered](std::function<Value()> value) {
    if (!delivered->exchange(true))
      completion(std::move(value));
  };
  bool ended;
  {
    std::lock_guard<std::mutex> guard(lock_);
    ended = terminal_;
    if (!ended)
      closing_.push_back(once);
  }
  if (ended) {
    once([] { return Value::list({}); });
    return;
  }
  try {
    request_close();
  } catch (const ContractFailure &error) {
    const auto code = error.code;
    const auto stage = error.stage;
    once([code, stage]() -> Value {
      throw ContractFailure(code, "Private key close must be retried", stage);
    });
  } catch (...) {
    once([]() -> Value {
      throw ContractFailure(CITIZENSDK_ERROR_INTERNAL,
                            "Private key close failed");
    });
  }
}

void PrivateKeyResource::terminal(citizensdk_error_code_t code) {
  Completion opened, revealed;
  std::vector<Completion> closing;
  Closed closed;
  bool granted;
  {
    std::lock_guard<std::mutex> guard(lock_);
    if (terminal_)
      return;
    terminal_ = true;
    revoked_ = true;
    bytes_.reset();
    opened = std::move(opened_);
    revealed = std::move(revealed_);
    closing.swap(closing_);
    closed = std::move(closed_);
    granted = granted_;
  }
  const auto failure =
      code == CITIZENSDK_OK ? CITIZENSDK_ERROR_CANCELLED : code;
  deliver_failure(std::move(opened), failure);
  deliver_failure(std::move(revealed), failure);
  // 业务错误已由打开/查看交付；真实Core请求结束才使close成功，认证取消不是关闭失败。 / Business errors have already been delivered by opening/revealing; close succeeds only when the actual Core request ends, and authentication cancellation is not a closure failure.
  for (auto &completion : closing)
    completion([] { return Value::list({}); });
  if (closed) {
    try {
      closed(granted);
    } catch (...) { /* 真实终态已记录；下一次平台入口继续排空。 / The actual terminal state is recorded; continue draining at the next platform entry. */
    }
  }
}

bool PrivateKeyResource::is_closed() const {
  std::lock_guard<std::mutex> guard(lock_);
  return terminal_;
}

struct CaptureResource::State final {
  citizensdk_host_handle_t host;
  std::string id;
  uint32_t purpose;
  Scheduler schedule;
  TextureFactory textures;
  Observer observer;
  Closed closed;
  CaptureControls controls;
  uint64_t native{}, operation{};
  uint32_t width{}, height{}, rotation{};
  bool revoked{}, published{}, host_released{}, texture_closing{},
      texture_drained{true}, finished{}, paused{true};
  citizensdk_error_code_t terminal{CITIZENSDK_OK};
  Completion opening;
  std::map<uint64_t, std::pair<Method, Completion>> pending;
  std::vector<Completion> closing;
  std::shared_ptr<CaptureTexture> texture;
  // 只有anchor、最新帧及交付代际跨线程；业务/Flutter状态始终只在平台线程读写。 / Only the anchor, latest frame, and delivery generation cross threads; business and Flutter state are always accessed only on the platform thread.
  std::mutex lock;
  std::shared_ptr<CaptureResource> anchor;
  std::shared_ptr<const std::vector<uint8_t>> latest;
  bool frame_queued{}, document_queued{}, error_queued{};
  std::atomic<uint64_t> delivery_epoch{0};

  State(citizensdk_host_handle_t value, std::string identity, uint32_t use,
        Scheduler queue, TextureFactory factory, Observer events, Closed done,
        CaptureControls calls)
      : host(value), id(std::move(identity)), purpose(use),
        schedule(std::move(queue)), textures(std::move(factory)),
        observer(std::move(events)), closed(std::move(done)),
        controls(std::move(calls)) {}
  static void complete(Completion callback, citizensdk_error_code_t code) {
    if (callback)
      callback([code] {
        if (code != CITIZENSDK_OK)
          throw ContractFailure(code, "采集资源操作失败");
        return Value::list({});
      });
  }
};

CaptureResource::CaptureResource(citizensdk_host_handle_t host, std::string id,
                                 uint32_t purpose, Scheduler schedule,
                                 TextureFactory textures, Observer observer,
                                 Closed closed)
    : CaptureResource(host, std::move(id), purpose, std::move(schedule),
                      std::move(textures), std::move(observer),
                      std::move(closed),
                      {citizensdk_host_open_qr_capture,
                       citizensdk_host_control_qr_capture}) {}
CaptureResource::CaptureResource(citizensdk_host_handle_t host, std::string id,
                                 uint32_t purpose, Scheduler schedule,
                                 TextureFactory textures, Observer observer,
                                 Closed closed, CaptureControls controls)
    : state_(std::make_unique<State>(host, std::move(id), purpose,
                                     std::move(schedule), std::move(textures),
                                     std::move(observer), std::move(closed),
                                     std::move(controls))) {
  if (!host || state_->id.empty() || purpose < 1 || purpose > 8 ||
      !state_->schedule || !state_->textures || !state_->closed ||
      !state_->controls.open || !state_->controls.control)
    throw ContractFailure(CITIZENSDK_ERROR_INVALID_ARGUMENT,
                          "采集资源配置不完整");
}
CaptureResource::~CaptureResource() = default;

void CaptureResource::enqueue(std::function<void()> action) noexcept {
  try {
    state_->schedule(std::move(action));
  } catch (...) {
    // 排队失败不等于设备/纹理已释放；保有资源，禁止虚报完成或继续裸指针析构。 / The failure of queuing does not mean that the device/texture has been released; keep the resources, and it is forbidden to falsely report the completion or continue the bare pointer deconstruction.
    std::lock_guard<std::mutex> guard(state_->lock);
    if (!state_->anchor)
      state_->anchor = shared_from_this();
  }
}
void CaptureResource::retain(void *raw) noexcept {
  auto &self = *static_cast<CaptureResource *>(raw);
  std::lock_guard<std::mutex> guard(self.state_->lock);
  self.state_->anchor = self.shared_from_this();
}
void CaptureResource::release(void *raw) noexcept {
  auto &self = *static_cast<CaptureResource *>(raw);
  std::shared_ptr<CaptureResource> owner;
  {
    std::lock_guard<std::mutex> guard(self.state_->lock);
    owner = std::move(self.state_->anchor);
  }
  if (!owner)
    return;
  // Host已经归还自身租约；这里只排队，不从release反调Host。 / Host has returned his lease; only queue up here, do not reverse Host from release.
  self.enqueue([owner] {
    owner->state_->host_released = true;
    owner->finish_close();
  });
}
void CaptureResource::open(Completion completion) {
  auto &s = *state_;
  if (s.opening || s.native || s.finished || s.revoked)
    throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE,
                          "采集资源不可重复打开");
  s.opening = std::move(completion);
  const citizensdk_qr_capture_callbacks_v1_t callbacks{
      sizeof(citizensdk_qr_capture_callbacks_v1_t),
      CITIZENSDK_HOST_ABI_VERSION,
      this,
      opened,
      frame,
      document,
      error,
      controlled,
      closed,
      retain,
      release};
  uint64_t id = 0;
  const auto code = s.controls.open(s.host, s.purpose, &callbacks, &id);
  if (code != CITIZENSDK_OK) {
    s.terminal = code;
    s.host_released = true;
    s.revoked = true;
    finish_close();
    return;
  }
  if (id == 0)
    throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY, "Host采集接纳返回空编号");
  s.native = id;
}
void CaptureResource::opened(void *raw, uint64_t native,
                             citizensdk_error_code_t code, uint32_t width,
                             uint32_t height, uint32_t rotation) noexcept {
  auto self = static_cast<CaptureResource *>(raw)->shared_from_this();
  self->enqueue([self, native, code, width, height, rotation] {
    auto &s = *self->state_;
    if (native != s.native) {
      s.terminal = CITIZENSDK_ERROR_INTEGRITY;
      self->request_close();
      return;
    }
    if (code != CITIZENSDK_OK) {
      s.terminal = code;
      return;
    } // 失败也等Host最终release。 / Failure also waits for the final release of Host.
    if (s.revoked)
      return;
    try {
      if (width == 0 || width > 4096 || height == 0 || height > 4096 ||
          rotation > 270 || rotation % 90)
        throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY, "采集预览规格无效");
      s.width = width;
      s.height = height;
      s.rotation = rotation;
      s.texture = s.textures(width, height);
      if (s.texture)
        s.texture_drained = false;
      if (!s.texture || s.texture->id() < 0)
        throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE,
                              "Flutter纹理不可用");
      auto completion = std::move(s.opening);
      if (completion)
        completion([self] {
          auto &current = *self->state_;
          if (current.revoked || current.finished || !current.texture)
            throw ContractFailure(CITIZENSDK_ERROR_CANCELLED,
                                  "采集打开交付已撤销");
          current.published = true;
          return Value::list(
              {Value::string(current.id), Value::integer(current.texture->id()),
               Value::integer(current.width), Value::integer(current.height),
               Value::integer(current.rotation)});
        });
    } catch (const ContractFailure &failure) {
      s.terminal = failure.code;
      self->request_close();
    } catch (...) {
      s.terminal = CITIZENSDK_ERROR_INTERNAL;
      self->request_close();
    }
  });
}
void CaptureResource::frame(void *raw, uint64_t,
                            const citizensdk_qr_frame_v1_t *value) noexcept {
  auto self = static_cast<CaptureResource *>(raw)->shared_from_this();
  try {
    if (!value || value->struct_size != sizeof(*value) ||
        value->abi_version != CITIZENSDK_HOST_ABI_VERSION ||
        value->width == 0 || value->width > 4096 || value->height == 0 ||
        value->height > 4096 || !value->rgba.data ||
        value->rgba.len !=
            static_cast<uint64_t>(value->width) * value->height * 4)
      throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY, "采集像素规格无效");
    auto pixels = std::make_shared<const std::vector<uint8_t>>(
        value->rgba.data, value->rgba.data + value->rgba.len);
    {
      std::lock_guard<std::mutex> guard(self->state_->lock);
      self->state_->latest = std::move(pixels);
      if (self->state_->frame_queued)
        return;
      self->state_->frame_queued = true;
    }
    self->enqueue([self] {
      std::shared_ptr<const std::vector<uint8_t>> latest;
      {
        std::lock_guard<std::mutex> guard(self->state_->lock);
        latest = std::move(self->state_->latest);
        self->state_->frame_queued = false;
      }
      auto &s = *self->state_;
      if (s.revoked || !s.texture || !latest)
        return;
      try {
        s.texture->update(std::move(latest));
      } catch (...) {
        s.terminal = CITIZENSDK_ERROR_UNAVAILABLE;
        self->request_close();
      }
    });
  } catch (...) {
    self->enqueue([self] {
      self->state_->terminal = CITIZENSDK_ERROR_INTEGRITY;
      self->request_close();
    });
  }
}
void CaptureResource::document(void *raw, uint64_t native, uint64_t,
                               citizensdk_bytes_view_t bytes) noexcept {
  auto self = static_cast<CaptureResource *>(raw)->shared_from_this();
  try {
    if (!bytes.data || bytes.len == 0 || bytes.len > 65536)
      throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY, "采集文档大小无效");
    {
      std::lock_guard<std::mutex> guard(self->state_->lock);
      if (self->state_->document_queued)
        return;
      self->state_->document_queued = true;
    }
    const auto epoch = self->state_->delivery_epoch.load();
    std::string json(reinterpret_cast<const char *>(bytes.data),
                     static_cast<std::size_t>(bytes.len));
    self->enqueue([self, native, epoch, json = std::move(json)] {
      {
        std::lock_guard<std::mutex> guard(self->state_->lock);
        self->state_->document_queued = false;
      }
      auto &s = *self->state_;
      if (native != s.native || s.revoked || s.paused || !s.published ||
          epoch != s.delivery_epoch.load())
        return;
      if (s.observer)
        s.observer("qrCaptureResult",
                   Value::list({Value::string(s.id), Value::integer(s.purpose),
                                Value::string(json)}));
    });
  } catch (...) {
    {
      std::lock_guard<std::mutex> guard(self->state_->lock);
      self->state_->document_queued = false;
    }
    error(raw, native, CITIZENSDK_ERROR_INTEGRITY);
  }
}
void CaptureResource::report_error(citizensdk_error_code_t code) {
  if (code == CITIZENSDK_OK || !state_->published || state_->revoked ||
      !state_->observer)
    return;
  state_->observer(
      "qrCaptureError",
      Value::list({Value::string(state_->id), Value::integer(code),
                   Value::string(error_name(code)),
                   Value::integer(flutter_default_failure_stage(code))}));
}
void CaptureResource::error(void *raw, uint64_t native,
                            citizensdk_error_code_t code) noexcept {
  auto self = static_cast<CaptureResource *>(raw)->shared_from_this();
  {
    std::lock_guard<std::mutex> guard(self->state_->lock);
    if (self->state_->error_queued)
      return;
    self->state_->error_queued = true;
  }
  const auto epoch = self->state_->delivery_epoch.load();
  self->enqueue([self, native, epoch, code] {
    {
      std::lock_guard<std::mutex> guard(self->state_->lock);
      self->state_->error_queued = false;
    }
    if (native == self->state_->native &&
        epoch == self->state_->delivery_epoch.load())
      self->report_error(code);
  });
}
void CaptureResource::controlled(void *raw, uint64_t native, uint64_t operation,
                                 citizensdk_error_code_t code) noexcept {
  auto self = static_cast<CaptureResource *>(raw)->shared_from_this();
  self->enqueue([self, native, operation, code] {
    auto &s = *self->state_;
    if (native != s.native)
      return;
    const auto found = s.pending.find(operation);
    if (found == s.pending.end())
      return;
    const auto method = found->second.first;
    auto completion = std::move(found->second.second);
    s.pending.erase(found);
    if (method == Method::resume_qr_capture && code == CITIZENSDK_OK &&
        !s.revoked && operation == s.delivery_epoch.load())
      s.paused = false;
    State::complete(std::move(completion), code);
  });
}
void CaptureResource::closed(void *raw, uint64_t native,
                             citizensdk_error_code_t code) noexcept {
  auto self = static_cast<CaptureResource *>(raw)->shared_from_this();
  self->enqueue([self, native, code] {
    auto &s = *self->state_;
    if (native != s.native)
      s.terminal = CITIZENSDK_ERROR_INTEGRITY;
    else if (code != CITIZENSDK_OK)
      s.terminal = code;
    self->report_error(s.terminal);
    s.revoked = true;
    s.paused = true;
    self->begin_texture_close();
    self->finish_close();
  });
}
void CaptureResource::begin_texture_close() {
  auto &s = *state_;
  if (!s.texture || s.texture_closing || s.texture_drained)
    return;
  s.texture_closing = true;
  const auto self = shared_from_this();
  try {
    s.texture->close([self] {
      self->enqueue([self] {
        self->state_->texture_drained = true;
        self->state_->texture.reset();
        self->finish_close();
      });
    });
  } catch (...) {
    s.texture_closing = false;
    throw;
  } // 注销失败仍保有纹理，可再次关闭。 / If the logout fails, the texture is still retained and can be closed again.
}
void CaptureResource::request_close() {
  auto &s = *state_;
  if (s.finished)
    return;
  s.revoked = true;
  s.paused = true;
  if (s.native && !s.host_released) {
    if (s.operation == UINT64_MAX)
      throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE, "采集控制编号耗尽");
    const auto operation = ++s.operation;
    s.delivery_epoch.store(operation);
    const auto code = s.controls.control(s.host, s.native, operation, 4, 0);
    // 已从Host表移除的资源仍要等已排队release，不能直接认定关闭。 / The resources that have been removed from the Host table still have to wait for the queued release, and cannot be directly determined to be closed.
    if (code != CITIZENSDK_OK && code != CITIZENSDK_ERROR_NOT_FOUND)
      throw ContractFailure(code, "采集关闭接纳失败");
  }
  begin_texture_close();
  finish_close();
}
void CaptureResource::control(Method method, bool enabled,
                              Completion completion) {
  auto &s = *state_;
  if (method == Method::close_qr_capture) {
    if (s.finished) {
      State::complete(std::move(completion), s.terminal);
      return;
    }
    if (s.closing.size() >= 64)
      throw ContractFailure(CITIZENSDK_ERROR_QUEUE_FULL,
                            "采集关闭等待已达上限");
    s.closing.push_back(std::move(completion));
    try {
      request_close();
    } catch (...) {
      if (!s.closing.empty())
        s.closing.pop_back();
      throw;
    }
    return;
  }
  if (s.revoked || s.finished || !s.native || !s.published)
    throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE,
                          "采集资源未就绪或已关闭");
  const uint32_t action = method == Method::pause_qr_capture       ? 1
                          : method == Method::resume_qr_capture    ? 2
                          : method == Method::set_qr_capture_torch ? 3
                                                                   : 0;
  if (!action)
    throw ContractFailure(CITIZENSDK_ERROR_INVALID_ARGUMENT, "采集控制无效");
  if (s.pending.size() >= 64 || s.operation == UINT64_MAX)
    throw ContractFailure(CITIZENSDK_ERROR_QUEUE_FULL, "采集控制已达上限");
  const auto operation = ++s.operation;
  s.pending.emplace(operation, std::make_pair(method, std::move(completion)));
  const auto code = s.controls.control(s.host, s.native, operation, action,
                                       action == 3 && enabled ? 1 : 0);
  if (code != CITIZENSDK_OK) {
    auto callback = std::move(s.pending.at(operation).second);
    s.pending.erase(operation);
    State::complete(std::move(callback), code);
    return;
  }
  if (action == 1 || action == 2) {
    s.delivery_epoch.store(operation);
    s.paused = true;
  }
}
void CaptureResource::finish_close() {
  auto &s = *state_;
  if (s.finished || !s.host_released || !s.texture_drained)
    return;
  s.finished = true;
  s.revoked = true;
  State::complete(std::move(s.opening), s.terminal == CITIZENSDK_OK
                                            ? CITIZENSDK_ERROR_CANCELLED
                                            : s.terminal);
  auto controls = std::move(s.pending);
  for (auto &entry : controls)
    State::complete(std::move(entry.second.second), CITIZENSDK_ERROR_CANCELLED);
  auto closing = std::move(s.closing);
  for (auto &completion : closing)
    State::complete(std::move(completion), s.terminal);
  auto done = std::move(s.closed);
  if (done)
    done(s.published);
}
bool CaptureResource::is_closed() const noexcept { return state_->finished; }

struct Sessions::State final : std::enable_shared_from_this<State> {
  struct Route final {
    DecodedRequest request;
    ReplyCallback reply;
    citizensdk_request_id_t native_id{};
    std::optional<Reply> ready;
    std::function<Value()> projection;
    bool accepting{};
    bool terminal_seen{};
    bool completed{};
    bool close_stop{};
  };
  struct CredentialReply;
  struct Session final {
    std::string id;
    // 只保存闭集方法、阶段和错误码，不保存route、参数或异常文本。 / Retain only the closed sets of methods, stages, and error codes; do not retain routes, arguments, or exception text.
    std::vector<Value> diagnostics;
    std::shared_ptr<Resources> transport;

    int64_t next_event{1};
    std::mutex lock;
    std::map<int64_t, std::shared_ptr<Route>> routes;
    std::map<uint64_t, std::shared_ptr<CredentialReply>> credentials;
    bool closing{};
    bool retired{};
    std::optional<DecodedRequest> close_request;
    ReplyCallback close_reply;
  };

  State(EnvironmentFactory source, Scheduler queue, TextureFactory make)
      : environment(std::move(source)), schedule(std::move(queue)),
        textures(std::move(make)), owner(std::this_thread::get_id()) {}
  EnvironmentFactory environment;
  Scheduler schedule;
  TextureFactory textures;
  std::thread::id owner;
  std::map<std::string, std::shared_ptr<Session>> sessions;
  EventSink sink;
  // 仅系统资源控制留在平台线程，普通业务已由Dart直接调用Core。 / Only the system resource control remains in the platform thread, and the general business has been directly called Core by Dart.

  // 回调线程在此锁下采样 epoch；全部 Flutter 对象始终归 UI 线程所有，绝不从该回调线程访问。
  // The callback thread snapshots epoch under this lock; all Flutter objects
  // remain UI-owned and are never accessed from that thread.
  std::mutex epoch_lock;
  uint64_t epoch{};
  bool detached{};
#if defined(_WIN32) // 系统差异 / System differences
  bool detach_started{};
#else  // 系统差异 / System differences
#endif // 系统差异 / System differences
  std::shared_ptr<State> detached_owner;
  void retain_detached_state() {
    // detach 只撤销 Flutter 回调，不等于原生操作完成。自保活无需新增线程或 / Detach only cancels the Flutter callback, which is not equivalent to the completion of the native operation. There is no need to add new threads for self-prolife or
    // 分配全局队列；待已接受请求排空后解除，再交既有 Host supervisor。 / Allocate the global queue, releasing it after accepted requests drain before handing control to the existing Host supervisor.
    if (!detached_owner)
      detached_owner = shared_from_this();
  }
  void release_detached_state_if_empty() {
    if (sessions.empty())
      detached_owner.reset();
  }

  void require_owner() const {
    if (std::this_thread::get_id() != owner)
      throw ContractFailure(
          CITIZENSDK_ERROR_INVALID_STATE,
          "CitizenSDK Flutter entry point requires the UI thread");
  }

  uint64_t snapshot_epoch() {
    std::lock_guard<std::mutex> guard(epoch_lock);
    return epoch;
  }
  void advance_epoch(bool detach_now = false) {
    std::lock_guard<std::mutex> guard(epoch_lock);
    if (epoch == std::numeric_limits<uint64_t>::max()) {
      detached = true;
      throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                            "CitizenSDK subscription generation is exhausted");
    }
    ++epoch;
    if (detach_now)
      detached = true;
  }
  bool is_detached() {
    std::lock_guard<std::mutex> guard(epoch_lock);
    return detached;
  }

  bool current(const std::shared_ptr<Session> &session) const {
    const auto found = sessions.find(session->id);
    return found != sessions.end() && found->second == session &&
           !session->retired;
  }
  void emit(const std::shared_ptr<Session> &session, const std::string &type,
            Value payload, uint64_t expected) {
    if (is_detached() || expected != snapshot_epoch() || !sink ||
        !current(session))
      return;
    if (session->next_event == std::numeric_limits<int64_t>::max()) {
      // 遇到事件序号回绕或复用风险时立即拒绝，而不是继续使用该序号。 / Fail closed instead of wrapping/reusing an event sequence.
      cancel_events();
      throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY,
                            "CitizenSDK event sequence is exhausted");
    }
    const auto sequence = session->next_event++;
    auto callback = sink;
    callback(event(session->id, sequence, type, std::move(payload)));
  }

  void post_drain(const std::shared_ptr<Session> &session) noexcept {
    try {
      std::weak_ptr<State> weak = shared_from_this();
      std::weak_ptr<Session> target = session;
      schedule([weak, target] {
        if (const auto state = weak.lock())
          if (const auto value = target.lock()) {
            try {
              state->drain(value);
            } catch (...) {
            }
          }
      });
    } catch (...) {
      // 直到下一次 UI 派发或排空之前，Route::ready 仍是权威状态。此恢复路径不保存任何借用结果或回调指针。
      // Route::ready remains authoritative until the next UI dispatch/drain.
      // No borrowed result or callback pointer is stored in this recovery path.
    }
  }

  using CredentialValue = std::optional<std::vector<uint8_t>>;
  struct CredentialReply final {
    std::promise<CredentialValue> result;
  };

  static void wipe_credential(CredentialValue &value) noexcept {
    if (!value)
      return;
    volatile uint8_t *data = value->data();
    for (std::size_t i = 0; i < value->size(); ++i)
      data[i] = 0;
    value.reset();
  }
  static bool settle_credential(const std::shared_ptr<Session> &session,
                                uint64_t id, CredentialValue value) {
    std::shared_ptr<CredentialReply> reply;
    {
      std::lock_guard<std::mutex> guard(session->lock);
      const auto found = session->credentials.find(id);
      if (found == session->credentials.end()) {
        wipe_credential(value);
        return false;
      }
      reply = found->second;
      session->credentials.erase(found);
    }
    try {
      reply->result.set_value(std::move(value));
    } catch (...) {
      wipe_credential(value);
      throw;
    }
    return true;
  }

  std::future<CredentialValue>
  credential(const std::shared_ptr<Session> &session,
             const CredentialChallenge &challenge) {
    auto reply = std::make_shared<CredentialReply>();
    auto result = reply->result.get_future();
    {
      std::lock_guard<std::mutex> guard(session->lock);
      if (session->credentials.size() >= 64 ||
          !session->credentials.emplace(challenge.host_operation_id, reply)
               .second)
        throw ContractFailure(CITIZENSDK_ERROR_CONFLICT,
                              "Credential challenge admission failed");
    }
    std::weak_ptr<State> weak = shared_from_this();
    std::weak_ptr<Session> target = session;
    const auto expected = snapshot_epoch();
    try {
      schedule([weak, target, expected, challenge] {
        const auto state = weak.lock();
        const auto session = target.lock();
        if (!session)
          return;
        if (!state || !state->current(session) || state->is_detached() ||
            session->closing || !state->sink ||
            expected != state->snapshot_epoch()) {
          settle_credential(session, challenge.host_operation_id, std::nullopt);
          return;
        }
        try {
          state->emit(
              session, "credentialRequest",
              Value::list(
                  {Value::string(std::to_string(challenge.host_operation_id)),
                   Value::string(challenge.key_purpose), Value::null()}),
              expected);
        } catch (...) {
          settle_credential(session, challenge.host_operation_id, std::nullopt);
        }
      });
      // deferred复用C++凭据适配器的既有等待线程，不为Flutter另开一个等待线程。 / Deferred reuses the existing waiting thread of the C++ credentials adapter, and does not open another waiting thread for Flutter.
      return std::async(
          std::launch::deferred,
          [weak, target, challenge,
           result = std::move(result)]() mutable -> CredentialValue {
            for (;;) {
              if (challenge.cancelled.wait_for(std::chrono::milliseconds(0)) ==
                  std::future_status::ready) {
                if (const auto session = target.lock())
                  settle_credential(session, challenge.host_operation_id,
                                    std::nullopt);
                if (result.wait_for(std::chrono::milliseconds(0)) ==
                    std::future_status::ready) {
                  try {
                    auto late = result.get();
                    wipe_credential(late);
                  } catch (...) {
                  }
                }
                if (const auto state = weak.lock()) {
                  try {
                    state->schedule([weak, target,
                                     id = challenge.host_operation_id] {
                      if (const auto state = weak.lock())
                        if (const auto session = target.lock())
                          state->emit(
                              session, "credentialCancelled",
                              Value::list({Value::string(std::to_string(id))}),
                              state->snapshot_epoch());
                    });
                  } catch (...) {
                  }
                }
                return std::nullopt;
              }
              if (result.wait_for(std::chrono::milliseconds(20)) ==
                  std::future_status::ready)
                return result.get();
            }
          });
    } catch (...) {
      settle_credential(session, challenge.host_operation_id, std::nullopt);
      throw;
    }
  }

  void cancel_credentials(const std::shared_ptr<Session> &session) {
    std::vector<uint64_t> ids;
    {
      std::lock_guard<std::mutex> guard(session->lock);
      for (const auto &entry : session->credentials)
        ids.push_back(entry.first);
    }
    for (const auto id : ids) {
      session->transport->cancel_credential(id);
      (void)settle_credential(session, id, std::nullopt);
    }
  }

  void open(DecodedRequest request, ReplyCallback reply) {
    std::shared_ptr<Session> session;
    std::optional<Reply> outcome;
    try {
      const auto module_code = citizensdk_validate_modules(request.modules);
      if (module_code != CITIZENSDK_OK)
        throw ContractFailure(module_code,
                              "CitizenSDK module selection is invalid");
      auto source = environment(
          request.modules); // 通过主机创建保持升级的父项 / keeps upgraded parent alive through Host creation
      session = std::make_shared<Session>();
      session->id = random_session_id();
      source.config.modules = request.modules;
      source.config.country_code = request.country_code;
      source.config.network_config = request.network_config;
      if (!request.storage_root.empty()) {
        source.config.storage_root = std::filesystem::u8path(request.storage_root);
        source.config.isolated_storage = true;
      }
      if (request.has_credential_provider) {
        std::weak_ptr<State> weak = shared_from_this();
        std::weak_ptr<Session> target = session;
        source.config.credentialProvider =
            [weak, target](const CredentialChallenge &challenge) {
              const auto state = weak.lock();
              const auto session = target.lock();
              if (!state || !session) {
                std::promise<CredentialValue> cancelled;
                cancelled.set_value(std::nullopt);
                return cancelled.get_future();
              }
              return state->credential(session, challenge);
            };
      }
      session->transport =
          std::make_shared<Resources>(source.config, schedule, textures);
      if (!session->transport)
        throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE,
                              "CitizenSDK native Host is unavailable");
      std::weak_ptr<State> weak = shared_from_this();
      std::weak_ptr<Session> target = session;
      session->transport->observe_resources(
          [weak, target](std::string type, Value payload) {
            if (const auto state = weak.lock()) {
              const auto expected = state->snapshot_epoch();
              state->schedule([weak, target, expected, type = std::move(type),
                               payload = std::move(payload)]() mutable {
                if (const auto state = weak.lock())
                  if (const auto session = target.lock()) {
                    if (!state->current(session))
                      return;
                    if (!type.empty())
                      state->emit(session, type, std::move(payload), expected);
                    state->drain(session);
                  }
              });
            }
          });
      const auto initial_state = session->transport->lifecycle_state();
      // open 的固定合同是 created / eventSequence 1；其它合法生命周期也 / The fixed contract of open is created / eventSequence 1; other legal lifecycles are also
      // 不能冒充新 session，否则 Dart 会拒绝响应并失去该原生实例的身份。 / Do not pretend to be a new session, otherwise Dart will refuse to respond and lose the identity of the native instance.
      if (initial_state != CITIZENSDK_LIFECYCLE_CREATED)
        throw ContractFailure(
            CITIZENSDK_ERROR_INTEGRITY,
            "CitizenSDK open requires a newly created native instance");
      if (!sessions.emplace(session->id, session).second)
        throw ContractFailure(CITIZENSDK_ERROR_CONFLICT,
                              "CitizenSDK session identity collision");
      request.session = session->id;
      const auto state = lifecycle(initial_state);
      outcome = success(request,
                        Value::list({state, Value::integer(1),
                                     Value::string(std::to_string(
                                         session->transport->ffi_handle()))}));
    } catch (const ContractFailure &error) {
      if (session && session->transport) {
        sessions.erase(session->id);
        session->transport->retire();
      }
      outcome = failure(error.code, error.what(), request, error.stage);
    } catch (...) {
      if (session && session->transport) {
        sessions.erase(session->id);
        session->transport->retire();
      }
      outcome =
          failure(CITIZENSDK_ERROR_INTERNAL, "CitizenSDK open failed", request);
    }
    // 用户/信使代码在本机资源回滚之外。 一次会议 插入了，抛出测试回调不得让我们回复两次。
    // User/messenger code is outside native resource rollback. Once a session
    // was inserted, a throwing test callback must not make us reply twice.
    reply(std::move(*outcome));
    // 与其他官方绑定保持一致：先发布 open 响应，再发布首批会话事件，使 Dart 先知道随机会话 ID。重入的 close 会移除会话，让快照操作成为空操作。
    // Match the other official bindings: publish the open response before the
    // first session events, so Dart learns the random session ID first. A
    // reentrant close removes the session and makes snapshots a no-op.
  }

  void submit(const std::shared_ptr<Session> &session,
              const std::shared_ptr<Route> &route) {
    route->accepting = true;
    const std::weak_ptr<State> weak = shared_from_this();
    const std::weak_ptr<Session> target = session;
    const auto code = session->transport->stop(
        [weak, target, route](uint64_t id, std::function<Value()> project) {
          if (const auto state = weak.lock())
            if (const auto session = target.lock()) {
              std::lock_guard<std::mutex> guard(session->lock);
              route->native_id = id;
              route->projection = std::move(project);
              route->completed = true;
              state->post_drain(session);
            }
        },
        &route->native_id);
    route->accepting = false;
    if (code) {
      route->completed = true;
      route->ready = failure(code, "Core stop rejected", route->request);
    }
    drain(session);
  }

  void resource_operation(const std::shared_ptr<Session> &session,
                          const std::shared_ptr<Route> &route) {
    {
      std::lock_guard<std::mutex> guard(session->lock);
      route->accepting = true;
    }
    const std::weak_ptr<State> weak = shared_from_this();
    const std::weak_ptr<Session> target = session;
    try {
      auto completion = [weak, target, route](std::function<Value()> project) {
        const auto state = weak.lock();
        const auto session = target.lock();
        if (!state || !session)
          return;
        {
          std::lock_guard<std::mutex> guard(session->lock);
          if (route->terminal_seen)
            return;
          // 这里只结束该资源控制调用；长期Core/相机/纹理所有权分别保有至真实排空。 / End only this resource-control call; retain separate ownership of long-lived Core, camera, and texture resources until each actually drains.
          route->projection = std::move(project);
          route->terminal_seen = true;
          route->completed = true;
        }
        state->post_drain(session);
      };
      const auto method = route->request.method;
      if (method == Method::open_private_key ||
          method == Method::reveal_private_key ||
          method == Method::close_private_key)
        session->transport->private_key(route->request, std::move(completion));
      else
        session->transport->capture(route->request, std::move(completion));
    } catch (...) {
      {
        std::lock_guard<std::mutex> guard(session->lock);
        route->accepting = false;
      }
      throw;
    }
    {
      std::lock_guard<std::mutex> guard(session->lock);
      route->accepting = false;
    }
    drain(session);
  }

  void
  retire_detached_session_if_idle(const std::shared_ptr<Session> &session) {
    if (!is_detached() || !current(session))
      return;
    {
      std::lock_guard<std::mutex> guard(session->lock);
      if (!session->routes.empty())
        return;
    }
    if (!session->transport->private_keys_closed() ||
        !session->transport->captures_closed())
      return;
    session->transport->retire();
    session->retired = true;
    sessions.erase(session->id);
    release_detached_state_if_empty();
  }

  void drain(const std::shared_ptr<Session> &session) {
    if (!current(session))
      return;
    for (;;) {
      std::shared_ptr<Route> route;
      {
        std::lock_guard<std::mutex> guard(session->lock);
        for (auto it = session->routes.begin(); it != session->routes.end();
             ++it)
          if (it->second->completed && !it->second->accepting) {
            route = it->second;
            session->routes.erase(it);
            break;
          }
      }
      if (!route)
        break;
      if (route->projection && !is_detached()) {
        auto project = std::move(route->projection);
        try {
          route->ready = success(route->request, project());
        } catch (const ContractFailure &e) {
          route->ready = failure(e.code, e.what(), route->request, e.stage);
        } catch (...) {
          route->ready = failure(CITIZENSDK_ERROR_INTERNAL,
                                 "Platform resource failed", route->request);
        }
      } else
        route->projection = {};
      auto result = route->ready
                        ? std::move(*route->ready)
                        : failure(CITIZENSDK_ERROR_INTERNAL,
                                  "Platform resource failed", route->request);
      if (route->close_stop) {
        if (!result.success)
          close_failed(session, result.error_code, result.message);
      } else if (!is_detached() && route->reply) {
        auto reply = std::move(route->reply);
        reply(std::move(result));
      }
    }
    if (is_detached()) {
      retire_detached_session_if_idle(session);
      return;
    }
    if (session->closing)
      progress_close(session);
  }

  void close_failed(const std::shared_ptr<Session> &session,
                    citizensdk_error_code_t code, const std::string &message) {
    if (!session->close_request)
      return;
    auto request = std::move(*session->close_request);
    auto reply = std::move(session->close_reply);
    session->close_request.reset();
    session->closing = false;
    if (!is_detached() && reply)
      reply(failure(code, message, request));
  }

  void progress_close(const std::shared_ptr<Session> &session) {
    if (!current(session) || !session->closing || !session->close_request)
      return;
    try {
      cancel_credentials(session);
      session->transport->close_private_keys();
      session->transport->close_captures();
    } catch (const ContractFailure &error) {
      close_failed(session, error.code, error.what());
      return;
    } catch (...) {
      close_failed(session, CITIZENSDK_ERROR_INTERNAL,
                   "Credential cancellation failed");
      return;
    }

    {
      std::lock_guard<std::mutex> guard(session->lock);
      if (!session->routes.empty())
        return;
    }
    if (!session->transport->private_keys_closed() ||
        !session->transport->captures_closed())
      return;
    try {
      const auto state = session->transport->lifecycle_state();
      if (state == CITIZENSDK_LIFECYCLE_RUNNING ||
          state == CITIZENSDK_LIFECYCLE_STARTING ||
          state == CITIZENSDK_LIFECYCLE_IMPORTING_STATE) {
        auto route = std::make_shared<Route>();
        route->request = *session->close_request;
        route->close_stop = true;
        {
          std::lock_guard<std::mutex> guard(session->lock);
          session->routes.emplace(route->request.sequence, route);
        }
        submit(session, route);
        return;
      }
      // 仍有存活结果或回调栈帧时，Host::close 以 BUSY 拒绝关闭；该状态可重试且保留全部所有权，绝不提前报告已销毁。
      // Host::close rejects still-live result/callback frames as BUSY. This is
      // retryable and retains all ownership; never report disposed beforehand.
      session->transport->close();
      session->retired = true;
      sessions.erase(session->id);
      auto request = std::move(*session->close_request);
      auto reply = std::move(session->close_reply);
      session->close_request.reset();
      if (!is_detached() && reply)
        reply(success(request, Value::list({Value::string("disposed")})));
    } catch (const ContractFailure &error) {
      close_failed(session, error.code, error.what());
    } catch (...) {
      close_failed(session, CITIZENSDK_ERROR_INTERNAL,
                   "CitizenSDK close failed");
    }
  }

  void cancel_requests(const std::shared_ptr<Session> &session) {
    std::vector<citizensdk_request_id_t> ids;
    {
      std::lock_guard<std::mutex> guard(session->lock);
      for (const auto &entry : session->routes)
        if (!entry.second->terminal_seen && entry.second->native_id != 0)
          ids.push_back(entry.second->native_id);
    }
    // 快照后锁外请求取消，真实completion仍保有对应路由和所有权。 / After the snapshot, the out-of-lock request is canceled, and the real completion still retains the corresponding route and ownership.
    for (const auto id : ids)
      (void)session->transport->cancel(id);
  }

  void begin_close(const std::shared_ptr<Session> &session,
                   const DecodedRequest &request, ReplyCallback reply) {
    try {
      cancel_credentials(session);
    } catch (const ContractFailure &error) {
      reply(failure(error.code, error.what(), request, error.stage));
      return;
    } catch (...) {
      reply(failure(CITIZENSDK_ERROR_INTERNAL, "Credential cancellation failed",
                    request));
      return;
    }

    session->closing = true;
    session->close_request = request;
    session->close_reply = std::move(reply);
    std::exception_ptr first;
    try {
      cancel_requests(session);
    } catch (...) {
      if (!first)
        first = std::current_exception();
    }
    if (first) {
      try {
        std::rethrow_exception(first);
      } catch (const ContractFailure &error) {
        close_failed(session, error.code, error.what());
      } catch (...) {
        close_failed(session, CITIZENSDK_ERROR_INTERNAL,
                     "CitizenSDK cancellation failed");
      }
      return;
    }
    drain(session);
  }

  void accept_request_sequence(const RequestEnvelope &request) {
    require_owner();
    if (is_detached())
      throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE,
                            "CitizenSDK Flutter engine is detached",
                            request.session, request.sequence);
    const auto found = sessions.find(request.session);
    if (found == sessions.end())
      throw ContractFailure(CITIZENSDK_ERROR_NOT_FOUND,
                            "CitizenSDK session was not found", request.session,
                            request.sequence);
    const auto session = found->second;
    if (session->closing)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_STATE,
                            "CitizenSDK session is closing", request.session,
                            request.sequence);
    const auto code = session->transport->accept_request_sequence(
        static_cast<uint64_t>(request.sequence));
    if (code != CITIZENSDK_OK)
      throw ContractFailure(code,
                            "CitizenSDK request sequence admission failed",
                            request.session, request.sequence);
  }

  void dispatch(DecodedRequest request, ReplyCallback reply) {
    require_owner();
    if (!reply)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_ARGUMENT,
                            "Reply required");
    if (is_detached()) {
      reply(failure(CITIZENSDK_ERROR_UNAVAILABLE, "Engine detached", request));
      return;
    }
    if (request.method == Method::validate_network) {
      std::optional<Reply> outcome;
      try {
        const auto module_status = citizensdk_validate_modules(request.modules);
        if (module_status != CITIZENSDK_OK)
          throw ContractFailure(module_status,"模块选择无效");
        if (request.country_code.size()!=2 || !std::all_of(request.country_code.begin(),request.country_code.end(),[](char c){return c>='A' && c<='Z';}))
          throw ContractFailure(CITIZENSDK_ERROR_INVALID_ARGUMENT,"国家代码须为两位大写字母");
        auto source = environment(request.modules);
        const auto path = source.config.asset_root / ("citizenchain-" + std::string{static_cast<char>(std::tolower(request.country_code[0])), static_cast<char>(std::tolower(request.country_code[1]))} + ".json");
        std::error_code read_error;
        const auto length = std::filesystem::file_size(path, read_error);
        if (read_error || length == 0 || length > 16 * 1024 * 1024)
          throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY, "国家配置长度无效");
        std::ifstream file(path, std::ios::binary);
        std::vector<uint8_t> network(static_cast<std::size_t>(length));
        file.read(reinterpret_cast<char *>(network.data()), static_cast<std::streamsize>(network.size()));
        if (!file || file.peek() != std::char_traits<char>::eof())
          throw ContractFailure(CITIZENSDK_ERROR_INTEGRITY, "国家配置缺失或不可读");
        const auto checked = qr_core_output([&](uint8_t *out, uint64_t size, uint64_t *length) {
          return citizensdk_validate_network(bytes_view(request.country_code), view(network), request.modules, out, size, length);
        });
        (void)checked;
        outcome = success(request, Value::list({Value::bytes(std::move(network))}));
      } catch (const ContractFailure &error) {
        outcome = failure(error.code, error.what(), request, error.stage);
      } catch (...) {
        outcome = failure(CITIZENSDK_ERROR_INTEGRITY, "国家配置不可用", request);
      }
      reply(std::move(*outcome));
      return;
    }
    if (request.method == Method::open) {
      open(std::move(request), std::move(reply));
      return;
    }
    const auto found = sessions.find(request.session);
    if (found == sessions.end()) {
      reply(failure(CITIZENSDK_ERROR_NOT_FOUND, "Session missing", request));
      return;
    }
    const auto session = found->second;
    if (request.method == Method::close) {
      begin_close(session, request, std::move(reply));
      return;
    }
    if (session->closing) {
      reply(
          failure(CITIZENSDK_ERROR_INVALID_STATE, "Session closing", request));
      return;
    }
    if (request.method == Method::diagnose) {
      session->diagnostics.push_back(std::move(request.diagnostic));
      if (session->diagnostics.size() > 128)
        session->diagnostics.erase(session->diagnostics.begin());
      reply(success(request, Value::list({})));
      return;
    }
    if (request.method == Method::read_diagnostics) {
      reply(success(request, Value::list({Value::list(session->diagnostics)})));
      return;
    }
    if (request.method == Method::respond_credential ||
        request.method == Method::cancel_credential) {
      const bool ok = settle_credential(
          session, request.host_operation_id,
          request.credential ? CredentialValue(request.credential->value)
                             : std::nullopt);
      reply(ok ? success(request, Value::list({}))
               : failure(CITIZENSDK_ERROR_NOT_FOUND, "Credential missing",
                         request));
      return;
    }
    auto route = std::make_shared<Route>();
    route->request = std::move(request);
    route->reply = std::move(reply);
    {
      std::lock_guard<std::mutex> guard(session->lock);
      if (session->routes.size() >= 64)
        throw ContractFailure(CITIZENSDK_ERROR_QUEUE_FULL, "UI requests full");
      session->routes.emplace(route->request.sequence, route);
    }
    try {
      resource_operation(session, route);
    } catch (const ContractFailure &e) {
      route->completed = true;
      route->ready = failure(e.code, e.what(), route->request, e.stage);
      drain(session);
    } catch (...) {
      route->completed = true;
      route->ready = failure(CITIZENSDK_ERROR_INTERNAL,
                             "Platform request failed", route->request);
      drain(session);
    }
  }

  void listen(EventSink value) {
    require_owner();
    if (is_detached())
      throw ContractFailure(CITIZENSDK_ERROR_UNAVAILABLE,
                            "CitizenSDK Flutter engine is detached");
    if (!value)
      throw ContractFailure(CITIZENSDK_ERROR_INVALID_ARGUMENT,
                            "CitizenSDK event sink is required");
    if (sink)
      throw ContractFailure(CITIZENSDK_ERROR_BUSY,
                            "CitizenSDK event subscription is already active");
    advance_epoch();
    sink = std::move(value);
  }
  void cancel_events() {
    require_owner();
    if (is_detached()) {
      sink = {};
      return;
    }
    advance_epoch();
    sink = {};
    // 失去唯一凭据回包通道后撤销本实例实际挑战，不能无限保留一个不可见等待。 / After losing the unique credentials and returning the package channel, cancel the actual challenge of this instance, and you can't keep an invisible wait indefinitely.
    for (const auto &entry : sessions)
      cancel_credentials(entry.second);
  }

  void detach() noexcept {
#if defined(_WIN32) // 系统差异 / System differences
    // 同一收口只执行一次；订阅失效标记仍保留其原有安全语义。 / Finalize the same operation only once; the subscription invalidation marker retains its existing security semantics.
    if (detach_started)
      return;
    detach_started = true;
#else  // 系统差异 / System differences
#endif // 系统差异 / System differences
       // 插件 dispose 在其所属线程同步调用本方法，且发生在 messenger 句柄退役之前。Host 回调从不等待此 UI 线程，因此 Host 的回调屏障不会使其死锁。
       // This method is called synchronously by plugin dispose on its owner
    // thread, before messenger handles are retired. Host callbacks never wait
    // for this UI thread, so Host's callback barrier cannot deadlock it.
#if defined(_WIN32) // 系统差异 / System differences
#else               // 系统差异 / System differences
    if (is_detached())
      return;
#endif              // 系统差异 / System differences
    try {
      advance_epoch(true);
    } catch (...) {
    }
    sink = {};
    if (!sessions.empty())
      retain_detached_state();
    for (auto found = sessions.begin(); found != sessions.end();) {
      const auto session = (found++)->second;
      session->closing = true;
      (void)citizensdk_detach(session->transport->ffi_handle());
      session->close_reply = {};
      try {
        cancel_credentials(session);
      } catch (...) {
      }
      try {
        session->transport->close_private_keys();
      } catch (...) {
      }
      try {
        session->transport->close_captures();
      } catch (...) {
      }
      try {
        cancel_requests(session);
      } catch (...) {
      }
      {
        std::lock_guard<std::mutex> guard(session->lock);
        for (auto &route_pair : session->routes)
          route_pair.second->reply = {};
      }
      try {
        drain(session);
      } catch (...) {
      }
    }
    release_detached_state_if_empty();
  }
};

Sessions::Sessions(std::shared_ptr<State> state) : state_(std::move(state)) {}
std::shared_ptr<Sessions> Sessions::create(EnvironmentFactory environment,
                                           Scheduler scheduler,
                                           TextureFactory textures) {
  if (!environment || !scheduler)
    throw ContractFailure(CITIZENSDK_ERROR_INVALID_ARGUMENT,
                          "CitizenSDK environment and scheduler are required");
  return std::shared_ptr<Sessions>(new Sessions(std::make_shared<State>(
      std::move(environment), std::move(scheduler), std::move(textures))));
}
Sessions::~Sessions() { state_->detach(); }
void Sessions::accept_request_sequence(const RequestEnvelope &request) {
  state_->accept_request_sequence(request);
}
void Sessions::dispatch(DecodedRequest request, ReplyCallback reply) {
  state_->dispatch(std::move(request), std::move(reply));
}
void Sessions::listen(EventSink sink) { state_->listen(std::move(sink)); }
void Sessions::cancel_events() { state_->cancel_events(); }
void Sessions::detach() noexcept { state_->detach(); }
std::size_t Sessions::session_count() const {
  state_->require_owner();
  return state_->sessions.size();
}

} // namespace citizen_sdk::flutter
