#include "sdk.h"

#ifdef __cplusplus
extern "C" {
#endif
int32_t citizensdk_store_generation(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,uint8_t*);
int32_t citizensdk_store_generations(const citizensdk_store_v1_t*,const citizensdk_host_wallet_key_ref_v1_t*,uint64_t,uint64_t*);
int32_t citizensdk_store_object(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,const citizensdk_bytes_view_t*,const citizensdk_mutable_bytes_view_t*,uint64_t*,uint8_t*);
#ifdef __cplusplus
}
#endif

// 校验桌面绑定输入并定义可公开的宿主错误。 / Check the desktop binding input and define the host error that can be made public.

#ifndef INPUT_HPP
#define INPUT_HPP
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

// 表示钱包公开身份、硬件密封对象及可清零的敏感缓冲区。 / Indicates the public identity of the wallet, the hardware sealed object and the sensitive buffer that can be cleared.

#ifndef SECRET_HPP
#define SECRET_HPP

#include <array>
#include <cstddef>
#include <cstdint>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>
#include <openssl/crypto.h>

namespace citizen_sdk {
// 仅保存身份、公开材料及硬件密封对象；不承载明文账户秘密。 / Only keep identity, public materials and hardware sealed objects; do not carry clear account secrets.
struct WalletKey final {
  uint32_t wallet_index{};
  std::array<uint8_t, 16> generation{};
};
struct VaultObject final {
  std::vector<uint8_t> public_blob, private_blob, name, auth_salt;
  std::string key_name;
};

void secure_zero(void *memory, std::size_t size) noexcept;

class SensitiveBytes final {
public:
  SensitiveBytes() = default;
  explicit SensitiveBytes(std::size_t size);
  SensitiveBytes(const uint8_t *bytes, std::size_t size);
  SensitiveBytes(const SensitiveBytes &) = delete;
  SensitiveBytes &operator=(const SensitiveBytes &) = delete;
  SensitiveBytes(SensitiveBytes &&other) noexcept;
  SensitiveBytes &operator=(SensitiveBytes &&other) noexcept;
  ~SensitiveBytes();

  uint8_t *data() noexcept { return bytes_.data(); }
  const uint8_t *data() const noexcept { return bytes_.data(); }
  std::size_t size() const noexcept { return bytes_.size(); }
  bool empty() const noexcept { return bytes_.empty(); }
  void clear() noexcept;

private:
  std::vector<uint8_t> bytes_;
};

inline void secure_zero(void *memory, std::size_t size) noexcept {
  if (memory != nullptr && size != 0) {
    OPENSSL_cleanse(memory, size);
  }
}

inline SensitiveBytes::SensitiveBytes(std::size_t size) : bytes_(size, 0) {}

inline SensitiveBytes::SensitiveBytes(const uint8_t *bytes,
                                        std::size_t size) {
  if (size == 0)
    return;
  if (bytes == nullptr) {
    throw std::invalid_argument("CitizenSDK sensitive input is null");
  }
  bytes_.assign(bytes, bytes + size);
}

inline SensitiveBytes::SensitiveBytes(SensitiveBytes &&other) noexcept
    : bytes_(std::move(other.bytes_)) {
  other.clear();
}

inline SensitiveBytes &
SensitiveBytes::operator=(SensitiveBytes &&other) noexcept {
  if (this != &other) {
    clear();
    bytes_ = std::move(other.bytes_);
    other.clear();
  }
  return *this;
}

inline SensitiveBytes::~SensitiveBytes() { clear(); }

inline void SensitiveBytes::clear() noexcept {
  secure_zero(bytes_.data(), bytes_.size());
  bytes_.clear();
  // shrink_to_fit 不保证 noexcept；交换操作可以释放已经清零的内存，避免在析构路径执行可能抛异常的操作。
  // shrink_to_fit is not a noexcept contract. Swapping releases the already
  // cleansed allocation without a throwing operation on the destruction path.
  std::vector<uint8_t> empty;
  bytes_.swap(empty);
}

} // namespace citizen_sdk

#endif

// 追踪桌面异步操作和完成接纳，协调请求路由及真实取消。 / Track desktop asynchronous operation and complete acceptance, coordinate request routing and real cancellation.

#ifndef OPERATION_HPP
#define OPERATION_HPP
#include <condition_variable>
#include <exception>
#include <functional>
#include <map>
#include <mutex>
#include <unordered_set>
#include <utility>
#include <vector>

namespace citizen_sdk {

class OperationTracker final {
public:
  bool accept(uint64_t operation_id);
  void finish(uint64_t operation_id) noexcept;
  bool empty() const noexcept;

private:
  mutable std::mutex lock_;
  std::unordered_set<uint64_t> pending_;
};

class RequestRouter final {
public:
  /* 路由在调用 Handler 前转移每个非零结果句柄的所有权。生产 handler 必须 noexcept，并在包括全部失败路径在内的所有路径上恰好释放该句柄一次。 / Routing transfers ownership of every nonzero result handle to Handler
   * before invocation. Production handlers are noexcept and must release that
   * handle exactly once, including every failure path. */
  using Handler = std::function<void(citizensdk_result_handle_t)>;
  using Cancellation = std::function<void()>;
  // 多个无UI资源各自保有终态回调；先分配占位节点，再接纳Core请求。 / Multiple non-UI resources have their own end-state callbacks; assign placeholder nodes first, and then accept Core requests.
  // bind只转移预分配map节点，不在Core接纳后分配内存或丢弃真实请求。 / Bind only transfers pre-assigned map nodes, and does not allocate memory or discard real requests after Core accepts them.
  void prime(Handler handler, Cancellation cancel = {});
  // 只请求各资源真实取消；不会移除终态路由或冒充排空。回调在路由锁外调用。 / Request only actual resource cancellation, without removing terminal-state routes or claiming draining; invoke callbacks outside the routing lock.
  void cancel_all();
  void bind(citizensdk_request_id_t request) noexcept;
  void cancel_primed() noexcept;
  Handler take(const citizensdk_event_t &event);
  bool empty() const noexcept;

private:
  mutable std::mutex lock_;
  // key=0仅表示当前尚未接纳的预约；真实Core请求编号永不为0。 / Key=0 only indicates the reservation that has not been accepted at present; the real Core request number is never 0.
  struct Callbacks {
    Handler handler;
    Cancellation cancel;
  };
  std::map<citizensdk_request_id_t, Callbacks> routes_;
};

// 串行化 Core 已受理请求、但尚未向提交者返回请求身份的短暂窗口。Core 专用派发线程在此等待，以保留回调线程归属，不借助有界事件缓冲区。测试可以通过此内部合同驱动任意数量的等待者；生产环境中，每个 SDK 实例只有一个 Core 派发等待者。
// Serializes the short interval in which Core has accepted a request but has
// not yet returned its identity to the submitter. Core's dedicated dispatch
// thread waits here, preserving callback-thread affinity without a bounded
// event buffer. Tests can drive arbitrarily many waiters through this internal
// contract; production has one Core dispatch waiter per SDK instance.
class CompletionAdmission final {
public:
  void begin();
  void publish_route() noexcept;
  void await_route(citizensdk_request_id_t request) noexcept;
  bool idle() const noexcept;

private:
  mutable std::mutex lock_;
  std::condition_variable ready_;
  bool in_progress_{false};
};

inline bool OperationTracker::accept(uint64_t operation_id) {
  if (operation_id == 0)
    return false;
  std::lock_guard<std::mutex> guard(lock_);
  return pending_.insert(operation_id).second;
}

inline void OperationTracker::finish(uint64_t operation_id) noexcept {
  std::lock_guard<std::mutex> guard(lock_);
  pending_.erase(operation_id);
}

inline bool OperationTracker::empty() const noexcept {
  std::lock_guard<std::mutex> guard(lock_);
  return pending_.empty();
}

inline void RequestRouter::prime(Handler handler, Cancellation cancel) {
  require(static_cast<bool>(handler), CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK private request route is invalid");
  std::lock_guard<std::mutex> guard(lock_);
  require(routes_.find(0) == routes_.end(), CITIZENSDK_ERROR_CONFLICT,
          "CitizenSDK private admission is already occupied");
  // 唯一可能分配的节点在调用Core前建立；已有资源继续保有各自回调。 / The only node that can be assigned is established before calling Core; existing resources continue to keep their respective callbacks.
  routes_.emplace(0, Callbacks{std::move(handler), std::move(cancel)});
}

inline void RequestRouter::bind(citizensdk_request_id_t request) noexcept {
  try {
    std::lock_guard<std::mutex> guard(lock_);
    auto reserved = routes_.extract(0);
    if (request == 0 || reserved.empty() || !reserved.mapped().handler ||
        routes_.find(request) != routes_.end())
      std::terminate();
    reserved.key() = request;
    if (!routes_.insert(std::move(reserved)).inserted)
      std::terminate();
  } catch (...) {
    std::terminate();
  }
}

inline void RequestRouter::cancel_primed() noexcept {
  try {
    // 捕获对象析构可能回到Host；必须在释放路由锁后销毁预约。 / Capture object deconstruction may return to Host; the reservation must be destroyed after releasing the routing lock.
    decltype(routes_)::node_type reserved;
    {
      std::lock_guard<std::mutex> guard(lock_);
      reserved = routes_.extract(0);
      if (reserved.empty())
        std::terminate();
    }
  } catch (...) {
    std::terminate();
  }
}

inline void RequestRouter::cancel_all() {
  std::vector<Cancellation> cancellations;
  {
    std::lock_guard<std::mutex> guard(lock_);
    cancellations.reserve(routes_.size());
    for (const auto &entry : routes_) {
      if (entry.second.cancel)
        cancellations.push_back(entry.second.cancel);
    }
  }
  std::exception_ptr first;
  for (const auto &cancel : cancellations) {
    try {
      cancel();
    } catch (...) {
      if (!first)
        first = std::current_exception();
    }
  }
  if (first)
    std::rethrow_exception(first);
}

inline RequestRouter::Handler
RequestRouter::take(const citizensdk_event_t &event) {
  if (event.event_type != CITIZENSDK_EVENT_REQUEST_COMPLETED ||
      event.request_id == 0)
    return {};
  decltype(routes_)::node_type completed;
  {
    std::lock_guard<std::mutex> guard(lock_);
    completed = routes_.extract(event.request_id);
  }
  Handler handler;
  if (!completed.empty())
    handler.swap(completed.mapped().handler);
  // handler与取消闭包的析构都在锁外；回调重入不会释放别的请求。 / Destroy handlers and cancellation closures outside the lock; reentrant callbacks must not release another request.
  return handler;
}

inline bool RequestRouter::empty() const noexcept {
  std::lock_guard<std::mutex> guard(lock_);
  return routes_.empty();
}

inline void CompletionAdmission::begin() {
  std::lock_guard<std::mutex> guard(lock_);
  require(!in_progress_, CITIZENSDK_ERROR_INTEGRITY,
          "CitizenSDK completion admission is already occupied");
  in_progress_ = true;
}

inline void CompletionAdmission::publish_route() noexcept {
  try {
    {
      std::lock_guard<std::mutex> guard(lock_);
      if (!in_progress_)
        std::terminate();
      in_progress_ = false;
    }
    ready_.notify_all();
  } catch (...) {
    std::terminate();
  }
}

inline void CompletionAdmission::await_route(citizensdk_request_id_t) noexcept {
  try {
    std::unique_lock<std::mutex> guard(lock_);
    ready_.wait(guard, [&] { return !in_progress_; });
  } catch (...) {
    std::terminate();
  }
}

inline bool CompletionAdmission::idle() const noexcept {
  try {
    std::lock_guard<std::mutex> guard(lock_);
    return !in_progress_;
  } catch (...) {
    std::terminate();
  }
}

} // namespace citizen_sdk

#endif

// 以共用SQLite适配连接Rust存储，封装平台金库记录访问。 / Connect to Rust storage through the shared SQLite adapter and encapsulate access to platform-vault records.

#ifndef SQLITE_HPP
#define SQLITE_HPP
#include <algorithm>
#include <array>
#include <chrono>
#include <thread>
#include <filesystem>
#include <limits>
#include <memory>
#include <mutex>
#include <optional>
#include <sqlite3.h>
#include <string>
#include <vector>

namespace citizen_sdk {
// 两桌面端共用的SQLite C适配；Owner仅保留平台文件权限/VFS和连接锁。 / SQLite C adaptation shared by the two desktops; Owner only retains platform file permissions/VFS and connection locks.
template <class Owner, class Error> class Database final {
public:
  explicit Database(std::filesystem::path directory, bool secure = false)
      : directory_(std::move(directory)), secure_(secure) {}
  citizensdk_store_v1_t config() noexcept {
    return {sizeof(citizensdk_store_v1_t),
            CITIZENSDK_ABI_VERSION,
            this,
            run,
            execute,
            query,
            begin,
            end,
            wal};
  }
  void close() noexcept {
    std::lock_guard<std::mutex> guard(lock_);
    owner_.reset();
  }

private:
  struct Statement {
    sqlite3_stmt *value{};
    ~Statement() {
      if (value)
        sqlite3_finalize(value);
    }
  };
  static Database &self(void *p) {
    if (!p)
      throw Error(CITIZENSDK_ERROR_INVALID_ARGUMENT, "SQLite context missing");
    return *static_cast<Database *>(p);
  }
  template <class F> static citizensdk_error_code_t protect(F f) noexcept {
    try {
      return f();
    } catch (const Error &e) {
      return e.code();
    } catch (...) {
      return CITIZENSDK_ERROR_INTERNAL;
    }
  }
  static void check(bool value) {
    if (!value)
      throw Error(CITIZENSDK_ERROR_STORAGE, "SQLite resource failed");
  }
  static void prepare(Database &db, citizensdk_bytes_view_t sql,
                      const citizensdk_sql_value_t *values, uint64_t count,
                      Statement &stmt) {
    check(db.active_ && sql.data && sql.len > 0 && sql.len <= 65536 &&
          count <= 16 && (count == 0 || values));
    std::string text(reinterpret_cast<const char *>(sql.data),
                     static_cast<size_t>(sql.len));
    check(text.find('\0') == std::string::npos);
    const char *tail = nullptr;
    check(sqlite3_prepare_v2(db.active_, text.c_str(),
                             static_cast<int>(text.size() + 1), &stmt.value,
                             &tail) == SQLITE_OK &&
          stmt.value);
    check(tail && *tail == '\0' &&
          sqlite3_bind_parameter_count(stmt.value) == static_cast<int>(count));
    for (uint64_t i = 0; i < count; ++i) {
      const auto &v = values[i];
      check(v.reserved == 0);
      int code = SQLITE_ERROR;
      switch (v.kind) {
      case 0:
        code = sqlite3_bind_null(stmt.value, static_cast<int>(i + 1));
        break;
      case 1:
        code =
            sqlite3_bind_int64(stmt.value, static_cast<int>(i + 1), v.integer);
        break;
      case 2:
      case 3:
        check(v.bytes.len <= 33554432 && (v.bytes.len == 0 || v.bytes.data));
        if (v.kind == 2)
          code = sqlite3_bind_text(
              stmt.value, static_cast<int>(i + 1),
              v.bytes.len ? reinterpret_cast<const char *>(v.bytes.data) : "",
              static_cast<int>(v.bytes.len), SQLITE_TRANSIENT);
        else if (v.bytes.len == 0)
          code = sqlite3_bind_zeroblob(stmt.value, static_cast<int>(i + 1), 0);
        else
          code = sqlite3_bind_blob(stmt.value, static_cast<int>(i + 1),
                                   v.bytes.data, static_cast<int>(v.bytes.len),
                                   SQLITE_TRANSIENT);
        break;
      default:
        break;
      }
      check(code == SQLITE_OK);
    }
  }
  static citizensdk_error_code_t run(void *p, citizensdk_store_job_t job,
                                     void *context) noexcept {
    return protect([&] {
      auto &db = self(p);
      if (!job)
        return CITIZENSDK_ERROR_INVALID_ARGUMENT;
      std::lock_guard<std::mutex> guard(db.lock_);
      if (db.failed_)
        return CITIZENSDK_ERROR_STORAGE;
      if (!db.owner_)
        db.owner_ = std::make_unique<Owner>(
            db.directory_,
            db.secure_ ? "secure-state.sqlite3" : "public-state.sqlite3");
      return db.owner_->run([&](sqlite3 *connection) {
        db.active_ = connection;
        struct Reset {
          sqlite3 *&p;
          ~Reset() { p = nullptr; }
        } reset{db.active_};
        const auto code = job(context);
        if (sqlite3_get_autocommit(connection) == 0) {
          db.failed_ = true;
          db.owner_->close();
          return CITIZENSDK_ERROR_STORAGE;
        }
        return code;
      });
    });
  }
  static citizensdk_error_code_t execute(void *p, citizensdk_bytes_view_t sql,
                                         const citizensdk_sql_value_t *values,
                                         uint64_t count,
                                         uint64_t *changes) noexcept {
    return protect([&] {
      auto &db = self(p);
      check(changes);
      Statement stmt;
      prepare(db, sql, values, count, stmt);
      int code;
      do {
        code = sqlite3_step(stmt.value);
      } while (code == SQLITE_ROW);
      check(code == SQLITE_DONE);
      *changes = static_cast<uint64_t>(sqlite3_changes64(db.active_));
      return CITIZENSDK_OK;
    });
  }
  static citizensdk_error_code_t
  query(void *p, citizensdk_bytes_view_t sql,
        const citizensdk_sql_value_t *values, uint64_t count, uint64_t maximum,
        uint64_t budget, citizensdk_store_row_t row, void *context) noexcept {
    return protect([&] {
      auto &db = self(p);
      check(row && maximum <= 65537 && budget <= 33554432);
      Statement stmt;
      prepare(db, sql, values, count, stmt);
      uint64_t rows = 0;
      int code;
      while ((code = sqlite3_step(stmt.value)) == SQLITE_ROW) {
        check(++rows <= maximum);
        uint64_t remaining = budget;
        const int n = sqlite3_column_count(stmt.value);
        check(n >= 0 && n <= 64);
        std::vector<citizensdk_sql_value_t> cells(static_cast<size_t>(n));
        for (int i = 0; i < n; ++i) {
          auto &v = cells[static_cast<size_t>(i)];
          switch (sqlite3_column_type(stmt.value, i)) {
          case SQLITE_NULL:
            v.kind = 0;
            break;
          case SQLITE_INTEGER:
            v.kind = 1;
            v.integer = sqlite3_column_int64(stmt.value, i);
            break;
          case SQLITE_TEXT:
          case SQLITE_BLOB: {
            v.kind = sqlite3_column_type(stmt.value, i) == SQLITE_TEXT ? 2 : 3;
            const int size = sqlite3_column_bytes(stmt.value, i);
            check(size >= 0 && static_cast<uint64_t>(size) <= remaining);
            remaining -= static_cast<uint64_t>(size);
            v.bytes = {static_cast<const uint8_t *>(
                           sqlite3_column_blob(stmt.value, i)),
                       static_cast<uint64_t>(size)};
            check(size == 0 || v.bytes.data);
            break;
          }
          default:
            check(false);
          }
        }
        const auto result = row(context, cells.data(), cells.size());
        if (result != CITIZENSDK_OK)
          return result;
      }
      check(code == SQLITE_DONE);
      return CITIZENSDK_OK;
    });
  }
  static citizensdk_error_code_t command(Database &db, const char *sql) {
    check(db.active_);
    check(sqlite3_exec(db.active_, sql, nullptr, nullptr, nullptr) ==
          SQLITE_OK);
    return CITIZENSDK_OK;
  }
  static citizensdk_error_code_t begin(void *p) noexcept {
    return protect([&] { return command(self(p), "BEGIN IMMEDIATE"); });
  }
  static citizensdk_error_code_t end(void *p, uint8_t commit) noexcept {
    return protect([&] {
      auto &db = self(p);
      check(commit <= 1);
      if (commit)
        db.owner_->check();
      return command(db, commit ? "COMMIT" : "ROLLBACK");
    });
  }
  static citizensdk_error_code_t wal(void *p) noexcept {
    return protect([&] {
      auto &db = self(p);
      check(db.active_);
      int budget = 0;
      {
        Statement stmt;
        check(sqlite3_prepare_v2(db.active_, "PRAGMA busy_timeout", -1, &stmt.value, nullptr) == SQLITE_OK);
        check(sqlite3_step(stmt.value) == SQLITE_ROW);
        budget = sqlite3_column_int(stmt.value, 0);
        check(budget >= 0 && sqlite3_step(stmt.value) == SQLITE_DONE);
      }
      struct Restore {
        sqlite3 *database;
        int timeout;
        ~Restore() { sqlite3_busy_timeout(database, timeout); }
      } restore{db.active_, budget};
      const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(budget);
      // 每次退出尝试都先释放statement；仅WAL切换的BUSY使用剩余等待预算。 / Each exit attempt releases the statement first; only the BUSY switched by WAL uses the remaining waiting budget.
      for (;;) {
        const auto remaining = std::max<int64_t>(0, std::chrono::duration_cast<std::chrono::milliseconds>(
            deadline - std::chrono::steady_clock::now()).count());
        check(sqlite3_busy_timeout(db.active_, static_cast<int>(remaining)) == SQLITE_OK);
        int code;
        {
          Statement stmt;
          code = sqlite3_prepare_v2(db.active_, "PRAGMA journal_mode=WAL", -1, &stmt.value, nullptr);
          if (code == SQLITE_OK) {
            code = sqlite3_step(stmt.value);
            check(code != SQLITE_DONE);
            if (code == SQLITE_ROW) {
              const auto *mode = sqlite3_column_text(stmt.value, 0);
              check(mode && std::string(reinterpret_cast<const char *>(mode)) == "wal");
              code = sqlite3_step(stmt.value);
            }
          }
        }
        if (code == SQLITE_DONE) return CITIZENSDK_OK;
        check((code & 0xff) == SQLITE_BUSY && sqlite3_get_autocommit(db.active_) != 0 &&
              std::chrono::steady_clock::now() < deadline);
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
      }
    });
  }
  std::filesystem::path directory_;
  std::mutex lock_;
  std::unique_ptr<Owner> owner_;
  sqlite3 *active_{};
  bool failed_{};
  bool secure_{};
};

// 平台硬件金库的薄客户端：只组装POD/缓冲，所有状态规则由同一Rust Store执行。 / Thin client for the platform hardware vault: assemble only POD values and buffers; the same Rust Store enforces all state rules.
class VaultStore {
public:
  explicit VaultStore(citizensdk_store_v1_t resource) : resource_(resource) {}
  bool ensure_generation(const WalletKey &key,
                         const std::array<uint8_t, 16> &op) {
    return generation(1, key, op);
  }
  bool is_generation_active(const WalletKey &key) {
    return generation(2, key, {});
  }
  bool generation_owned_by(const WalletKey &key,
                           const std::array<uint8_t, 16> &op) {
    return generation(3, key, op);
  }
  void retire_generation(const WalletKey &key,
                         const std::array<uint8_t, 16> &op) {
    (void)generation(4, key, op);
  }
  bool has_any_wallet_key(uint32_t index) {
    WalletKey key{};
    key.wallet_index = index;
    return generation(5, key, {});
  }
  std::vector<WalletKey> vault_generations() {
    std::vector<citizensdk_host_wallet_key_ref_v1_t> values(65536);
    uint64_t count = 0;
    check(citizensdk_store_generations(&resource_, values.data(), values.size(),
                                       &count));
    require(count <= values.size(), CITIZENSDK_ERROR_INTEGRITY,
            "vault generation count differs");
    std::vector<WalletKey> keys;
    keys.reserve(static_cast<size_t>(count));
    for (size_t i = 0; i < static_cast<size_t>(count); ++i) {
      WalletKey key{};
      key.wallet_index = values[i].wallet_index;
      std::copy(std::begin(values[i].generation.bytes),
                std::end(values[i].generation.bytes), key.generation.begin());
      keys.push_back(key);
    }
    return keys;
  }
  std::optional<VaultObject> load_vault_object(const WalletKey &key) {
    auto ref = reference(key);
    std::array<Bytes, 5> data{Bytes(43), Bytes(8192), Bytes(8192), Bytes(1024),
                              Bytes(16)};
    citizensdk_mutable_bytes_view_t fields[5]{};
    uint64_t sizes[5]{};
    for (size_t i = 0; i < 5; ++i)
      fields[i] = {data[i].data(), data[i].size()};
    uint8_t found = 0;
    check(citizensdk_store_object(&resource_, 1, &ref, nullptr, nullptr, fields,
                                  sizes, &found));
    if (!found)
      return {};
    for (size_t i = 0; i < 5; ++i) {
      require(sizes[i] <= data[i].size(), CITIZENSDK_ERROR_INTEGRITY,
              "vault object output differs");
      data[i].resize(static_cast<size_t>(sizes[i]));
    }
    VaultObject object;
    object.key_name = std::string(data[0].begin(), data[0].end());
    object.public_blob = std::move(data[1]);
    object.private_blob = std::move(data[2]);
    object.name = std::move(data[3]);
    object.auth_salt = std::move(data[4]);
    return object;
  }
  void store_vault_object_if_owned(const WalletKey &key,
                                   const std::array<uint8_t, 16> &operation,
                                   const VaultObject &object) {
    (void)object_call(2, key, operation, &object);
  }
  bool vault_object_is_active(const WalletKey &key, const VaultObject &object) {
    return object_call(3, key, {}, &object);
  }
  void delete_vault_object(const WalletKey &key) {
    (void)object_call(4, key, {}, nullptr);
  }

private:
  static void check(int32_t code) {
    require(code == CITIZENSDK_OK, code, "Rust secure store operation failed");
  }
  static citizensdk_host_wallet_key_ref_v1_t reference(const WalletKey &key) {
    citizensdk_host_wallet_key_ref_v1_t ref{};
    ref.struct_size = sizeof(ref);
    ref.abi_version = CITIZENSDK_ABI_VERSION;
    ref.wallet_index = key.wallet_index;
    std::copy(key.generation.begin(), key.generation.end(),
              ref.generation.bytes);
    return ref;
  }
  bool generation(uint32_t action, const WalletKey &key,
                  const std::array<uint8_t, 16> &operation) {
    auto ref = reference(key);
    citizensdk_host_id128_t op{};
    std::copy(operation.begin(), operation.end(), op.bytes);
    uint8_t value = 0;
    check(citizensdk_store_generation(&resource_, action, &ref, &op, &value));
    return value != 0;
  }
  bool object_call(uint32_t action, const WalletKey &key,
                   const std::array<uint8_t, 16> &operation,
                   const VaultObject *object) {
    auto ref = reference(key);
    citizensdk_host_id128_t op{};
    std::copy(operation.begin(), operation.end(), op.bytes);
    citizensdk_bytes_view_t fields[5]{};
    if (object) {
      fields[0] = {reinterpret_cast<const uint8_t *>(object->key_name.data()),
                   object->key_name.size()};
      fields[1] = {object->public_blob.data(), object->public_blob.size()};
      fields[2] = {object->private_blob.data(), object->private_blob.size()};
      fields[3] = {object->name.data(), object->name.size()};
      fields[4] = {object->auth_salt.data(), object->auth_salt.size()};
    }
    uint8_t found = 0;
    check(citizensdk_store_object(&resource_, action, &ref, &op,
                                  object ? fields : nullptr, nullptr, nullptr,
                                  &found));
    return found != 0;
  }
  citizensdk_store_v1_t resource_;
};

} // namespace citizen_sdk
#endif

// 定义桌面Core宿主配置和凭据挑战，传递实际资源与模块选择。 / Define desktop Core host configuration and credentials challenges, and pass on actual resources and module selection.

#ifndef ENVIRONMENT_HPP
#define ENVIRONMENT_HPP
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

// 声明Linux随包链资产的持有和读取接口。 / Declare the holding and reading interface of Linux package chain assets.

#ifndef LINUX_HOST_HPP
#define LINUX_HOST_HPP

#include <filesystem>

namespace citizen_sdk::linux {

struct Assets final {
  Bytes network_config;

  static Assets load(const std::filesystem::path &root,const std::string &country);
};

}  // namespace citizen_sdk::linux

#endif

// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

#ifndef LINUX_SECURITY_HPP
#define LINUX_SECURITY_HPP


// 定义TPM2能力、密钥操作及稳定错误分类接口。 / Define TPM2 capability, key operation and stable error classification interface.


#include <array>
#include <cstdint>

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

// 声明Linux SQLite连接、文件安全及同步资源回调接口。 / Declare the Linux SQLite connection, file security and synchronous resource callback interface.

#ifndef LINUX_SQLITE_HPP
#define LINUX_SQLITE_HPP

#include <filesystem>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <type_traits>
#include <vector>
#include <sqlite3.h>

namespace citizen_sdk::linux {

class OpenAtSQLiteVfs;

class SQLiteStore {
 public:
  class Statement final {
   public:
    Statement(sqlite3 *database, const char *sql);
    Statement(const Statement &) = delete;
    Statement &operator=(const Statement &) = delete;
    ~Statement();
    sqlite3_stmt *get() const noexcept { return statement_; }
    void bind(int index, int64_t value);
    void bind(int index, const std::string &value);
    void bind(int index, const Bytes &value);
    bool step_row_or_done();
    void step_done();
    int64_t integer(int column, int64_t minimum, int64_t maximum) const;
    std::string text(int column, int maximum) const;
    Bytes bytes(int column, int maximum) const;

   private:
    sqlite3_stmt *statement_{};
  };

  SQLiteStore(const std::filesystem::path &directory, const char *file_name);
  SQLiteStore(const SQLiteStore &) = delete;
  SQLiteStore &operator=(const SQLiteStore &) = delete;
  virtual ~SQLiteStore();

  void close() noexcept;
  // 同步资源入口复用既有VFS、权限检查及连接锁。 / Synchronized resource entrance reuses the existing VFS, permission check and connection lock.
  template<class F> auto run(F f)->decltype(f(static_cast<sqlite3*>(nullptr))){return read(f);}
  void check(){enforce_file_permissions();}

 protected:
  template <typename Function>
  auto read(Function function) -> decltype(function(static_cast<sqlite3 *>(nullptr))) {
    std::lock_guard<std::recursive_mutex> guard(lock_);
    if (database_ == nullptr) {
      throw HostError(CITIZENSDK_ERROR_STORAGE, "CitizenSDK state store is closed");
    }
    enforce_file_permissions();
    return function(database_);
  }

  template <typename Function>
  auto transaction(Function function) -> decltype(function(static_cast<sqlite3 *>(nullptr))) {
    using Result = decltype(function(static_cast<sqlite3 *>(nullptr)));
    static_assert(!std::is_void_v<Result> &&
                      std::is_nothrow_move_constructible_v<Result>,
                  "CitizenSDK transaction results must move without throwing");
    return read([&](sqlite3 *database) {
      execute(database, "BEGIN IMMEDIATE");
      try {
        auto value = function(database);
        // 所有可能失败的安全检查都在仍可回滚时执行，COMMIT 是最后一步，因此不能因随后附带权限检查失败，将已经提交的变更报告为拒绝。
        // Every fallible security check runs while rollback is still
        // possible. COMMIT is the final operation, so a committed mutation is
        // never subsequently reported as rejected merely because a companion
        // permission check failed.
        enforce_file_permissions();
        execute(database, "COMMIT");
        return value;
      } catch (...) {
        try { execute(database, "ROLLBACK"); } catch (...) {}
        try { enforce_file_permissions(); } catch (...) {}
        throw;
      }
    });
  }

  static void execute(sqlite3 *database, const char *sql);

 private:
  static int open_private_directory(const std::filesystem::path &directory);
  void enforce_file_permissions();
  std::recursive_mutex lock_;
  sqlite3 *database_{};
  int directory_fd_{-1};
  std::string file_name_;
  std::unique_ptr<OpenAtSQLiteVfs> vfs_;
};

}  // namespace citizen_sdk::linux

#endif

// 定义Linux相机帧、预览像素、灯光和二维码捕获资源接口。 / Define Linux camera frame, preview pixel, lighting and QR code capture resource interfaces.

#ifndef LINUX_CAMERA_HPP
#define LINUX_CAMERA_HPP
#include <cstdint>
#include <cstddef>
#include <functional>
#include <memory>
#include <string>
#include <vector>
namespace citizen_sdk::linux {
// 相机输出同帧RGBA8与识别用亮度；不创建预览窗口、不解释QR协议。 / The camera outputs the same frame RGBA8 and recognition brightness; does not create a preview window and does not interpret the QR protocol.
struct QrFrame final {
  uint32_t width{};
  uint32_t height{};
  uint32_t rotation_degrees{};
  std::vector<uint8_t> luminance;
  std::vector<uint8_t> rgba;
};
// 只做平台像素格式/行跨度投影；识别继续由同一ZXing实现，不在此解析二维码。 / Only do platform pixel format/row span projection; recognition continues to be realized by the same ZXing, and the QR code is not resolved here.
QrFrame copy_qr_frame(const uint8_t *data, std::size_t size, uint32_t width,
                      uint32_t height, int64_t stride, bool bgrx);
class QrCamera final {
 public:
  using Frame = std::function<void(QrFrame)>;
  using Failure = std::function<void(citizensdk_error_code_t, std::string)>;
  QrCamera(Frame frame, Failure failure);
  QrCamera(const QrCamera &) = delete;
  QrCamera &operator=(const QrCamera &) = delete;
  ~QrCamera();
  void start();
  // 只对当前实际设备查询/设置torch；不支持时返回事实，不伪造成功。 / Only query/set torch for the current actual device; return the fact when it is not supported, and do not fake success.
  citizensdk_error_code_t set_torch(bool enabled) noexcept;
  // 必须在 SDK 清理 worker 调用：停止真实采集、等待回调和线程排空后返回。 / Call only on the SDK cleanup worker: stop actual capture and return only after callbacks and threads drain.
  void stop() noexcept;
 private:
  struct Impl;
  std::unique_ptr<Impl> impl_;
};

// 采集资源仅协调平台设备与真实回调；不包含窗口、布局、App文案或第二二维码算法。 / The collection of resources only coordinates the platform device with the real callback; it does not include windows, layouts, App copywriting or the second QR code algorithm.
class QrCapture final : public std::enable_shared_from_this<QrCapture> {
 public:
  struct Device {
    std::function<void()> start;
    std::function<void()> stop; // 不抛异常，返回时设备线程与回调必须已排空。 / Do not throw; device threads and callbacks must have drained before return.
    std::function<citizensdk_error_code_t(bool)> torch;
  };
  using Factory = std::function<Device(QrCamera::Frame, QrCamera::Failure)>;
  using Terminal = std::function<void(uint64_t)>;
  QrCapture(citizensdk_handle_t sdk, uint64_t resource_id, uint32_t purpose,
            citizensdk_qr_capture_callbacks_v1_t callbacks, std::shared_ptr<void> owner, Terminal terminal);
  QrCapture(citizensdk_handle_t sdk, uint64_t resource_id, uint32_t purpose,
            citizensdk_qr_capture_callbacks_v1_t callbacks, std::shared_ptr<void> owner, Terminal terminal, Factory factory);
  ~QrCapture();
  void start();
  citizensdk_error_code_t control(uint64_t operation_id, uint32_t action, uint8_t enabled);
  void request_close() noexcept;
  bool closed() const noexcept;
 private:
  struct Impl;
  std::unique_ptr<Impl> impl_;
  void run() noexcept;
  void receive(uint64_t generation, QrFrame frame) noexcept;
  void fail(uint64_t generation, citizensdk_error_code_t code) noexcept;
};
// 有限平台解码：只用OS图像解码器和同一ZXing/Core，不创建临时目录或第二协议实现。 / Limited platform decoding: only use the OS image decoder and the same ZXing/Core, and do not create a temporary directory or a second protocol implementation.
QrFrame decode_qr_image_pixels(citizensdk_bytes_view_t encoded);
std::vector<uint8_t> decode_qr_image_documents(citizensdk_handle_t sdk,
                                             citizensdk_bytes_view_t encoded, uint32_t purpose);
}  // namespace citizen_sdk::linux
#endif

// 声明共用桌面宿主及二维码捕获、窗口父级和平台资源接口。 / Declare shared desktop host and QR code capture, window parent and platform resource interface.

#ifndef HOST_HPP
#define HOST_HPP

#include <condition_variable>
#include <filesystem>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>

namespace citizen_sdk::linux {

class QrCapture;

// 宿主GTK对象的短期强引用仅在捕获的宿主线程创建/归还；不绘制SDK界面。 / The short-term strong reference of the host GTK object is only created/returned in the captured host thread; the SDK interface is not drawn.
class GtkParentLease final {
public:
  GtkParentLease() = default;
  GtkParentLease(void *window, std::thread::id ui_thread) noexcept;
  GtkParentLease(const GtkParentLease &) = delete;
  GtkParentLease &operator=(const GtkParentLease &) = delete;
  GtkParentLease(GtkParentLease &&other) noexcept;
  GtkParentLease &operator=(GtkParentLease &&other) noexcept;
  ~GtkParentLease();

  void *get() const noexcept { return window_; }
  explicit operator bool() const noexcept { return window_ != nullptr; }

private:
  void clear() noexcept;
  void *window_{};
  std::thread::id ui_thread_{};
};

// 宿主对象只以GWeakRef保存，宿主销毁窗口时自动失效；短期提升不改变宿主所有权。 / The host object is only saved in GWeakRef, and it automatically expires when the host destroys the window; short-term promotion does not change the ownership of the host.
class GtkParentRef final {
public:
  GtkParentRef(void *window, std::thread::id ui_thread);
  GtkParentRef(const GtkParentRef &) = delete;
  GtkParentRef &operator=(const GtkParentRef &) = delete;
  ~GtkParentRef();

  citizensdk_error_code_t set(void *window) noexcept;
  GtkParentLease acquire() const noexcept;
  bool on_ui_thread() const noexcept;

private:
  struct Impl;
  std::unique_ptr<Impl> impl_;
  std::thread::id ui_thread_;
};

class Host final : public std::enable_shared_from_this<Host> {
public:
  Host(std::filesystem::path storage_root, std::string country_code,
       std::vector<uint8_t> network_config, bool isolated_storage,
       std::string application_id,
       void *parent, uint32_t modules);
  Host(const Host &) = delete;
  Host &operator=(const Host &) = delete;
  ~Host();

  citizensdk_error_code_t create_sdk(citizensdk_handle_t *out_sdk);
  uint32_t modules() const noexcept { return modules_; }
  citizensdk_handle_t sdk() const noexcept;
  citizensdk_handle_t public_sdk() const noexcept;
  citizensdk_error_code_t
  set_event_callback(citizensdk_event_callback_t callback, void *context);
  citizensdk_error_code_t set_parent_window(void *parent) noexcept;
  GtkParentLease acquire_parent_window() const noexcept;
  citizensdk_host_vault_availability_t vault_availability() noexcept;
  citizensdk_error_code_t close();
  citizensdk_error_code_t
  set_credential_provider(const citizensdk_credential_provider_v1_t *provider);
  citizensdk_error_code_t
  respond_credential(uint64_t host_operation_id,
                     citizensdk_bytes_view_t credential);
  citizensdk_error_code_t cancel_credential(uint64_t host_operation_id);

  citizensdk_error_code_t
  open_qr_capture(uint32_t purpose,
                  const citizensdk_qr_capture_callbacks_v1_t &,
                  uint64_t *out_resource);
  citizensdk_error_code_t control_qr_capture(uint64_t resource,
                                             uint64_t operation,
                                             uint32_t action, uint8_t enabled);
  Bytes decode_qr_image(citizensdk_bytes_view_t encoded, uint32_t purpose);

  RequestRouter &private_requests() noexcept { return private_requests_; }
  citizensdk_error_code_t submit_private(
      const std::function<citizensdk_error_code_t(citizensdk_request_id_t *)>
          &accept,
      RequestRouter::Handler handler, citizensdk_request_id_t *out_request,
      RequestRouter::Cancellation cancel = {});

  bool has_any_wallet_key(uint32_t wallet_index);
  void
  vault_authorize_add_accounts(uint64_t host_operation_id, const WalletKey &key,
                               const std::array<uint8_t, 16> &operation_id);
  void vault_ensure(uint64_t host_operation_id, const WalletKey &key,
                    const std::array<uint8_t, 16> &operation_id);
  bool vault_has(const WalletKey &key);
  Bytes vault_wrap(uint64_t host_operation_id, const WalletKey &key,
                   const std::array<uint8_t, 16> &operation_id,
                   const uint8_t plaintext_dek[32]);
  void vault_unwrap(uint64_t host_operation_id, const WalletKey &key,
                    const Bytes &wrapped_dek, uint8_t plaintext_dek_out[32]);
  void vault_retire(const WalletKey &key,
                    const std::array<uint8_t, 16> &operation_id);

private:
  struct CaptureOwner;
  void close_qr_captures();
  std::map<uint64_t, std::shared_ptr<QrCapture>> captures_;
  uint64_t next_capture_{1};
  bool capture_ids_exhausted_{};
  static void receive_core_event(void *context,
                                 const citizensdk_event_t *event) noexcept;
  void dispatch_core_event(const citizensdk_event_t &event) noexcept;
  void dispatch_routed_event(const citizensdk_event_t &event) noexcept;

  void configure_vtables() noexcept;
  class ServiceLease final {
  public:
    explicit ServiceLease(Host &host) : host_(host) {
      std::lock_guard<std::recursive_mutex> guard(host_.call_lock_);
      require(!host_.services_retired_, CITIZENSDK_ERROR_INVALID_STATE,
              "CitizenSDK Host services are retired");
      host_.begin_service();
    }
    ServiceLease(const ServiceLease &) = delete;
    ServiceLease &operator=(const ServiceLease &) = delete;
    ~ServiceLease() { host_.finish_service(); }

  private:
    Host &host_;
  };
  template <typename Function>
  auto service_call(Function function) -> decltype(function()) {
    // 短租约保护Host资源生命周期；凭据等待不持有Host锁， / Short-term lease protects Host resources lifecycle; credentials wait without holding Host lock,
    // 允许宿主异步回包、查询状态和发起真实取消/关闭。 / Allow the host to return packets asynchronously, query the status and initiate real cancellation/closure.
    ServiceLease lease(*this);
    return function();
  }

  std::thread::id ui_thread_;
  GtkParentRef parent_window_;
  std::string country_code_;
  std::vector<uint8_t> network_config_;
  std::string scope_, key_namespace_;
  std::shared_ptr<uint64_t> storage_lease_;
  const uint32_t modules_;
  std::unique_ptr<citizen_sdk::Database<SQLiteStore, HostError>> database_;
  std::unique_ptr<citizen_sdk::Database<SQLiteStore, HostError>>
      secure_database_;
  std::unique_ptr<VaultStore> metadata_;
  std::unique_ptr<SecretVault> vault_;

  citizensdk_host_secret_vault_v1_t vault_vtable_{};

  mutable std::recursive_mutex call_lock_;
  mutable std::mutex callback_lock_;
  std::condition_variable callback_idle_;
  citizensdk_event_callback_t public_callback_{};
  void *public_callback_context_{};
  std::thread::id callback_thread_{};
  uint32_t callbacks_active_{};
  RequestRouter private_requests_;
  std::mutex private_submit_lock_;
  CompletionAdmission completion_admission_;
  // 真实Host直接拥有服务租约与单调关闭状态。 / The real host directly owns the service lease and the monotonous shutdown status.
  void begin_service();
  void finish_service() noexcept;
  bool begin_service_close();
  void cancel_service_close(bool teardown_started) noexcept;
  void commit_service_closed() noexcept;
  enum class ServiceState { kOpen, kClosing, kClosed };
  std::mutex service_lock_;
  ServiceState service_state_{ServiceState::kOpen};
  uint64_t service_count_{};
  bool service_close_active_{false};
  citizensdk_handle_t sdk_{};
  bool capability_subscribed_{false};
  bool callback_installed_{false};
  bool callback_update_in_progress_{false};
  bool create_in_progress_{false};
  bool close_in_progress_{false};
  bool teardown_started_{false};
  bool services_retired_{false};
};

} // namespace citizen_sdk::linux

#endif

#ifndef CITIZENSDK_CHECK
// 安全读取Linux安装包内精确命名的链资产，拒绝链接和路径替换。 / Securely read the precisely named chain assets in the Linux installation package, and reject links and path replacements.

#include <cerrno>
#include <algorithm>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

namespace citizen_sdk::linux {
namespace {

class UniqueFd final {
 public:
  explicit UniqueFd(int value = -1) noexcept : value_(value) {}
  UniqueFd(const UniqueFd &) = delete;
  UniqueFd &operator=(const UniqueFd &) = delete;
  ~UniqueFd() {
    if (value_ >= 0) ::close(value_);
  }
  int get() const noexcept { return value_; }
  int release() noexcept {
    const int result = value_;
    value_ = -1;
    return result;
  }
  void reset(int value = -1) noexcept {
    if (value_ >= 0) ::close(value_);
    value_ = value;
  }

 private:
  int value_;
};

int open_directory_no_follow(const std::filesystem::path &path) {
  require(path.is_absolute(), CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK asset root must be absolute");
  UniqueFd current(::open("/", O_RDONLY | O_DIRECTORY | O_CLOEXEC));
  if (current.get() < 0) {
    throw HostError(CITIZENSDK_ERROR_STORAGE,
                    "CitizenSDK could not open the asset filesystem root");
  }
  for (const auto &part : path) {
    const std::string name = part.string();
    if (name.empty() || name == "/") continue;
    if (name == "." || name == "..") {
      throw HostError(CITIZENSDK_ERROR_INVALID_ARGUMENT,
                      "CitizenSDK asset path contains a forbidden component");
    }
    UniqueFd next(::openat(current.get(), name.c_str(),
                           O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
    if (next.get() < 0) {
      throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                      "CitizenSDK asset path is missing or not a real directory");
    }
    current.reset(next.release());
  }
  return current.release();
}

Bytes read_asset(int directory, const char *name) {
  UniqueFd file(::openat(directory, name,
                         O_RDONLY | O_CLOEXEC | O_NOFOLLOW));
  if (file.get() < 0) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK packaged chain asset is missing");
  }
  struct stat status {};
  if (::fstat(file.get(), &status) != 0 || !S_ISREG(status.st_mode) ||
      status.st_size <= 0 ||
      static_cast<uint64_t>(status.st_size) > input_limits::kMaximumAssetBytes) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK packaged chain asset is malformed");
  }
  Bytes bytes(static_cast<std::size_t>(status.st_size));
  std::size_t offset = 0;
  while (offset < bytes.size()) {
    const ssize_t count = ::read(file.get(), bytes.data() + offset,
                                 bytes.size() - offset);
    if (count < 0 && errno == EINTR) continue;
    if (count <= 0) {
      throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                      "CitizenSDK packaged chain asset was truncated");
    }
    offset += static_cast<std::size_t>(count);
  }
  return bytes;
}

}  // namespace

Assets Assets::load(const std::filesystem::path &root,const std::string &country) {
  require(country.size()==2 && std::all_of(country.begin(),country.end(),[](char c){return c>='A'&&c<='Z';}),CITIZENSDK_ERROR_INVALID_ARGUMENT,"Invalid country code");
  auto code=country;for(char &c:code)c=static_cast<char>(c+32);
  UniqueFd directory(open_directory_no_follow(root));
  const auto name="citizenchain-"+code+".json";
  return {read_asset(directory.get(),name.c_str())};
}

}  // namespace citizen_sdk::linux

// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

// 协调Linux安全存储、TPM和用户授权，按准确代际执行机密操作。 / Coordinate Linux security storage, TPM and user authorization, and perform confidential operations according to accurate generation.

namespace citizen_sdk::linux {

SecretVault::SecretVault(VaultStore &secure_store)
    : secure_store_(secure_store) {}

citizensdk_host_vault_availability_t SecretVault::availability() const noexcept {
  const TpmAvailability tpm = tpm_.availability();
  if (tpm == TpmAvailability::kUnsupported) {
    return CITIZENSDK_HOST_VAULT_UNSUPPORTED;
  }
  if (tpm == TpmAvailability::kUnavailable) {
    return CITIZENSDK_HOST_VAULT_UNAVAILABLE;
  }
  if (!user_auth_.available()) {
    return CITIZENSDK_HOST_VAULT_NO_STRONG_USER_AUTHENTICATION;
  }
  return CITIZENSDK_HOST_VAULT_AVAILABLE;
}

// 不持有代际锁等待用户；认证前后重新核对同一代际，退休时绝不恢复钥。 / Do not hold an intergenerational lock to wait for the user; recheck the same intergeneration before and after authentication, and never restore the key when retiring.
void SecretVault::authorize_add_accounts(uint64_t host_operation_id, const WalletKey &key,
    const std::array<uint8_t, 16> &operation_id) {
  require(host_operation_id != 0 && std::any_of(operation_id.begin(), operation_id.end(),
      [](uint8_t value) { return value != 0; }), CITIZENSDK_ERROR_INVALID_ARGUMENT, "追加认证身份无效");
  require(operations_.accept(host_operation_id), CITIZENSDK_ERROR_CONFLICT, "追加认证操作重复");
  try {
    require(has_wallet_kek(key), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet key is unavailable");
    const auto code = user_auth_.authorize_add_accounts(host_operation_id);
    require(code == CITIZENSDK_OK, code, "账户追加认证未完成");
    require(has_wallet_kek(key), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet key changed during authentication");
    operations_.finish(host_operation_id);
  } catch (...) { operations_.finish(host_operation_id); throw; }
}

void SecretVault::ensure_wallet_kek(
    uint64_t host_operation_id, const WalletKey &key, const std::array<uint8_t, 16> &operation_id) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  require(key.wallet_index == 0, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "only CitizenSDK wallet index 0 is supported");
  if (availability() != CITIZENSDK_HOST_VAULT_AVAILABLE) {
    throw HostError(CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED,
                    "TPM 2.0 and a credential provider are required");
  }
  if (!secure_store_.ensure_generation(key, operation_id)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet generation is retired or owned by another operation");
  }
  if (const auto existing = secure_store_.load_vault_object(key)) {
    (void)tpm_.validate_key(*existing);
    if (!secure_store_.generation_owned_by(key, operation_id) ||
        !secure_store_.vault_object_is_active(key, *existing)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object is no longer owned by provisioning");
    }
    return;
  }
  AuthenticationResult authentication = user_auth_.create_vault_password(host_operation_id);
  if (authentication.code != CITIZENSDK_OK) {
    throw HostError(authentication.code,
                    "CitizenSDK device-vault password creation was cancelled");
  }
  if (!secure_store_.generation_owned_by(key, operation_id)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet generation was retired while authenticating");
  }
  VaultObject object = tpm_.create_key(authentication.password);
  authentication.password.clear();
  secure_store_.store_vault_object_if_owned(key, operation_id, object);
}

bool SecretVault::has_any_wallet_key(uint32_t wallet_index) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  return secure_store_.has_any_wallet_key(wallet_index);
}

bool SecretVault::has_wallet_kek(const WalletKey &key) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  if (!secure_store_.is_generation_active(key)) return false;
  const auto object = secure_store_.load_vault_object(key);
  if (!object) return false;
  if (!secure_store_.vault_object_is_active(key, *object)) return false;
  return tpm_.validate_key(*object);
}

Bytes SecretVault::wrap_dek(
    uint64_t host_operation_id, const WalletKey &key, const std::array<uint8_t, 16> &operation_id,
    const uint8_t plaintext_dek[32]) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  require(plaintext_dek != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "wallet DEK must be an exact Rust-owned 32-byte view");
  // 使用既有钥；缺失或退休时失败，不重新认证创建另一把钥。 / Use the existing key; fail when missing or retired, and create another key without re-authentication.
  (void)host_operation_id;
  require(key.wallet_index == 0 &&
              std::any_of(operation_id.begin(), operation_id.end(), [](uint8_t value) { return value != 0; }),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "wallet vault identity is invalid");
  if (!secure_store_.is_generation_active(key)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet generation is not active");
  }
  const auto object = secure_store_.load_vault_object(key);
  if (!object) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet TPM object is unavailable");
  }
  if (!secure_store_.vault_object_is_active(key, *object)) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "wallet TPM object is no longer active");
  }
  require(tpm_.validate_key(*object), CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM key is unavailable");
  Bytes wrapped = tpm_.encrypt_dek(*object, plaintext_dek);
  require(secure_store_.vault_object_is_active(key, *object),
          CITIZENSDK_ERROR_KEY_INVALIDATED, "wallet TPM object was retired while wrapping");
  return wrapped;
}

void SecretVault::unwrap_dek(uint64_t host_operation_id, const WalletKey &key,
                             const Bytes &wrapped_dek,
                             uint8_t plaintext_dek_out[32]) {
  require(plaintext_dek_out != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "wallet DEK output must be an exact Rust-owned 32-byte view");
  if (!operations_.accept(host_operation_id)) {
    throw HostError(CITIZENSDK_ERROR_CONFLICT,
                    "duplicate vault operation identity");
  }
  try {
    std::lock_guard<std::recursive_mutex> guard(generation_lock_);
    if (!secure_store_.is_generation_active(key)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet generation is retired");
    }
    const auto object = secure_store_.load_vault_object(key);
    if (!object) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object is unavailable");
    }
    AuthenticationResult authentication = user_auth_.unlock_vault_password(host_operation_id);
    if (authentication.code != CITIZENSDK_OK) {
      throw HostError(authentication.code,
                      "CitizenSDK device-vault unlock was cancelled");
    }
    // 宿主凭据等待期间可能发生退休或替换；取得字节后必须重新核对 / Host credentials may be retired or replaced while waiting; must be rechecked after obtaining bytes.
    // 持久墓碑及准确TPM对象身份，不能用已失效代际的凭据继续解密。 / Long-lasting tombstone and accurate TPM object identity cannot continue to decrypt with invalid intergenerational credentials.
    if (!secure_store_.vault_object_is_active(key, *object)) {
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object was retired while authenticating");
    }
    tpm_.decrypt_dek(*object, wrapped_dek, authentication.password,
                     plaintext_dek_out);
    authentication.password.clear();
    if (!secure_store_.vault_object_is_active(key, *object)) {
      secure_zero(plaintext_dek_out, 32);
      throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                      "wallet TPM object was retired while decrypting");
    }
    operations_.finish(host_operation_id);
  } catch (...) {
    secure_zero(plaintext_dek_out, 32);
    operations_.finish(host_operation_id);
    throw;
  }
}

void SecretVault::retire_wallet_kek(
    const WalletKey &key, const std::array<uint8_t, 16> &operation_id) {
  std::lock_guard<std::recursive_mutex> guard(generation_lock_);
  // 墓碑是不可逆提交点。随后才移除 TPM 物理 blob，因此崩溃绝不能复活该代际。
  // The tombstone is the irreversible commit point. Physical TPM blobs are
  // removed only afterwards, so a crash can never resurrect the generation.
  secure_store_.retire_generation(key, operation_id);
  secure_store_.delete_vault_object(key);
}

bool SecretVault::idle() const noexcept { return operations_.empty() && user_auth_.idle(); }

citizensdk_error_code_t SecretVault::set_credential_provider(
    const citizensdk_credential_provider_v1_t *provider) {
  return user_auth_.configure(provider);
}
citizensdk_error_code_t SecretVault::respond_credential(
    uint64_t host_operation_id, citizensdk_bytes_view_t credential) {
  return user_auth_.respond(host_operation_id, credential);
}
citizensdk_error_code_t SecretVault::cancel_credential(uint64_t host_operation_id) {
  return user_auth_.cancel(host_operation_id);
}
void SecretVault::cancel_credentials() {
  user_auth_.cancel_all();
}

}  // namespace citizen_sdk::linux

// 调用TPM2系统接口管理硬件密钥、加密会话及OAEP封装。 / Call the TPM2 system interface to manage hardware keys, encryption sessions and OAEP packaging.


#include <algorithm>
#include <cstring>
#include <memory>
#include <utility>
#include <vector>
#include <openssl/evp.h>
#include <openssl/rand.h>
#include <sys/stat.h>
#include <tss2/tss2_esys.h>
#include <tss2/tss2_mu.h>
#include <tss2/tss2_rc.h>
#include <tss2/tss2_tcti_device.h>

namespace citizen_sdk::linux {

TpmErrorMapping map_tpm2_error(uint32_t response,
                              citizensdk_error_code_t mapped) noexcept {
  if (response == TSS2_RC_SUCCESS) return {CITIZENSDK_OK, false};

  // TPM2-TSS 4.1.3在tss2_common.h中以16..23为位定义层。 只有原始的TPM和资源管理器转发的TPM响应携带TPM 格式一选择器。 ESAPI/SYS/MU/TCTI/RESMGR错误属于不同的 数字域，即使它们的低位类似于TPM响应。
  // TPM2-TSS 4.1.3 defines the layer in bits 16..23 in tss2_common.h.
  // Only raw TPM and resource-manager-forwarded TPM responses carry TPM
  // format-one selectors. ESAPI/SYS/MU/TCTI/RESMGR errors belong to different
  // numeric domains, even when their low bits resemble a TPM response.
  const TSS2_RC layer = response & TSS2_RC_LAYER_MASK;
  if (layer != TSS2_TPM_RC_LAYER && layer != TSS2_RESMGR_TPM_RC_LAYER) {
    return {mapped, false};
  }
  TPM2_RC base = response & ~TSS2_RC_LAYER_MASK;
  if ((base & UINT32_C(0xffff0000)) != 0) return {mapped, false};
  if ((base & TPM2_RC_FMT1) != 0) {
    // Tss2_tpm2_types.h对外的句柄/会话/参数选择器进行编码 六位格式一错误编号。 保留格式位本身。
    // tss2_tpm2_types.h encodes the handle/session/parameter selectors outside
    // the six-bit format-one error number. Preserve the format bit itself.
    base &= static_cast<TPM2_RC>(TPM2_RC_FMT1 | UINT32_C(0x3f));
  }
  if (base == TPM2_RC_BAD_AUTH || base == TPM2_RC_AUTH_FAIL) {
    return {CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED, false};
  }
  if (base == TPM2_RC_LOCKOUT) {
    return {CITIZENSDK_ERROR_UNAVAILABLE, true};
  }
  if (base == TPM2_RC_HANDLE || base == TPM2_RC_REFERENCE_H0) {
    return {CITIZENSDK_ERROR_KEY_INVALIDATED, false};
  }
  return {mapped, false};
}

namespace {

template <typename Function>
class ScopeExit final {
 public:
  explicit ScopeExit(Function function) : function_(std::move(function)) {}
  ScopeExit(const ScopeExit &) = delete;
  ~ScopeExit() noexcept { function_(); }
 private:
  Function function_;
};

template <typename Function>
ScopeExit<Function> on_exit(Function function) {
  return ScopeExit<Function>(std::move(function));
}

struct EsysDeleter final {
  template <typename T> void operator()(T *value) const noexcept { Esys_Free(value); }
};
template <typename T> using EsysPointer = std::unique_ptr<T, EsysDeleter>;

class EsysHandle final {
 public:
  EsysHandle() = default;
  EsysHandle(ESYS_CONTEXT *context, ESYS_TR handle)
      : context_(context), handle_(handle) {}
  EsysHandle(const EsysHandle &) = delete;
  EsysHandle &operator=(const EsysHandle &) = delete;
  EsysHandle(EsysHandle &&other) noexcept
      : context_(other.context_), handle_(other.handle_) { other.handle_ = ESYS_TR_NONE; }
  ~EsysHandle() { if (handle_ != ESYS_TR_NONE) Esys_FlushContext(context_, handle_); }
  ESYS_TR get() const noexcept { return handle_; }
  ESYS_TR release() noexcept { const ESYS_TR value = handle_; handle_ = ESYS_TR_NONE; return value; }
 private:
  ESYS_CONTEXT *context_{};
  ESYS_TR handle_{ESYS_TR_NONE};
};

class TpmContext final {
 public:
  TpmContext() {
    const char *device = nullptr;
    struct stat status {};
    if (::lstat("/dev/tpmrm0", &status) == 0 && S_ISCHR(status.st_mode)) {
      device = "/dev/tpmrm0";
    } else if (::lstat("/dev/tpm0", &status) == 0 && S_ISCHR(status.st_mode)) {
      device = "/dev/tpm0";
    } else {
      throw HostError(CITIZENSDK_ERROR_UNSUPPORTED,
                      "TPM 2.0 device is not present");
    }
    std::size_t bytes = 0;
    TSS2_RC code = Tss2_Tcti_Device_Init(nullptr, &bytes, device);
    if (code != TSS2_RC_SUCCESS || bytes == 0) {
      throw HostError(CITIZENSDK_ERROR_UNAVAILABLE,
                      "TPM 2.0 device transport is unavailable");
    }
    storage_.resize(bytes);
    tcti_ = reinterpret_cast<TSS2_TCTI_CONTEXT *>(storage_.data());
    code = Tss2_Tcti_Device_Init(tcti_, &bytes, device);
    if (code != TSS2_RC_SUCCESS) {
      tcti_ = nullptr;
      throw HostError(CITIZENSDK_ERROR_UNAVAILABLE,
                      "TPM 2.0 device transport initialization failed");
    }
    tcti_initialized_ = true;
    if (Esys_Initialize(&esys_, tcti_, nullptr) != TSS2_RC_SUCCESS) {
      if (esys_ != nullptr) Esys_Finalize(&esys_);
      esys_ = nullptr;
      Tss2_Tcti_Finalize(tcti_);
      tcti_initialized_ = false;
      tcti_ = nullptr;
      throw HostError(CITIZENSDK_ERROR_UNAVAILABLE,
                      "TPM 2.0 ESAPI initialization failed");
    }
    esys_initialized_ = true;
  }
  TpmContext(const TpmContext &) = delete;
  TpmContext &operator=(const TpmContext &) = delete;
  ~TpmContext() {
    if (esys_initialized_) Esys_Finalize(&esys_);
    if (tcti_initialized_) Tss2_Tcti_Finalize(tcti_);
    secure_zero(storage_.data(), storage_.size());
  }
  ESYS_CONTEXT *get() const noexcept { return esys_; }

 private:
  std::vector<uint8_t> storage_;
  TSS2_TCTI_CONTEXT *tcti_{};
  ESYS_CONTEXT *esys_{};
  bool tcti_initialized_{false};
  bool esys_initialized_{false};
};

void check(TSS2_RC code, citizensdk_error_code_t mapped, const char *message) {
  if (code == TSS2_RC_SUCCESS) return;
  const TpmErrorMapping result = map_tpm2_error(code, mapped);
  throw HostError(result.code, result.dictionary_attack_lockout
                                  ? "TPM dictionary-attack lockout is active"
                                  : message);
}

TPM2B_PUBLIC primary_template() {
  TPM2B_PUBLIC value{};
  value.publicArea.type = TPM2_ALG_RSA;
  value.publicArea.nameAlg = TPM2_ALG_SHA256;
  value.publicArea.objectAttributes =
      TPMA_OBJECT_RESTRICTED | TPMA_OBJECT_DECRYPT | TPMA_OBJECT_FIXEDTPM |
      TPMA_OBJECT_FIXEDPARENT | TPMA_OBJECT_SENSITIVEDATAORIGIN |
      TPMA_OBJECT_USERWITHAUTH;
  value.publicArea.parameters.rsaDetail.symmetric.algorithm = TPM2_ALG_AES;
  value.publicArea.parameters.rsaDetail.symmetric.keyBits.aes = 128;
  value.publicArea.parameters.rsaDetail.symmetric.mode.aes = TPM2_ALG_CFB;
  value.publicArea.parameters.rsaDetail.scheme.scheme = TPM2_ALG_NULL;
  value.publicArea.parameters.rsaDetail.keyBits = 2048;
  value.publicArea.parameters.rsaDetail.exponent = 0;
  return value;
}

TPM2B_PUBLIC child_template() {
  TPM2B_PUBLIC value{};
  value.publicArea.type = TPM2_ALG_RSA;
  value.publicArea.nameAlg = TPM2_ALG_SHA256;
  value.publicArea.objectAttributes =
      TPMA_OBJECT_DECRYPT | TPMA_OBJECT_FIXEDTPM | TPMA_OBJECT_FIXEDPARENT |
      TPMA_OBJECT_SENSITIVEDATAORIGIN | TPMA_OBJECT_USERWITHAUTH;
  value.publicArea.parameters.rsaDetail.symmetric.algorithm = TPM2_ALG_NULL;
  value.publicArea.parameters.rsaDetail.scheme.scheme = TPM2_ALG_NULL;
  value.publicArea.parameters.rsaDetail.keyBits = 2048;
  value.publicArea.parameters.rsaDetail.exponent = 0;
  return value;
}

void validate_public_template(const TPM2B_PUBLIC &actual,
                              const TPM2B_PUBLIC &expected,
                              bool require_unique,
                              citizensdk_error_code_t code,
                              const char *message) {
  const TPMT_PUBLIC &value = actual.publicArea;
  const TPMT_PUBLIC &contract = expected.publicArea;
  require(actual.size > 0 && actual.size <= sizeof(actual.publicArea) &&
              value.type == contract.type &&
              value.nameAlg == contract.nameAlg &&
              value.objectAttributes == contract.objectAttributes &&
              value.authPolicy.size == 0 &&
              value.parameters.rsaDetail.symmetric.algorithm ==
                  contract.parameters.rsaDetail.symmetric.algorithm &&
              value.parameters.rsaDetail.symmetric.keyBits.aes ==
                  contract.parameters.rsaDetail.symmetric.keyBits.aes &&
              value.parameters.rsaDetail.symmetric.mode.aes ==
                  contract.parameters.rsaDetail.symmetric.mode.aes &&
              value.parameters.rsaDetail.scheme.scheme ==
                  contract.parameters.rsaDetail.scheme.scheme &&
              value.parameters.rsaDetail.keyBits ==
                  contract.parameters.rsaDetail.keyBits &&
              value.parameters.rsaDetail.exponent ==
                  contract.parameters.rsaDetail.exponent &&
              value.unique.rsa.size <= sizeof(value.unique.rsa.buffer) &&
              (!require_unique || value.unique.rsa.size == 256),
          code, message);
}

uint32_t read_tpm_property(ESYS_CONTEXT *context, uint32_t property) {
  TPMS_CAPABILITY_DATA *capability = nullptr;
  TPMI_YES_NO more = TPM2_NO;
  const TSS2_RC result = Esys_GetCapability(
      context, ESYS_TR_NONE, ESYS_TR_NONE, ESYS_TR_NONE,
      TPM2_CAP_TPM_PROPERTIES, property, 1, &more, &capability);
  EsysPointer<TPMS_CAPABILITY_DATA> owner(capability);
  check(result, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM security properties could not be queried");
  require(capability != nullptr &&
              capability->data.tpmProperties.count == 1 &&
              capability->data.tpmProperties.count <=
                  sizeof(capability->data.tpmProperties.tpmProperty) /
                      sizeof(capability->data.tpmProperties.tpmProperty[0]) &&
              capability->data.tpmProperties.tpmProperty[0].property == property,
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM security property response is malformed");
  return capability->data.tpmProperties.tpmProperty[0].value;
}

void require_tpm_security_state(ESYS_CONTEXT *context) {
  // TPM 2.0 Library Specification 中的 TPMA_PERMANENT.ownerAuthSet（第 0 位）。CitizenSDK 创建临时 primary 时刻意使用空的 owner 授权；因此平台管理的非空 owner auth 无法满足此 Host 实现，绝不能报告就绪。
  // TPM 2.0 Library Specification, TPMA_PERMANENT.ownerAuthSet (bit 0).
  // CitizenSDK deliberately uses an empty owner authorization when creating
  // its transient primary. A platform-managed non-empty owner auth therefore
  // cannot satisfy this Host implementation and must not be reported ready.
  constexpr uint32_t kOwnerAuthSet = uint32_t{1} << 0;
  // TPM 2.0库规范，TPMA_PERMANENT.inLockout（位9）。 / TPM 2.0 Library Specification, TPMA_PERMANENT.inLockout (bit 9).
  constexpr uint32_t kPermanentInLockout = uint32_t{1} << 9;
  // TPM 2.0库规范，TPMA_STARTUP_CLEAR.shEnable（位1）。 / TPM 2.0 Library Specification, TPMA_STARTUP_CLEAR.shEnable (bit 1).
  constexpr uint32_t kStorageHierarchyEnabled = uint32_t{1} << 1;
  const uint32_t permanent = read_tpm_property(context, TPM2_PT_PERMANENT);
  const uint32_t startup_clear =
      read_tpm_property(context, TPM2_PT_STARTUP_CLEAR);
  const uint32_t failures = read_tpm_property(context, TPM2_PT_LOCKOUT_COUNTER);
  const uint32_t maximum = read_tpm_property(context, TPM2_PT_MAX_AUTH_FAIL);
  const uint32_t interval = read_tpm_property(context, TPM2_PT_LOCKOUT_INTERVAL);
  const uint32_t recovery = read_tpm_property(context, TPM2_PT_LOCKOUT_RECOVERY);
  require((permanent & kOwnerAuthSet) == 0 &&
              (permanent & kPermanentInLockout) == 0 &&
              (startup_clear & kStorageHierarchyEnabled) != 0 && maximum > 0 &&
              failures < maximum && interval > 0 && recovery > 0,
          CITIZENSDK_ERROR_UNAVAILABLE,
          "TPM owner authorization, storage hierarchy, or dictionary-attack state is incompatible");

  const TPM2B_PUBLIC primary = primary_template();
  TPMT_PUBLIC_PARMS primary_parameters{};
  primary_parameters.type = TPM2_ALG_RSA;
  primary_parameters.parameters.rsaDetail =
      primary.publicArea.parameters.rsaDetail;
  check(Esys_TestParms(context, ESYS_TR_NONE, ESYS_TR_NONE, ESYS_TR_NONE,
                       &primary_parameters),
        CITIZENSDK_ERROR_UNSUPPORTED,
        "TPM does not support the required RSA-2048/AES-128-CFB primary");

  const TPM2B_PUBLIC child = child_template();
  TPMT_PUBLIC_PARMS oaep_parameters{};
  oaep_parameters.type = TPM2_ALG_RSA;
  oaep_parameters.parameters.rsaDetail =
      child.publicArea.parameters.rsaDetail;
  oaep_parameters.parameters.rsaDetail.scheme.scheme = TPM2_ALG_OAEP;
  oaep_parameters.parameters.rsaDetail.scheme.details.oaep.hashAlg =
      TPM2_ALG_SHA256;
  check(Esys_TestParms(context, ESYS_TR_NONE, ESYS_TR_NONE, ESYS_TR_NONE,
                       &oaep_parameters),
        CITIZENSDK_ERROR_UNSUPPORTED,
        "TPM does not support the required RSA-2048/OAEP-SHA256 wrapping parameters");
}

ESYS_TR create_primary(ESYS_CONTEXT *context) {
  TPM2B_SENSITIVE_CREATE sensitive{};
  TPM2B_PUBLIC public_area = primary_template();
  TPM2B_DATA outside{};
  TPML_PCR_SELECTION pcr{};
  ESYS_TR handle = ESYS_TR_NONE;
  TPM2B_PUBLIC *created_public = nullptr;
  TPM2B_CREATION_DATA *creation = nullptr;
  TPM2B_DIGEST *hash = nullptr;
  TPMT_TK_CREATION *ticket = nullptr;
  // owner 授权刻意为空，此处 ESYS_TR_PASSWORD 不携带密码或钱包材料。每个携带子对象认证或秘密参数的命令，都使用下面带盐且加密的 HMAC 会话。
  // Owner authorization is deliberately empty. ESYS_TR_PASSWORD here carries
  // no password or wallet material; every command that carries child auth or
  // secret parameters uses the salted encrypted HMAC session below.
  const TSS2_RC code = Esys_CreatePrimary(
      context, ESYS_TR_RH_OWNER, ESYS_TR_PASSWORD, ESYS_TR_NONE, ESYS_TR_NONE,
      &sensitive, &public_area, &outside, &pcr, &handle, &created_public,
      &creation, &hash, &ticket);
  EsysPointer<TPM2B_PUBLIC> created_public_owner(created_public);
  EsysPointer<TPM2B_CREATION_DATA> creation_owner(creation);
  EsysPointer<TPM2B_DIGEST> hash_owner(hash);
  EsysPointer<TPMT_TK_CREATION> ticket_owner(ticket);
  EsysHandle handle_owner(context, handle);
  check(code,
        CITIZENSDK_ERROR_UNAVAILABLE, "TPM primary-key creation failed");
  require(handle != ESYS_TR_NONE && created_public != nullptr &&
              created_public->size > 0 &&
              created_public->size <= sizeof(created_public->publicArea) &&
              creation != nullptr && hash != nullptr && ticket != nullptr,
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM primary-key creation returned incomplete output");
  validate_public_template(*created_public, public_area, true,
                           CITIZENSDK_ERROR_INTEGRITY,
                           "TPM primary-key template differs from contract");
  return handle_owner.release();
}

ESYS_TR start_encrypted_session(ESYS_CONTEXT *context, ESYS_TR primary) {
  TPM2B_NONCE nonce{};
  nonce.size = 32;
  if (RAND_bytes(nonce.buffer, static_cast<int>(nonce.size)) != 1) {
    throw HostError(CITIZENSDK_ERROR_INTERNAL,
                    "CitizenSDK session nonce generation failed");
  }
  TPMT_SYM_DEF symmetric{};
  symmetric.algorithm = TPM2_ALG_AES;
  symmetric.keyBits.aes = 128;
  symmetric.mode.aes = TPM2_ALG_CFB;
  ESYS_TR session = ESYS_TR_NONE;
  const TSS2_RC start_code = Esys_StartAuthSession(context, primary,
                              ESYS_TR_NONE, ESYS_TR_NONE,
                              ESYS_TR_NONE, ESYS_TR_NONE, &nonce,
                              TPM2_SE_HMAC, &symmetric, TPM2_ALG_SHA256,
                              &session);
  EsysHandle session_owner(context, session);
  check(start_code,
        CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM encrypted authorization session could not start");
  require(session != ESYS_TR_NONE, CITIZENSDK_ERROR_INTEGRITY,
          "TPM encrypted authorization session returned no handle");
  check(Esys_TRSess_SetAttributes(
            context, session,
            TPMA_SESSION_CONTINUESESSION | TPMA_SESSION_DECRYPT |
                TPMA_SESSION_ENCRYPT,
            TPMA_SESSION_CONTINUESESSION | TPMA_SESSION_DECRYPT |
                TPMA_SESSION_ENCRYPT),
        CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM encrypted authorization session could not be configured");
  return session_owner.release();
}

template <typename T>
Bytes marshal(const T &value,
              TSS2_RC (*function)(const T *, uint8_t *, std::size_t,
                                  std::size_t *)) {
  Bytes bytes(sizeof(T) + 16);
  std::size_t offset = 0;
  check(function(&value, bytes.data(), bytes.size(), &offset),
        CITIZENSDK_ERROR_INTERNAL, "TPM object serialization failed");
  bytes.resize(offset);
  return bytes;
}

TPM2B_PUBLIC unmarshal_public(const Bytes &bytes) {
  TPM2B_PUBLIC value{};
  std::size_t offset = 0;
  check(Tss2_MU_TPM2B_PUBLIC_Unmarshal(bytes.data(), bytes.size(), &offset,
                                      &value),
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM public object is malformed");
  require(offset == bytes.size(), CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM public object contains trailing data");
  validate_public_template(value, child_template(), true,
                           CITIZENSDK_ERROR_KEY_INVALIDATED,
                           "TPM wallet-key public template differs from contract");
  return value;
}

TPM2B_PRIVATE unmarshal_private(const Bytes &bytes) {
  TPM2B_PRIVATE value{};
  std::size_t offset = 0;
  check(Tss2_MU_TPM2B_PRIVATE_Unmarshal(bytes.data(), bytes.size(), &offset,
                                       &value),
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM private object is malformed");
  require(offset == bytes.size() && value.size > 0 &&
              value.size <= sizeof(value.buffer),
          CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM private object length or trailing data is invalid");
  return value;
}

ESYS_TR load_child(ESYS_CONTEXT *context, ESYS_TR primary, ESYS_TR session,
                   const VaultObject &object) {
  TPM2B_PUBLIC public_blob = unmarshal_public(object.public_blob);
  TPM2B_PRIVATE private_blob = unmarshal_private(object.private_blob);
  ESYS_TR child = ESYS_TR_NONE;
  const TSS2_RC load_code = Esys_Load(context, primary, session, ESYS_TR_NONE,
                  ESYS_TR_NONE, &private_blob, &public_blob, &child);
  EsysHandle child_owner(context, child);
  check(load_code,
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM wallet key could not be loaded");
  require(child != ESYS_TR_NONE, CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM wallet key load returned no object handle");
  TPM2B_NAME *name = nullptr;
  const TSS2_RC name_code = Esys_TR_GetName(context, child, &name);
  EsysPointer<TPM2B_NAME> name_owner(name);
  check(name_code,
        CITIZENSDK_ERROR_KEY_INVALIDATED, "TPM wallet key name is unavailable");
  require(name != nullptr && name->size > 0 &&
              name->size <= sizeof(name->name),
          CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM wallet key name output is empty");
  const bool equal = name != nullptr && object.name.size() == name->size &&
      std::equal(object.name.begin(), object.name.end(), name->name);
  if (!equal) {
    throw HostError(CITIZENSDK_ERROR_KEY_INVALIDATED,
                    "TPM wallet key identity does not match secure state");
  }
  return child_owner.release();
}

}  // namespace

TpmAvailability Tpm2::availability() const noexcept {
  try {
    TpmContext context;
    // 安全状态检查包括对准确 primary 与 OAEP 参数组合执行 TPM2_TestParms。该命令才是权威就绪探测；只枚举部分或分页算法名称，无法证明所需 RSA 密钥长度、对称模式与 OAEP 哈希组合受支持。
    // Security-state checks include TPM2_TestParms for the exact primary and
    // OAEP parameter sets. That command is the authoritative readiness probe;
    // a partial/paginated algorithm-name enumeration cannot prove support for
    // the required RSA key size, symmetric mode, and OAEP hash combination.
    require_tpm_security_state(context.get());
    return TpmAvailability::kAvailable;
  } catch (const HostError &error) {
    return error.code() == CITIZENSDK_ERROR_UNSUPPORTED
               ? TpmAvailability::kUnsupported
               : TpmAvailability::kUnavailable;
  } catch (...) {
    return TpmAvailability::kUnavailable;
  }
}

SensitiveBytes Tpm2::derive_auth(const SensitiveBytes &password,
                                  const Bytes &salt) {
  require(!password.empty() && salt.size() == 16,
          CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "TPM wallet authentication input is malformed");
  SensitiveBytes auth(32);
  if (PKCS5_PBKDF2_HMAC(
          reinterpret_cast<const char *>(password.data()),
          static_cast<int>(password.size()), salt.data(),
          static_cast<int>(salt.size()), 600000, EVP_sha256(),
          static_cast<int>(auth.size()), auth.data()) != 1) {
    throw HostError(CITIZENSDK_ERROR_INTERNAL,
                    "TPM wallet authentication derivation failed");
  }
  return auth;
}

VaultObject Tpm2::create_key(const SensitiveBytes &password) const {
  Bytes salt(16);
  if (RAND_bytes(salt.data(), static_cast<int>(salt.size())) != 1) {
    throw HostError(CITIZENSDK_ERROR_INTERNAL,
                    "TPM wallet authentication salt generation failed");
  }
  SensitiveBytes auth = derive_auth(password, salt);
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  EsysHandle session(context.get(),
                     start_encrypted_session(context.get(), primary.get()));
  TPM2B_SENSITIVE_CREATE sensitive{};
  auto clear_sensitive = on_exit([&] {
    secure_zero(&sensitive, sizeof(sensitive));
  });
  sensitive.sensitive.userAuth.size = static_cast<uint16_t>(auth.size());
  std::memcpy(sensitive.sensitive.userAuth.buffer, auth.data(), auth.size());
  TPM2B_PUBLIC public_template = child_template();
  TPM2B_DATA outside{};
  TPML_PCR_SELECTION pcr{};
  TPM2B_PRIVATE *private_blob = nullptr;
  TPM2B_PUBLIC *public_blob = nullptr;
  TPM2B_CREATION_DATA *creation = nullptr;
  TPM2B_DIGEST *hash = nullptr;
  TPMT_TK_CREATION *ticket = nullptr;
  const TSS2_RC create_code = Esys_Create(
      context.get(), primary.get(), session.get(), ESYS_TR_NONE,
      ESYS_TR_NONE, &sensitive, &public_template, &outside, &pcr,
      &private_blob, &public_blob, &creation, &hash, &ticket);
  EsysPointer<TPM2B_PRIVATE> private_owner(private_blob);
  EsysPointer<TPM2B_PUBLIC> public_owner(public_blob);
  EsysPointer<TPM2B_CREATION_DATA> creation_owner(creation);
  EsysPointer<TPM2B_DIGEST> hash_owner(hash);
  EsysPointer<TPMT_TK_CREATION> ticket_owner(ticket);
  check(create_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet key creation failed");
  require(private_blob != nullptr && private_blob->size > 0 &&
              private_blob->size <= sizeof(private_blob->buffer) &&
              public_blob != nullptr && public_blob->size > 0 &&
              public_blob->size <= sizeof(public_blob->publicArea) &&
              creation != nullptr && hash != nullptr && ticket != nullptr,
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet key creation returned incomplete output");
  validate_public_template(*public_blob, public_template, true,
                           CITIZENSDK_ERROR_INTEGRITY,
                           "TPM wallet-key template differs from contract");
  const Bytes private_bytes =
      marshal(*private_blob, Tss2_MU_TPM2B_PRIVATE_Marshal);
  const Bytes public_bytes =
      marshal(*public_blob, Tss2_MU_TPM2B_PUBLIC_Marshal);
  ESYS_TR child = ESYS_TR_NONE;
  const TSS2_RC load_code = Esys_Load(
      context.get(), primary.get(), session.get(), ESYS_TR_NONE,
      ESYS_TR_NONE, private_blob, public_blob, &child);
  EsysHandle child_owner(context.get(), child);
  check(load_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet key verification failed");
  require(child != ESYS_TR_NONE, CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet key verification returned no object handle");
  TPM2B_NAME *name = nullptr;
  const TSS2_RC name_code = Esys_TR_GetName(context.get(), child, &name);
  EsysPointer<TPM2B_NAME> name_owner(name);
  check(name_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet key name is unavailable");
  require(name != nullptr && name->size == 34 &&
              name->size <= sizeof(name->name),
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet key name output is not a SHA-256 object name");
  Bytes name_bytes(name->name, name->name + name->size);
  return {public_bytes, private_bytes, name_bytes, salt, {}};
}

bool Tpm2::validate_key(const VaultObject &object) const {
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  EsysHandle session(context.get(),
                     start_encrypted_session(context.get(), primary.get()));
  EsysHandle child(context.get(),
                   load_child(context.get(), primary.get(), session.get(), object));
  return child.get() != ESYS_TR_NONE;
}

Bytes Tpm2::encrypt_dek(const VaultObject &object,
                        const uint8_t plaintext_dek[32]) const {
  require(plaintext_dek != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "TPM plaintext DEK is missing");
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  EsysHandle session(context.get(),
                     start_encrypted_session(context.get(), primary.get()));
  EsysHandle child(context.get(),
                   load_child(context.get(), primary.get(), session.get(), object));
  TPM2B_PUBLIC_KEY_RSA message{};
  auto clear_message = on_exit([&] {
    secure_zero(&message, sizeof(message));
  });
  message.size = 32;
  std::memcpy(message.buffer, plaintext_dek, 32);
  TPMT_RSA_DECRYPT scheme{};
  scheme.scheme = TPM2_ALG_OAEP;
  scheme.details.oaep.hashAlg = TPM2_ALG_SHA256;
  TPM2B_DATA label{};
  TPM2B_PUBLIC_KEY_RSA *cipher = nullptr;
  const TSS2_RC encrypt_code = Esys_RSA_Encrypt(
      context.get(), child.get(), session.get(), ESYS_TR_NONE, ESYS_TR_NONE,
      &message, &scheme, &label, &cipher);
  EsysPointer<TPM2B_PUBLIC_KEY_RSA> cipher_owner(cipher);
  check(encrypt_code, CITIZENSDK_ERROR_UNAVAILABLE,
        "TPM wallet DEK wrapping failed");
  require(cipher != nullptr && cipher->size > 0 &&
              cipher->size <= sizeof(cipher->buffer),
          CITIZENSDK_ERROR_INTEGRITY,
          "TPM wallet DEK wrapping returned malformed output");
  Bytes result(cipher->buffer, cipher->buffer + cipher->size);
  return result;
}

void Tpm2::decrypt_dek(const VaultObject &object, const Bytes &wrapped_dek,
                       const SensitiveBytes &password,
                       uint8_t plaintext_dek_out[32]) const {
  if (plaintext_dek_out != nullptr) secure_zero(plaintext_dek_out, 32);
  require(plaintext_dek_out != nullptr && !wrapped_dek.empty() &&
              wrapped_dek.size() <=
                  sizeof(((TPM2B_PUBLIC_KEY_RSA *)nullptr)->buffer),
          CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "TPM wrapped DEK is malformed");
  SensitiveBytes auth = derive_auth(password, object.auth_salt);
  TpmContext context;
  require_tpm_security_state(context.get());
  EsysHandle primary(context.get(), create_primary(context.get()));
  try {
    EsysHandle session(context.get(),
                       start_encrypted_session(context.get(), primary.get()));
    EsysHandle child(context.get(),
                     load_child(context.get(), primary.get(), session.get(), object));
    TPM2B_AUTH authorization{};
    auto clear_authorization = on_exit([&] {
      secure_zero(&authorization, sizeof(authorization));
    });
    authorization.size = static_cast<uint16_t>(auth.size());
    std::memcpy(authorization.buffer, auth.data(), auth.size());
    check(Esys_TR_SetAuth(context.get(), child.get(), &authorization),
          CITIZENSDK_ERROR_UNAVAILABLE,
          "TPM wallet key authorization could not be installed");
    auto clear_esys_authorization = on_exit([&] {
      TPM2B_AUTH empty{};
      (void)Esys_TR_SetAuth(context.get(), child.get(), &empty);
      secure_zero(&empty, sizeof(empty));
    });
    TPM2B_PUBLIC_KEY_RSA cipher{};
    auto clear_cipher = on_exit([&] { secure_zero(&cipher, sizeof(cipher)); });
    cipher.size = static_cast<uint16_t>(wrapped_dek.size());
    std::memcpy(cipher.buffer, wrapped_dek.data(), wrapped_dek.size());
    TPMT_RSA_DECRYPT scheme{};
    scheme.scheme = TPM2_ALG_OAEP;
    scheme.details.oaep.hashAlg = TPM2_ALG_SHA256;
    TPM2B_DATA label{};
    TPM2B_PUBLIC_KEY_RSA *message = nullptr;
    const TSS2_RC decrypt_code = Esys_RSA_Decrypt(
        context.get(), child.get(), session.get(), ESYS_TR_NONE, ESYS_TR_NONE,
        &cipher, &scheme, &label, &message);
    auto clear_decrypted = on_exit([&] {
      if (message != nullptr) {
        secure_zero(message, sizeof(*message));
        Esys_Free(message);
      }
    });
    check(decrypt_code,
          CITIZENSDK_ERROR_KEY_INVALIDATED,
          "TPM wallet DEK unwrapping failed");
    if (message == nullptr || message->size != 32) {
      throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                      "TPM unwrapped DEK length is invalid");
    }
    std::memcpy(plaintext_dek_out, message->buffer, 32);
  } catch (...) {
    secure_zero(plaintext_dek_out, 32);
    throw;
  }
}

}  // namespace citizen_sdk::linux

// 管理Linux设备凭据和生物认证回调，保持真实完成与取消所有权。 / Manage Linux device credentials and bio-authentication callbacks to maintain true completion and cancel ownership.


#include <chrono>
#include <thread>
#include <gio/gio.h>

namespace citizen_sdk::linux {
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
      if ((!pending_.empty() || !biometric_.empty())) return false;
      provider = provider_;
    }
    // 不能持有callback_lock_：request可能同步回Host回包， / Can't hold callback_lock_: request may be synchronized back to Host back package,
    // 而关闭线程正持Host锁查询idle；反向取锁会相互等待。 / And the closed thread is holding the Host lock to query the idle; the reverse lock will wait for each other.
    return !provider || provider->value.idle(provider->value.context) == 1;
  } catch (...) { return false; }
}

// fprintd只验证当前登录用户的已登记指纹；不登记、不读取模板，也不使用密码代替。 / Fprintd only verifies the registered fingerprints of the current logged-in user; it does not register, does not read the template, and does not use a password instead.
citizensdk_error_code_t UserAuth::authorize_add_accounts(uint64_t host_operation_id) {
  if (host_operation_id == 0) return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  auto cancelled = std::make_shared<std::atomic_bool>(false);
  {
    std::lock_guard<std::mutex> guard(lock_);
    if (!biometric_.emplace(host_operation_id, cancelled).second) return CITIZENSDK_ERROR_CONFLICT;
  }
  struct Registration {
    UserAuth *owner; uint64_t id;
    ~Registration() { std::lock_guard<std::mutex> guard(owner->lock_); owner->biometric_.erase(id); }
  } registration{this, host_operation_id};
  GError *error = nullptr;
  gchar *address = g_dbus_address_get_for_bus_sync(G_BUS_TYPE_SYSTEM, nullptr, &error);
  if (error) g_error_free(error);
  if (!address) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  error = nullptr;
  // 独占连接确保异常退出后Claim随连接释放，不影响其他SDK请求或宿主总线。 / The exclusive connection ensures that the Claim is released with the connection after the abnormal exit, and does not affect other SDK requests or host bus.
  auto *connection = g_dbus_connection_new_for_address_sync(address,
      static_cast<GDBusConnectionFlags>(G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT |
                                       G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION),
      nullptr, nullptr, &error);
  g_free(address);
  if (error) g_error_free(error);
  if (!connection) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  struct Connection {
    GDBusConnection *value;
    ~Connection() { g_dbus_connection_close_sync(value, nullptr, nullptr); g_object_unref(value); }
  } connection_owner{connection};
  auto call = [&](const char *path, const char *interface, const char *method, GVariant *arguments) {
    return g_dbus_connection_call_sync(connection, "net.reactivated.Fprint", path, interface,
        method, arguments, nullptr, G_DBUS_CALL_FLAGS_NONE, 5000, nullptr, nullptr);
  };
  GVariant *device = call("/net/reactivated/Fprint/Manager", "net.reactivated.Fprint.Manager", "GetDefaultDevice", nullptr);
  if (!device) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  const gchar *raw_path = nullptr;
  g_variant_get(device, "(&o)", &raw_path);
  const std::string path(raw_path);
  g_variant_unref(device);
  constexpr const char *interface = "net.reactivated.Fprint.Device";
  GVariant *claimed = call(path.c_str(), interface, "Claim", g_variant_new("(s)", ""));
  if (!claimed) return CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
  g_variant_unref(claimed);
  auto *context = g_main_context_new();
  g_main_context_push_thread_default(context);
  struct Result { bool done{false}; bool matched{false}; } result;
  const guint subscription = g_dbus_connection_signal_subscribe(connection,
      "net.reactivated.Fprint", interface, "VerifyStatus", path.c_str(), nullptr,
      G_DBUS_SIGNAL_FLAGS_NONE,
      [](GDBusConnection *, const gchar *, const gchar *, const gchar *, const gchar *, GVariant *parameters, gpointer data) {
        auto &state = *static_cast<Result *>(data);
        if (state.done || !g_variant_is_of_type(parameters, G_VARIANT_TYPE("(sb)"))) return;
        const gchar *status = nullptr; gboolean done = FALSE;
        g_variant_get(parameters, "(&sb)", &status, &done);
        if (done) { state.matched = std::strcmp(status, "verify-match") == 0; state.done = true; }
      }, &result, nullptr);
  GVariant *started = cancelled->load() ? nullptr :
      call(path.c_str(), interface, "VerifyStart", g_variant_new("(s)", "any"));
  const bool accepted = started != nullptr;
  if (started) g_variant_unref(started);
  const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(60);
  while (accepted && !result.done && !cancelled->load() && !g_dbus_connection_is_closed(connection) &&
         std::chrono::steady_clock::now() < deadline) {
    while (g_main_context_iteration(context, FALSE)) {}
    if (!result.done) std::this_thread::sleep_for(std::chrono::milliseconds(25));
  }
  g_dbus_connection_signal_unsubscribe(connection, subscription);
  // 停止及Release都要执行；认证成功从来不作为下一次请求的缓存。 / Stop and Release should be executed; successful authentication will never be used as a cache for the next request.
  if (accepted) { if (auto *stopped = call(path.c_str(), interface, "VerifyStop", nullptr)) g_variant_unref(stopped); }
  if (auto *released = call(path.c_str(), interface, "Release", nullptr)) g_variant_unref(released);
  while (g_main_context_iteration(context, FALSE)) {}
  g_main_context_pop_thread_default(context);
  g_main_context_unref(context);
  if (cancelled->load() || (accepted && !result.done)) return CITIZENSDK_ERROR_AUTHENTICATION_CANCELLED;
  return accepted && result.done && result.matched ? CITIZENSDK_OK : CITIZENSDK_ERROR_AUTHENTICATION_REQUIRED;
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
    if (const auto biometric = biometric_.find(host_operation_id); biometric != biometric_.end()) {
      biometric->second->store(true);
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
  {
    std::lock_guard<std::mutex> guard(lock_);
    ids.reserve(pending_.size());
    for (const auto &entry : pending_) ids.push_back(entry.first);
    for (const auto &entry : biometric_) entry.second->store(true);
  }
  for (const auto id : ids) (void)cancel(id);
}

}  // namespace citizen_sdk::linux

// 实现Linux安全文件描述符VFS、OFD锁和SQLite连接资源。 / Realize Linux secure file descriptor VFS, OFD lock and SQLite connection resources.

#include <algorithm>
#include <atomic>
#include <array>
#include <cerrno>
#include <cstdio>
#include <cctype>
#include <cstring>
#include <exception>
#include <limits>
#include <new>
#include <string_view>
#include <utility>
#include <vector>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#ifndef SQLITE_OPEN_NOFOLLOW
#error "CitizenSDK requires SQLite SQLITE_OPEN_NOFOLLOW support"
#endif
#ifndef F_OFD_SETLK
#error "CitizenSDK requires Linux open-file-description locks"
#endif
#ifndef F_OFD_GETLK
#error "CitizenSDK requires Linux open-file-description lock queries"
#endif

namespace citizen_sdk::linux {
namespace {

HostError sqlite_error(sqlite3 *database, const char *fallback) {
#if defined(CITIZENSDK_SQLITE_TEST_DIAGNOSTICS)
  // 仅Linux合同测试输出SQLite错误码，正式Host对外错误消息保持原样。 / Only the Linux contract test outputs the SQLite error code, and the official Host external error message remains the same.
  if (database != nullptr) {
    std::fprintf(stderr,
                 "CitizenSDK SQLite test diagnostic: operation=%s primary=%d extended=%d\n",
                 fallback == nullptr ? "unknown" : fallback,
                 sqlite3_errcode(database), sqlite3_extended_errcode(database));
    char *vfs_name = nullptr;
    if (sqlite3_file_control(database, "main", SQLITE_FCNTL_VFSNAME,
                             &vfs_name) == SQLITE_OK && vfs_name != nullptr) {
      std::fprintf(stderr, "CitizenSDK SQLite test diagnostic: vfs=%s\n",
                   vfs_name);
      sqlite3_free(vfs_name);
    }
  }
#endif
  return HostError(CITIZENSDK_ERROR_STORAGE,
                   database == nullptr ? fallback : sqlite3_errmsg(database));
}

void sqlite_test_shm_diagnostic(const char *stage, int system_error) noexcept {
#if defined(CITIZENSDK_SQLITE_TEST_DIAGNOSTICS)
  std::fprintf(stderr,
               "CitizenSDK SQLite SHM test diagnostic: stage=%s errno=%d detail=%s\n",
               stage == nullptr ? "unknown" : stage, system_error,
               system_error == 0 ? "none" : std::strerror(system_error));
#else
  (void)stage;
  (void)system_error;
#endif
}

}  // namespace

/* 使用私有SQLite VFS代替/proc/self/fd路径名。 每一个 命名的数据库、日志和WAL文件相对于已经打开 使用O_NOFOLLOW验证了数据根描述符；然后所有SQLite I/O都保持 在那个确切的描述词上。 实施故意没有回退 到SQLite的路径打开Unix VFS。 / A private SQLite VFS is used instead of a /proc/self/fd pathname. Every
 * named database, journal and WAL file is opened relative to the already
 * validated data-root descriptor with O_NOFOLLOW; all SQLite I/O then stays
 * on that exact descriptor. The implementation deliberately has no fallback
 * to SQLite's path-opening Unix VFS. */
class OpenAtSQLiteVfs final {
 public:
  OpenAtSQLiteVfs(int directory_fd, std::string database_name)
      : directory_fd_(directory_fd), database_name_(std::move(database_name)) {
    require(directory_fd_ >= 0 && allowed_name(database_name_.c_str()),
            CITIZENSDK_ERROR_INVALID_ARGUMENT,
            "CitizenSDK SQLite VFS configuration is invalid");
    sqlite3_vfs *delegate = sqlite3_vfs_find(nullptr);
    require(delegate != nullptr, CITIZENSDK_ERROR_STORAGE,
            "CitizenSDK SQLite platform VFS is unavailable");
    delegate_ = delegate;
    static std::atomic<uint64_t> next_identity{1};
    uint64_t identity = next_identity.load();
    for (;;) {
      require(identity != 0 && identity != std::numeric_limits<uint64_t>::max(),
              CITIZENSDK_ERROR_UNAVAILABLE,
              "CitizenSDK SQLite VFS identity space is exhausted");
      if (next_identity.compare_exchange_weak(identity, identity + 1)) break;
    }
    name_ = "citizensdk-openat-v1-" + std::to_string(identity);
    vfs_.iVersion = 3;
    vfs_.szOsFile = static_cast<int>(sizeof(OpenFile));
    vfs_.mxPathname = 4096;
    vfs_.zName = name_.c_str();
    vfs_.pAppData = this;
    vfs_.xOpen = &open_callback;
    vfs_.xDelete = &delete_callback;
    vfs_.xAccess = &access_callback;
    vfs_.xFullPathname = &full_path_callback;
    vfs_.xDlOpen = &dl_open_callback;
    vfs_.xDlError = &dl_error_callback;
    vfs_.xDlSym = &dl_symbol_callback;
    vfs_.xDlClose = &dl_close_callback;
    vfs_.xRandomness = &randomness_callback;
    vfs_.xSleep = &sleep_callback;
    vfs_.xCurrentTime = &current_time_callback;
    vfs_.xGetLastError = &last_error_callback;
    vfs_.xCurrentTimeInt64 = &current_time_int64_callback;
    vfs_.xSetSystemCall = &set_system_call_callback;
    vfs_.xGetSystemCall = &get_system_call_callback;
    vfs_.xNextSystemCall = &next_system_call_callback;
    require(sqlite3_vfs_register(&vfs_, 0) == SQLITE_OK,
            CITIZENSDK_ERROR_STORAGE,
            "CitizenSDK SQLite openat VFS could not be registered");
    registered_ = true;
  }

  OpenAtSQLiteVfs(const OpenAtSQLiteVfs &) = delete;
  OpenAtSQLiteVfs &operator=(const OpenAtSQLiteVfs &) = delete;
  ~OpenAtSQLiteVfs() {
    if (registered_) (void)sqlite3_vfs_unregister(&vfs_);
  }

  const char *name() const noexcept { return name_.c_str(); }

 private:
  struct Mapping final {
    void *address{};
    std::size_t length{};
  };

  struct FileState final {
    OpenAtSQLiteVfs *owner{};
    int descriptor{-1};
    std::string name;
    bool delete_on_close{false};
    int lock_level{SQLITE_LOCK_NONE};
    int shared_memory_descriptor{-1};
    int shared_memory_page_size{0};
    std::string shared_memory_name;
    std::vector<Mapping> mappings;
  };

  struct OpenFile final {
    sqlite3_file base;
    FileState *state;
  };

  static OpenFile *file(sqlite3_file *value) noexcept {
    return reinterpret_cast<OpenFile *>(value);
  }
  static const OpenFile *file(const sqlite3_file *value) noexcept {
    return reinterpret_cast<const OpenFile *>(value);
  }
  static OpenAtSQLiteVfs *owner(sqlite3_vfs *value) noexcept {
    return static_cast<OpenAtSQLiteVfs *>(value->pAppData);
  }

  static bool descriptor_matches_path(const FileState &state) noexcept {
    if (state.descriptor < 0) return false;
    struct stat opened {};
    if (::fstat(state.descriptor, &opened) != 0 ||
        !S_ISREG(opened.st_mode) || opened.st_uid != ::geteuid()) {
      return false;
    }
    // O_TMPFILE对象没有目录条目，并且是故意私密的。 / O_TMPFILE objects have no directory entry and are deliberately private.
    if (state.name.empty()) return opened.st_nlink == 0;
    struct stat path {};
    return opened.st_nlink == 1 &&
           ::fstatat(state.owner->directory_fd_, state.name.c_str(), &path,
                     AT_SYMLINK_NOFOLLOW) == 0 &&
           S_ISREG(path.st_mode) && path.st_nlink == 1 &&
           path.st_uid == ::geteuid() && opened.st_dev == path.st_dev &&
           opened.st_ino == path.st_ino;
  }

  static bool shared_memory_matches_path(const FileState &state) noexcept {
    if (state.shared_memory_descriptor < 0 ||
        state.shared_memory_name.empty()) {
      sqlite_test_shm_diagnostic("identity-missing-descriptor-or-name", 0);
      return false;
    }
    struct stat opened {}, path {};
    if (::fstat(state.shared_memory_descriptor, &opened) != 0) {
      const int error = errno;
      sqlite_test_shm_diagnostic("identity-fstat-open", error);
      return false;
    }
    if (!S_ISREG(opened.st_mode) || opened.st_nlink != 1 ||
        opened.st_uid != ::geteuid()) {
      sqlite_test_shm_diagnostic("identity-open-metadata", 0);
      return false;
    }
    if (::fstatat(state.owner->directory_fd_,
                  state.shared_memory_name.c_str(), &path,
                  AT_SYMLINK_NOFOLLOW) != 0) {
      const int error = errno;
      sqlite_test_shm_diagnostic("identity-fstatat-path", error);
      return false;
    }
    const bool matches = S_ISREG(path.st_mode) && path.st_nlink == 1 &&
        path.st_uid == ::geteuid() && opened.st_dev == path.st_dev &&
        opened.st_ino == path.st_ino;
    if (!matches) sqlite_test_shm_diagnostic("identity-path-mismatch", 0);
    return matches;
  }

  bool allowed_name(const char *value) const noexcept {
    if (value == nullptr || value[0] == '\0') return false;
    const std::string_view name(value);
    if (name.find('/') != std::string_view::npos ||
        name.find('\\') != std::string_view::npos ||
        name == "." || name == "..") {
      return false;
    }
    if (name == database_name_) return true;
    if (name.size() <= database_name_.size() ||
        name.compare(0, database_name_.size(), database_name_) != 0) {
      return false;
    }
    const std::string_view suffix = name.substr(database_name_.size());
    return suffix == "-journal" || suffix == "-wal" || suffix == "-shm";
  }

  int open_named(const char *name, int sqlite_flags) const noexcept {
    if (!allowed_name(name)) {
      errno = EPERM;
      return -1;
    }
    int flags = O_CLOEXEC | O_NOFOLLOW;
    flags |= (sqlite_flags & SQLITE_OPEN_READONLY) != 0 ? O_RDONLY : O_RDWR;
    if ((sqlite_flags & SQLITE_OPEN_CREATE) != 0) flags |= O_CREAT;
    if ((sqlite_flags & SQLITE_OPEN_EXCLUSIVE) != 0) flags |= O_EXCL;
    int descriptor;
    do {
      descriptor = ::openat(directory_fd_, name, flags, 0600);
    } while (descriptor < 0 && errno == EINTR);
    if (descriptor < 0) return -1;
    struct stat opened {}, confirmed {};
    const bool valid = ::fstat(descriptor, &opened) == 0 &&
        S_ISREG(opened.st_mode) && opened.st_nlink == 1 &&
        opened.st_uid == ::geteuid() && ::fchmod(descriptor, 0600) == 0 &&
        ::fstatat(directory_fd_, name, &confirmed, AT_SYMLINK_NOFOLLOW) == 0 &&
        S_ISREG(confirmed.st_mode) && confirmed.st_nlink == 1 &&
        confirmed.st_uid == ::geteuid() && opened.st_dev == confirmed.st_dev &&
        opened.st_ino == confirmed.st_ino;
    if (!valid || ::fsync(directory_fd_) != 0) {
      (void)::close(descriptor);
      if (valid) errno = EIO;
      else errno = EPERM;
      return -1;
    }
    return descriptor;
  }

  int open_temporary() const noexcept {
#ifdef O_TMPFILE
    int descriptor;
    do {
      descriptor = ::openat(directory_fd_, ".",
                            O_RDWR | O_CLOEXEC | O_TMPFILE, 0600);
    } while (descriptor < 0 && errno == EINTR);
    return descriptor;
#else
    errno = ENOTSUP;
    return -1;
#endif
  }

  static int open_callback(sqlite3_vfs *vfs, const char *name,
                           sqlite3_file *output, int flags,
                           int *out_flags) noexcept {
    if (vfs == nullptr || output == nullptr || vfs->pAppData == nullptr) {
      return SQLITE_CANTOPEN;
    }
    std::memset(output, 0, sizeof(OpenFile));
    try {
      OpenAtSQLiteVfs *self = owner(vfs);
      if ((flags & SQLITE_OPEN_MAIN_DB) != 0 &&
          (flags & SQLITE_OPEN_NOFOLLOW) == 0) {
        return SQLITE_CANTOPEN;
      }
      const int descriptor = name == nullptr
                                 ? self->open_temporary()
                                 : self->open_named(name, flags);
      if (descriptor < 0) return SQLITE_CANTOPEN;
      std::unique_ptr<FileState> state;
      try {
        state = std::make_unique<FileState>();
        state->owner = self;
        state->descriptor = descriptor;
        if (name != nullptr) state->name = name;
        state->delete_on_close =
            (flags & SQLITE_OPEN_DELETEONCLOSE) != 0;
      } catch (...) {
        (void)::close(descriptor);
        throw;
      }
      OpenFile *opened = file(output);
      opened->state = state.release();
      opened->base.pMethods = &io_methods_;
      if (out_flags != nullptr) {
        *out_flags = (flags & SQLITE_OPEN_READONLY) != 0
                         ? SQLITE_OPEN_READONLY
                         : SQLITE_OPEN_READWRITE;
      }
      return SQLITE_OK;
    } catch (const std::bad_alloc &) {
      return SQLITE_NOMEM;
    } catch (...) {
      return SQLITE_CANTOPEN;
    }
  }

  static int delete_callback(sqlite3_vfs *vfs, const char *name,
                             int synchronize_directory) noexcept {
    OpenAtSQLiteVfs *self = owner(vfs);
    if (!self->allowed_name(name)) return SQLITE_IOERR_DELETE;
    struct stat status {};
    if (::fstatat(self->directory_fd_, name, &status,
                  AT_SYMLINK_NOFOLLOW) != 0) {
      return errno == ENOENT ? SQLITE_IOERR_DELETE_NOENT : SQLITE_IOERR_DELETE;
    }
    if (!S_ISREG(status.st_mode) || status.st_nlink != 1 ||
        status.st_uid != ::geteuid()) {
      return SQLITE_IOERR_DELETE;
    }
    if (::unlinkat(self->directory_fd_, name, 0) != 0) {
      return errno == ENOENT ? SQLITE_IOERR_DELETE_NOENT : SQLITE_IOERR_DELETE;
    }
    if (synchronize_directory != 0 && ::fsync(self->directory_fd_) != 0) {
      return SQLITE_IOERR_DIR_FSYNC;
    }
    return SQLITE_OK;
  }

  static int access_callback(sqlite3_vfs *vfs, const char *name,
                             int flags, int *out_result) noexcept {
    if (out_result == nullptr) return SQLITE_IOERR_ACCESS;
    *out_result = 0;
    OpenAtSQLiteVfs *self = owner(vfs);
    if (!self->allowed_name(name)) return SQLITE_IOERR_ACCESS;
    struct stat status {};
    if (::fstatat(self->directory_fd_, name, &status,
                  AT_SYMLINK_NOFOLLOW) != 0) {
      return errno == ENOENT ? SQLITE_OK : SQLITE_IOERR_ACCESS;
    }
    if (!S_ISREG(status.st_mode) || status.st_nlink != 1 ||
        status.st_uid != ::geteuid()) {
      return SQLITE_IOERR_ACCESS;
    }
    if (flags == SQLITE_ACCESS_EXISTS) {
      *out_result = 1;
    } else if (flags == SQLITE_ACCESS_READ ||
               flags == SQLITE_ACCESS_READWRITE) {
      const mode_t required = flags == SQLITE_ACCESS_READ
                                  ? S_IRUSR
                                  : static_cast<mode_t>(S_IRUSR | S_IWUSR);
      *out_result = (status.st_mode & required) == required;
    }
    return SQLITE_OK;
  }

  static int full_path_callback(sqlite3_vfs *vfs, const char *name,
                                int capacity, char *output) noexcept {
    OpenAtSQLiteVfs *self = owner(vfs);
    if (!self->allowed_name(name) || output == nullptr || capacity <= 0) {
      return SQLITE_CANTOPEN;
    }
    const std::size_t length = std::strlen(name);
    if (length + 1 > static_cast<std::size_t>(capacity)) {
      return SQLITE_CANTOPEN;
    }
    std::memcpy(output, name, length + 1);
    return SQLITE_OK;
  }

  static void *dl_open_callback(sqlite3_vfs *, const char *) noexcept {
    // CitizenSDK从来不允许数据库加载进程扩展。 / CitizenSDK never permits a database to load process extensions.
    return nullptr;
  }
  static void dl_error_callback(sqlite3_vfs *, int capacity,
                                char *message) noexcept {
    if (capacity <= 0 || message == nullptr) return;
    constexpr char error[] = "CitizenSDK SQLite extensions are disabled";
    const std::size_t count = std::min(sizeof(error) - 1,
                                       static_cast<std::size_t>(capacity - 1));
    std::memcpy(message, error, count);
    message[count] = '\0';
  }
  static void (*dl_symbol_callback(sqlite3_vfs *, void *, const char *))(void) {
    return nullptr;
  }
  static void dl_close_callback(sqlite3_vfs *, void *) noexcept {}
  static int randomness_callback(sqlite3_vfs *vfs, int count,
                                 char *output) noexcept {
    sqlite3_vfs *delegate = owner(vfs)->delegate_;
    return delegate->xRandomness == nullptr
               ? 0
               : delegate->xRandomness(delegate, count, output);
  }
  static int sleep_callback(sqlite3_vfs *vfs, int microseconds) noexcept {
    sqlite3_vfs *delegate = owner(vfs)->delegate_;
    return delegate->xSleep == nullptr
               ? 0
               : delegate->xSleep(delegate, microseconds);
  }
  static int current_time_callback(sqlite3_vfs *vfs,
                                   double *time) noexcept {
    sqlite3_vfs *delegate = owner(vfs)->delegate_;
    return delegate->xCurrentTime == nullptr
               ? SQLITE_ERROR
               : delegate->xCurrentTime(delegate, time);
  }
  static int last_error_callback(sqlite3_vfs *vfs, int capacity,
                                 char *message) noexcept {
    sqlite3_vfs *delegate = owner(vfs)->delegate_;
    return delegate->xGetLastError == nullptr
               ? 0
               : delegate->xGetLastError(delegate, capacity, message);
  }
  static int current_time_int64_callback(sqlite3_vfs *vfs,
                                         sqlite3_int64 *time) noexcept {
    sqlite3_vfs *delegate = owner(vfs)->delegate_;
    if (delegate->iVersion >= 2 && delegate->xCurrentTimeInt64 != nullptr) {
      return delegate->xCurrentTimeInt64(delegate, time);
    }
    double julian = 0;
    const int code = current_time_callback(vfs, &julian);
    if (code == SQLITE_OK && time != nullptr) {
      *time = static_cast<sqlite3_int64>(julian * 86400000.0);
    }
    return code;
  }
  static int set_system_call_callback(sqlite3_vfs *, const char *,
                                      sqlite3_syscall_ptr) noexcept {
    // 嵌入过程不能取代此VFS使用的文件系统系统调用。 / An embedding process cannot replace filesystem syscalls used by this VFS.
    return SQLITE_NOTFOUND;
  }
  static sqlite3_syscall_ptr get_system_call_callback(
      sqlite3_vfs *, const char *) noexcept {
    return nullptr;
  }
  static const char *next_system_call_callback(sqlite3_vfs *,
                                               const char *) noexcept {
    return nullptr;
  }

  static int close_file(sqlite3_file *value) noexcept {
    OpenFile *opened = file(value);
    FileState *state = opened->state;
    opened->state = nullptr;
    opened->base.pMethods = nullptr;
    if (state == nullptr) return SQLITE_OK;
    const bool owned_path = state->name.empty() ||
                            descriptor_matches_path(*state);
    for (const Mapping &mapping : state->mappings) {
      if (mapping.address != nullptr && mapping.length != 0) {
        (void)::munmap(mapping.address, mapping.length);
      }
    }
    if (state->shared_memory_descriptor >= 0) {
      (void)::close(state->shared_memory_descriptor);
    }
    if (state->descriptor >= 0) (void)::close(state->descriptor);
    if (state->delete_on_close && !state->name.empty() && owned_path) {
      (void)delete_callback(&state->owner->vfs_, state->name.c_str(), 0);
    }
    delete state;
    return SQLITE_OK;
  }

  static int read_file(sqlite3_file *value, void *output, int count,
                       sqlite3_int64 offset) noexcept {
    if (count < 0 || offset < 0 ||
        offset > std::numeric_limits<off_t>::max() ||
        static_cast<uint64_t>(count) >
            static_cast<uint64_t>(std::numeric_limits<off_t>::max() - offset)) {
      return SQLITE_IOERR_READ;
    }
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state)) {
      return SQLITE_IOERR_READ;
    }
    if (count == 0) return SQLITE_OK;
    if (output == nullptr) return SQLITE_IOERR_READ;
    uint8_t *cursor = static_cast<uint8_t *>(output);
    int remaining = count;
    while (remaining > 0) {
      const ssize_t read = ::pread(state->descriptor, cursor,
                                   static_cast<std::size_t>(remaining),
                                   static_cast<off_t>(offset));
      if (read < 0 && errno == EINTR) continue;
      if (read < 0) return SQLITE_IOERR_READ;
      if (read == 0) {
        std::memset(cursor, 0, static_cast<std::size_t>(remaining));
        return SQLITE_IOERR_SHORT_READ;
      }
      cursor += read;
      remaining -= static_cast<int>(read);
      offset += read;
    }
    return SQLITE_OK;
  }

  static int write_file(sqlite3_file *value, const void *input, int count,
                        sqlite3_int64 offset) noexcept {
    if (count < 0 || offset < 0 ||
        offset > std::numeric_limits<off_t>::max() ||
        static_cast<uint64_t>(count) >
            static_cast<uint64_t>(std::numeric_limits<off_t>::max() - offset)) {
      return SQLITE_IOERR_WRITE;
    }
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state)) {
      return SQLITE_IOERR_WRITE;
    }
    if (count == 0) return SQLITE_OK;
    if (input == nullptr) return SQLITE_IOERR_WRITE;
    const uint8_t *cursor = static_cast<const uint8_t *>(input);
    int remaining = count;
    while (remaining > 0) {
      const ssize_t written = ::pwrite(state->descriptor, cursor,
                                       static_cast<std::size_t>(remaining),
                                       static_cast<off_t>(offset));
      if (written < 0 && errno == EINTR) continue;
      if (written <= 0) return SQLITE_IOERR_WRITE;
      cursor += written;
      remaining -= static_cast<int>(written);
      offset += written;
    }
    return SQLITE_OK;
  }

  static int truncate_file(sqlite3_file *value,
                           sqlite3_int64 size) noexcept {
    if (size < 0 || size > std::numeric_limits<off_t>::max()) {
      return SQLITE_IOERR_TRUNCATE;
    }
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state)) {
      return SQLITE_IOERR_TRUNCATE;
    }
    return ::ftruncate(state->descriptor,
                       static_cast<off_t>(size)) == 0
               ? SQLITE_OK
               : SQLITE_IOERR_TRUNCATE;
  }

  static int sync_file(sqlite3_file *value, int flags) noexcept {
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state)) {
      return SQLITE_IOERR_FSYNC;
    }
    const int descriptor = state->descriptor;
    int code;
    do {
      code = (flags & SQLITE_SYNC_DATAONLY) != 0
                 ? ::fdatasync(descriptor)
                 : ::fsync(descriptor);
    } while (code != 0 && errno == EINTR);
    return code == 0 ? SQLITE_OK : SQLITE_IOERR_FSYNC;
  }

  static int file_size(sqlite3_file *value,
                       sqlite3_int64 *out_size) noexcept {
    if (out_size == nullptr) return SQLITE_IOERR_FSTAT;
    struct stat status {};
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state) ||
        ::fstat(state->descriptor, &status) != 0 ||
        status.st_size < 0) {
      return SQLITE_IOERR_FSTAT;
    }
    *out_size = static_cast<sqlite3_int64>(status.st_size);
    return SQLITE_OK;
  }

  static int set_lock(int descriptor, short type, off_t start,
                      off_t length) noexcept {
    struct flock lock {};
    lock.l_type = type;
    lock.l_whence = SEEK_SET;
    lock.l_start = start;
    lock.l_len = length;
    int result;
    do { result = ::fcntl(descriptor, F_OFD_SETLK, &lock); }
    while (result != 0 && errno == EINTR);
    if (result == 0) return SQLITE_OK;
    return errno == EACCES || errno == EAGAIN ? SQLITE_BUSY
                                              : SQLITE_IOERR_LOCK;
  }

  static constexpr off_t kPendingByte = static_cast<off_t>(0x40000000);
  static constexpr off_t kReservedByte = kPendingByte + 1;
  static constexpr off_t kSharedFirst = kPendingByte + 2;
  static constexpr off_t kSharedSize = 510;

  static int lock_file(sqlite3_file *value, int requested) noexcept {
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state)) {
      return SQLITE_IOERR_LOCK;
    }
    if (requested <= state->lock_level) return SQLITE_OK;
    if (requested == SQLITE_LOCK_SHARED) {
      int code = set_lock(state->descriptor, F_RDLCK, kPendingByte, 1);
      if (code != SQLITE_OK) return code;
      code = set_lock(state->descriptor, F_RDLCK, kSharedFirst, kSharedSize);
      (void)set_lock(state->descriptor, F_UNLCK, kPendingByte, 1);
      if (code == SQLITE_OK) state->lock_level = SQLITE_LOCK_SHARED;
      return code;
    }
    if (requested == SQLITE_LOCK_RESERVED) {
      const int code = set_lock(state->descriptor, F_WRLCK, kReservedByte, 1);
      if (code == SQLITE_OK) state->lock_level = SQLITE_LOCK_RESERVED;
      return code;
    }
    if (requested == SQLITE_LOCK_PENDING || requested == SQLITE_LOCK_EXCLUSIVE) {
      int code = set_lock(state->descriptor, F_WRLCK, kPendingByte, 1);
      if (code != SQLITE_OK) return code;
      state->lock_level = SQLITE_LOCK_PENDING;
      if (requested == SQLITE_LOCK_PENDING) return SQLITE_OK;
      code = set_lock(state->descriptor, F_WRLCK, kSharedFirst, kSharedSize);
      if (code == SQLITE_OK) state->lock_level = SQLITE_LOCK_EXCLUSIVE;
      return code;
    }
    return SQLITE_IOERR_LOCK;
  }

  static int unlock_file(sqlite3_file *value, int requested) noexcept {
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state)) {
      return SQLITE_IOERR_UNLOCK;
    }
    if (requested >= state->lock_level) return SQLITE_OK;
    if (requested == SQLITE_LOCK_SHARED) {
      int code = set_lock(state->descriptor, F_RDLCK, kSharedFirst, kSharedSize);
      if (code != SQLITE_OK) return SQLITE_IOERR_UNLOCK;
      if (set_lock(state->descriptor, F_UNLCK, kPendingByte, 2) != SQLITE_OK) {
        return SQLITE_IOERR_UNLOCK;
      }
      state->lock_level = SQLITE_LOCK_SHARED;
      return SQLITE_OK;
    }
    if (requested == SQLITE_LOCK_NONE) {
      if (set_lock(state->descriptor, F_UNLCK, kPendingByte,
                   2 + kSharedSize) != SQLITE_OK) {
        return SQLITE_IOERR_UNLOCK;
      }
      state->lock_level = SQLITE_LOCK_NONE;
      return SQLITE_OK;
    }
    return SQLITE_IOERR_UNLOCK;
  }

  static int check_reserved_lock(sqlite3_file *value,
                                 int *out_reserved) noexcept {
    if (out_reserved == nullptr) return SQLITE_IOERR_CHECKRESERVEDLOCK;
    FileState *state = file(value)->state;
    if (state == nullptr || !descriptor_matches_path(*state)) {
      return SQLITE_IOERR_CHECKRESERVEDLOCK;
    }
    if (state->lock_level >= SQLITE_LOCK_RESERVED) {
      *out_reserved = 1;
      return SQLITE_OK;
    }
    struct flock lock {};
    lock.l_type = F_WRLCK;
    lock.l_whence = SEEK_SET;
    lock.l_start = kReservedByte;
    lock.l_len = 1;
    int result;
    do { result = ::fcntl(state->descriptor, F_OFD_GETLK, &lock); }
    while (result != 0 && errno == EINTR);
    if (result != 0) return SQLITE_IOERR_CHECKRESERVEDLOCK;
    *out_reserved = lock.l_type == F_UNLCK ? 0 : 1;
    return SQLITE_OK;
  }

  static int file_control(sqlite3_file *value, int operation,
                          void *argument) noexcept {
    FileState *state = file(value)->state;
    if (state == nullptr || state->owner == nullptr) return SQLITE_IOERR;
    if (operation == SQLITE_FCNTL_LOCKSTATE && argument != nullptr) {
      *static_cast<int *>(argument) = state->lock_level;
      return SQLITE_OK;
    }
    if (operation == SQLITE_FCNTL_HAS_MOVED && argument != nullptr) {
      int moved = 0;
      if (!state->name.empty()) {
        moved = !descriptor_matches_path(*state);
      }
      *static_cast<int *>(argument) = moved;
      return SQLITE_OK;
    }
    if (operation == SQLITE_FCNTL_VFSNAME && argument != nullptr) {
      char **output = static_cast<char **>(argument);
      *output = sqlite3_mprintf("%s", state->owner->name_.c_str());
      return *output == nullptr ? SQLITE_NOMEM : SQLITE_OK;
    }
    if (operation == SQLITE_FCNTL_SYNC) return sync_file(value, 0);
    return SQLITE_NOTFOUND;
  }

  static int sector_size(sqlite3_file *) noexcept { return 4096; }
  static int device_characteristics(sqlite3_file *) noexcept { return 0; }

  // SQLite Unix VFS 的官方 WAL 锁区及 dead-man-switch 字节。OFD 锁 / The official WAL lock area and dead-man-switch bytes of SQLite Unix VFS. OFD lock
  // 绑定本连接的描述符，同进程另一个 SQLiteStore 关闭不会释放它。 / The descriptor that binds this connection will not release it if another SQLiteStore is closed in the same process.
  static constexpr off_t UNIX_SHM_BASE = (22 + SQLITE_SHM_NLOCK) * 4;
  static constexpr off_t UNIX_SHM_DMS = UNIX_SHM_BASE + SQLITE_SHM_NLOCK;

  static int initialize_shared_memory(FileState &state) noexcept {
    if (!shared_memory_matches_path(state)) return SQLITE_IOERR_SHMOPEN;
    constexpr unsigned kDmsLockRetryLimit = 5000;
    const timespec retry_delay{0, 1000 * 1000};
    for (unsigned attempt = 0; attempt < kDmsLockRetryLimit; ++attempt) {
      struct flock lock {};
      lock.l_type = F_WRLCK;
      lock.l_whence = SEEK_SET;
      lock.l_start = UNIX_SHM_DMS;
      lock.l_len = 1;
      int result;
      do { result = ::fcntl(state.shared_memory_descriptor, F_OFD_GETLK, &lock); }
      while (result != 0 && errno == EINTR);
      if (result != 0) {
        const int error = errno;
        sqlite_test_shm_diagnostic("initialize-F_OFD_GETLK", error);
        return SQLITE_IOERR_SHMLOCK;
      }
      if (lock.l_type == F_UNLCK) {
        const int exclusive = set_lock(state.shared_memory_descriptor, F_WRLCK,
                                       UNIX_SHM_DMS, 1);
        if (exclusive == SQLITE_BUSY) {
          (void)::nanosleep(&retry_delay, nullptr);
          continue;
        }
        if (exclusive != SQLITE_OK) {
          sqlite_test_shm_diagnostic("initialize-set-exclusive-dms", errno);
          return exclusive;
        }
        // 只有独占 DMS 证明不存在存活连接后才清除非持久 WAL 索引。 / Only after the exclusive DMS proves that there is no surviving connection can the non-persistent WAL index be cleared.
        // 与官方 Unix VFS 一样截为 3 字节，让 SQLite 从 WAL 重建； / Like the official Unix VFS, it is cut into 3 bytes, allowing SQLite to rebuild from WAL;
        // 数据库和 WAL 始终保留，不能拿旧 SHM 的自洽校验代替恢复。 / The database and WAL are always retained, and the self-consist verification of the old SHM cannot be replaced with recovery.
        if (!shared_memory_matches_path(state)) return SQLITE_IOERR_SHMOPEN;
        do { result = ::ftruncate(state.shared_memory_descriptor, 3); }
        while (result != 0 && errno == EINTR);
        if (result != 0) {
          const int error = errno;
          sqlite_test_shm_diagnostic("initialize-ftruncate", error);
          return SQLITE_IOERR_SHMSIZE;
        }
      }
      // 初始化者短暂独占DMS时等待其完成并降为共享；忙锁只在有界窗口 / When the initializer briefly monopolizes DMS, waits for it to be completed and downgraded to sharing; busy lock is only in the bounded window.
      // 内重试，避免首个xShmMap把并发连接初始化误报为磁盘I/O失败。 / Internal retry to avoid the first xShmMap misreporting the initialization of the concurrent connection as disk I/O failure.
      const int shared = set_lock(state.shared_memory_descriptor, F_RDLCK,
                                  UNIX_SHM_DMS, 1);
      if (shared == SQLITE_OK) return SQLITE_OK;
      if (shared != SQLITE_BUSY) {
        sqlite_test_shm_diagnostic("initialize-set-shared-dms", errno);
        return shared;
      }
      (void)::nanosleep(&retry_delay, nullptr);
    }
    sqlite_test_shm_diagnostic("initialize-dms-contention-timeout", ETIMEDOUT);
    // 有界等待结束后必须向SQLite报告终态；继续返回BUSY会重复执行整段等待。 / After the bounded wait, the final state must be reported to SQLite; continuing to return to BUSY will repeat the execution of the whole wait.
    return SQLITE_IOERR_SHMLOCK;
  }

  static int shared_memory_map_impl(sqlite3_file *value, int page,
                                    int page_size, int extend,
                                    void volatile **out_mapping) noexcept {
    if (out_mapping == nullptr) return SQLITE_IOERR_SHMMAP;
    *out_mapping = nullptr;
    if (page < 0 || page_size <= 0) return SQLITE_IOERR_SHMMAP;
    try {
      FileState *state = file(value)->state;
      if (state == nullptr || state->owner == nullptr || state->name.empty()) {
        return SQLITE_IOERR_SHMMAP;
      }
      if (state->shared_memory_descriptor < 0) {
        state->shared_memory_name = state->name + "-shm";
        // xShmLock可能跟随一个非扩展的xShmMap，该Z返回空值 地区。 即使没有页面，也要为WAL锁保留经过验证的描述符 尚未存在；`extend`控制下面的映射大小，而不是SHM打开。
        // xShmLock may follow a non-extending xShmMap that returned a null
        // region. Keep a validated descriptor for WAL locks even when no page
        // exists yet; `extend` controls mapping size below, not SHM opening.
        const int open_flags = SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE;
        state->shared_memory_descriptor = state->owner->open_named(
            state->shared_memory_name.c_str(), open_flags);
        if (state->shared_memory_descriptor < 0) return SQLITE_IOERR_SHMOPEN;
        const int code = initialize_shared_memory(*state);
        if (code != SQLITE_OK) {
          (void)::close(state->shared_memory_descriptor);
          state->shared_memory_descriptor = -1;
          return code;
        }
        state->shared_memory_page_size = page_size;
      }
      if (!shared_memory_matches_path(*state)) return SQLITE_IOERR_SHMOPEN;
      if (state->shared_memory_page_size != page_size) {
#if defined(CITIZENSDK_SQLITE_TEST_DIAGNOSTICS)
        std::fprintf(stderr,
                     "CitizenSDK SQLite SHM test diagnostic: stage=map-page-size-mismatch actual=%d requested=%d\n",
                     state->shared_memory_page_size, page_size);
#endif
        return SQLITE_IOERR_SHMSIZE;
      }
      // 长期读事务可使合法WAL-index超过64页；只按容器和off_t范围核验。 / Long-running read transactions can legitimately grow the WAL-index beyond 64 pages; validate only container and off_t bounds.
      const uint64_t pages = static_cast<uint64_t>(page) + 1;
      if (pages > state->mappings.max_size() ||
          pages > static_cast<uint64_t>(std::numeric_limits<off_t>::max()) /
                      static_cast<uint64_t>(page_size)) return SQLITE_IOERR_SHMSIZE;
      const off_t required = static_cast<off_t>(pages * static_cast<uint64_t>(page_size));
      struct stat status {};
      if (::fstat(state->shared_memory_descriptor, &status) != 0 || status.st_size < 0) {
        sqlite_test_shm_diagnostic("map-fstat", errno);
        return SQLITE_IOERR_SHMSIZE;
      }
      if (status.st_size < required) {
        // 不扩展且页面不存在时返回空视图，不为任意高页号预分配内存。 / It does not expand and returns an empty view when the page does not exist, and does not pre-allocate memory for any high page number.
        if (extend == 0) return SQLITE_OK;
        if (::ftruncate(state->shared_memory_descriptor, required) != 0) {
          sqlite_test_shm_diagnostic("map-ftruncate", errno);
          return SQLITE_IOERR_SHMSIZE;
        }
      }
      if (state->mappings.size() < pages) state->mappings.resize(static_cast<std::size_t>(pages));
      Mapping &mapping = state->mappings[static_cast<std::size_t>(page)];
      if (mapping.address == nullptr) {
        void *address = ::mmap(nullptr, static_cast<std::size_t>(page_size),
                               PROT_READ | PROT_WRITE, MAP_SHARED,
                               state->shared_memory_descriptor,
                               static_cast<off_t>(page) * page_size);
        if (address == MAP_FAILED) return SQLITE_IOERR_SHMMAP;
        mapping = {address, static_cast<std::size_t>(page_size)};
      }
      *out_mapping = mapping.address;
      return SQLITE_OK;
    } catch (const std::bad_alloc &) {
      return SQLITE_NOMEM;
    } catch (...) {
      return SQLITE_IOERR_SHMMAP;
    }
  }

  static int shared_memory_map(sqlite3_file *value, int page, int page_size,
                               int extend,
                               void volatile **out_mapping) noexcept {
    const int result = shared_memory_map_impl(value, page, page_size, extend,
                                               out_mapping);
#if defined(CITIZENSDK_SQLITE_TEST_DIAGNOSTICS)
    if (result != SQLITE_OK) {
      std::fprintf(stderr,
                   "CitizenSDK SQLite SHM test diagnostic: stage=xShmMap-return page=%d page_size=%d extend=%d result=%d\n",
                   page, page_size, extend, result);
    }
#endif
    return result;
  }

  static int shared_memory_lock(sqlite3_file *value, int offset, int count,
                                int flags) noexcept {
    FileState *state = file(value)->state;
    if (state == nullptr) {
      sqlite_test_shm_diagnostic("shared-memory-missing-state", 0);
      return SQLITE_IOERR_SHMLOCK;
    }
    if (!shared_memory_matches_path(*state)) return SQLITE_IOERR_SHMLOCK;
    if (offset < 0 || count <= 0 || offset > SQLITE_SHM_NLOCK - count ||
        offset > std::numeric_limits<off_t>::max() - count) {
      sqlite_test_shm_diagnostic("shared-memory-invalid-lock-range", 0);
      return SQLITE_IOERR_SHMLOCK;
    }
    const int operation = flags & (SQLITE_SHM_LOCK | SQLITE_SHM_UNLOCK);
    const int sharing = flags & (SQLITE_SHM_SHARED | SQLITE_SHM_EXCLUSIVE);
    if ((operation != SQLITE_SHM_LOCK && operation != SQLITE_SHM_UNLOCK) ||
        (sharing != SQLITE_SHM_SHARED && sharing != SQLITE_SHM_EXCLUSIVE) ||
        (flags & ~(SQLITE_SHM_LOCK | SQLITE_SHM_UNLOCK | SQLITE_SHM_SHARED |
                   SQLITE_SHM_EXCLUSIVE)) != 0) {
      sqlite_test_shm_diagnostic("shared-memory-invalid-lock-flags", 0);
      return SQLITE_IOERR_SHMLOCK;
    }
    short type = F_UNLCK;
    if (operation == SQLITE_SHM_LOCK) {
      type = sharing == SQLITE_SHM_EXCLUSIVE ? F_WRLCK : F_RDLCK;
    }
    const int code = set_lock(state->shared_memory_descriptor, type,
                              UNIX_SHM_BASE + static_cast<off_t>(offset),
                              static_cast<off_t>(count));
    if (code == SQLITE_BUSY) return SQLITE_BUSY;
    if (code != SQLITE_OK) {
      sqlite_test_shm_diagnostic("shared-memory-OFD_SETLK", errno);
      return SQLITE_IOERR_SHMLOCK;
    }
    return SQLITE_OK;
  }

  static void shared_memory_barrier(sqlite3_file *) noexcept {
    std::atomic_thread_fence(std::memory_order_seq_cst);
  }

  static int shared_memory_unmap(sqlite3_file *value,
                                 int delete_file) noexcept {
    FileState *state = file(value)->state;
    if (state == nullptr || state->owner == nullptr) return SQLITE_IOERR_SHMMAP;
    const bool owned_path = state->shared_memory_descriptor < 0 ||
                            shared_memory_matches_path(*state);
    for (Mapping &mapping : state->mappings) {
      if (mapping.address != nullptr && mapping.length != 0) {
        (void)::munmap(mapping.address, mapping.length);
        mapping = {};
      }
    }
    state->mappings.clear();
    int result = SQLITE_OK;
    if (delete_file != 0 && !state->shared_memory_name.empty()) {
      if (!owned_path) {
        result = SQLITE_IOERR_DELETE;
      } else if (state->shared_memory_descriptor >= 0) {
        // 不能先关闭 DMS 再 unlink：另一进程可能已接入相同 SHM。 / DMS cannot be closed first and then unlinked: another process may have been connected to the same SHM.
        // 有存活连接时保留文件；成功升级独占后仍需重新核对路径身份。 / Keep the file when there is a surviving connection; after successfully upgrading the monopoly, you still need to check the path identity again.
        const int code = set_lock(state->shared_memory_descriptor, F_WRLCK,
                                  UNIX_SHM_DMS, 1);
        if (code == SQLITE_OK) {
          if (!shared_memory_matches_path(*state)) {
            result = SQLITE_IOERR_DELETE;
          } else {
            result = delete_callback(&state->owner->vfs_,
                                      state->shared_memory_name.c_str(), 1);
            if (result == SQLITE_IOERR_DELETE_NOENT) result = SQLITE_OK;
          }
        } else if (code != SQLITE_BUSY) {
          result = SQLITE_IOERR_SHMLOCK;
        }
      }
    }
    if (state->shared_memory_descriptor >= 0) {
      (void)::close(state->shared_memory_descriptor);
      state->shared_memory_descriptor = -1;
    }
    state->shared_memory_page_size = 0;
    return result;
  }

  static int fetch_file(sqlite3_file *, sqlite3_int64, int,
                        void **output) noexcept {
    if (output == nullptr) return SQLITE_IOERR;
    *output = nullptr;
    return SQLITE_OK;
  }
  static int unfetch_file(sqlite3_file *value, sqlite3_int64,
                          void *) noexcept {
    FileState *state = file(value)->state;
    return state != nullptr && descriptor_matches_path(*state)
               ? SQLITE_OK
               : SQLITE_IOERR;
  }

  inline static const sqlite3_io_methods io_methods_ = {
      3, &close_file, &read_file, &write_file, &truncate_file, &sync_file,
      &file_size, &lock_file, &unlock_file, &check_reserved_lock,
      &file_control, &sector_size, &device_characteristics,
      &shared_memory_map, &shared_memory_lock, &shared_memory_barrier,
      &shared_memory_unmap, &fetch_file, &unfetch_file};

  int directory_fd_;
  std::string database_name_;
  std::string name_;
  sqlite3_vfs *delegate_{};
  sqlite3_vfs vfs_{};
  bool registered_{false};
};

SQLiteStore::Statement::Statement(sqlite3 *database, const char *sql) {
  if (sqlite3_prepare_v2(database, sql, -1, &statement_, nullptr) != SQLITE_OK ||
      statement_ == nullptr) {
    throw sqlite_error(database, "CitizenSDK SQLite prepare failed");
  }
}

SQLiteStore::Statement::~Statement() {
  if (statement_ != nullptr) sqlite3_finalize(statement_);
}

std::string SQLiteStore::Statement::text(int column, int maximum) const {
  if (maximum < 0 || sqlite3_column_type(statement_, column) != SQLITE_TEXT) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK SQLite text has an invalid storage type");
  }
  const int count = sqlite3_column_bytes(statement_, column);
  const auto *source = sqlite3_column_text(statement_, column);
  if (count < 0 || count > maximum || (count > 0 && source == nullptr)) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK SQLite text violates its schema bounds");
  }
  if (count == 0) return {};
  return std::string(reinterpret_cast<const char *>(source),
                     static_cast<std::size_t>(count));
}

void SQLiteStore::Statement::bind(int index, int64_t value) {
  if (sqlite3_bind_int64(statement_, index, value) != SQLITE_OK) {
    throw sqlite_error(sqlite3_db_handle(statement_), "CitizenSDK SQLite integer bind failed");
  }
}

void SQLiteStore::Statement::bind(int index, const std::string &value) {
  if (value.size() > static_cast<std::size_t>(std::numeric_limits<int>::max()) ||
      sqlite3_bind_text(statement_, index, value.data(),
                        static_cast<int>(value.size()), SQLITE_TRANSIENT) != SQLITE_OK) {
    throw sqlite_error(sqlite3_db_handle(statement_), "CitizenSDK SQLite text bind failed");
  }
}

void SQLiteStore::Statement::bind(int index, const Bytes &value) {
  // 非空零长度视图表示空的BLOB，而不是SQL NULL。 生计 对于严格的C++构建，两个条件操作数都是相同的指针类型。
  // A non-null zero-length view denotes an empty BLOB, not SQL NULL. Keep
  // both conditional operands the same pointer type for strict C++ builds.
  static constexpr uint8_t empty_blob = 0;
  const void *bytes = value.empty() ? &empty_blob : value.data();
  if (value.size() > static_cast<std::size_t>(std::numeric_limits<int>::max()) ||
      sqlite3_bind_blob(statement_, index, bytes, static_cast<int>(value.size()),
                        SQLITE_TRANSIENT) != SQLITE_OK) {
    throw sqlite_error(sqlite3_db_handle(statement_), "CitizenSDK SQLite blob bind failed");
  }
}

bool SQLiteStore::Statement::step_row_or_done() {
  const int code = sqlite3_step(statement_);
  if (code == SQLITE_ROW) return true;
  if (code == SQLITE_DONE) return false;
  throw sqlite_error(sqlite3_db_handle(statement_), "CitizenSDK SQLite read failed");
}

void SQLiteStore::Statement::step_done() {
  if (sqlite3_step(statement_) != SQLITE_DONE) {
    throw sqlite_error(sqlite3_db_handle(statement_), "CitizenSDK SQLite write failed");
  }
}

int64_t SQLiteStore::Statement::integer(int column, int64_t minimum,
                                        int64_t maximum) const {
  if (sqlite3_column_type(statement_, column) != SQLITE_INTEGER) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK SQLite integer has an invalid storage type");
  }
  const int64_t value = sqlite3_column_int64(statement_, column);
  if (value < minimum || value > maximum) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK SQLite integer violates its schema bounds");
  }
  return value;
}

Bytes SQLiteStore::Statement::bytes(int column, int maximum) const {
  if (maximum < 0 || sqlite3_column_type(statement_, column) != SQLITE_BLOB) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK SQLite blob has an invalid storage type");
  }
  const int count = sqlite3_column_bytes(statement_, column);
  const auto *source = static_cast<const uint8_t *>(sqlite3_column_blob(statement_, column));
  if (count < 0 || count > maximum) {
    throw HostError(CITIZENSDK_ERROR_INTEGRITY,
                    "CitizenSDK SQLite blob violates its schema bounds");
  }
  if (count <= 0 || source == nullptr) return {};
  return Bytes(source, source + count);
}

namespace {

void configure_connection(sqlite3 *database) {
  int configured = 0;
  require(sqlite3_extended_result_codes(database, 1) == SQLITE_OK &&
              sqlite3_db_config(database,
                                SQLITE_DBCONFIG_ENABLE_LOAD_EXTENSION,
                                0, &configured) == SQLITE_OK && configured == 0,
          CITIZENSDK_ERROR_STORAGE,
          "CitizenSDK SQLite defensive configuration failed");
  require(sqlite3_db_config(database, SQLITE_DBCONFIG_DEFENSIVE,
                            1, &configured) == SQLITE_OK && configured == 1,
          CITIZENSDK_ERROR_STORAGE,
          "CitizenSDK SQLite defensive mode could not be enabled");

}

}  // namespace

int SQLiteStore::open_private_directory(const std::filesystem::path &directory) {
  require(directory.is_absolute(), CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK storage root must be absolute");
  UniqueFd current(::open("/", O_RDONLY | O_DIRECTORY | O_CLOEXEC));
  if (current.get() < 0) {
    throw HostError(CITIZENSDK_ERROR_STORAGE,
                    "CitizenSDK could not open the filesystem root");
  }
  for (const auto &part : directory) {
    const std::string name = part.string();
    if (name == "/" || name.empty()) continue;
    if (name == "." || name == "..") {
      throw HostError(CITIZENSDK_ERROR_INVALID_ARGUMENT,
                      "CitizenSDK storage path contains a forbidden component");
    }
    struct stat status {};
    bool created = false;
    if (::fstatat(current.get(), name.c_str(), &status,
                  AT_SYMLINK_NOFOLLOW) != 0) {
      if (errno != ENOENT || ::mkdirat(current.get(), name.c_str(), 0700) != 0 ||
          ::fstatat(current.get(), name.c_str(), &status,
                    AT_SYMLINK_NOFOLLOW) != 0) {
        throw HostError(CITIZENSDK_ERROR_STORAGE,
                        "CitizenSDK storage directory could not be created");
      }
      created = true;
    }
    if (!S_ISDIR(status.st_mode) || S_ISLNK(status.st_mode)) {
      throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                      "CitizenSDK storage path must not contain symbolic links");
    }
    if (created && ::fsync(current.get()) != 0) {
      throw HostError(CITIZENSDK_ERROR_STORAGE,
                      "CitizenSDK storage parent could not be synchronized");
    }
    UniqueFd next(::openat(current.get(), name.c_str(),
                           O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
    if (next.get() < 0) {
      throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                      "CitizenSDK storage directory changed during validation");
    }
    struct stat opened {};
    if (::fstat(next.get(), &opened) != 0 || !S_ISDIR(opened.st_mode) ||
        opened.st_dev != status.st_dev || opened.st_ino != status.st_ino) {
      throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                      "CitizenSDK storage directory identity changed during validation");
    }
    current.reset(next.release());
  }
  struct stat final_directory {};
  if (::fstat(current.get(), &final_directory) != 0 ||
      !S_ISDIR(final_directory.st_mode) ||
      final_directory.st_uid != ::geteuid() ||
      ::fchmod(current.get(), 0700) != 0) {
    throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                    "CitizenSDK storage permissions could not be enforced");
  }
  return current.release();
}

SQLiteStore::SQLiteStore(const std::filesystem::path &directory,
                         const char *file_name) {
  require(file_name != nullptr && file_name[0] != '\0' &&
              std::strchr(file_name, '/') == nullptr &&
              std::strchr(file_name, '\\') == nullptr,
          CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK SQLite file name is invalid");
  file_name_ = file_name;
  UniqueFd directory_handle(open_private_directory(directory));
  directory_fd_ = directory_handle.release();
  try {
    // 在SQLite看到路径之前，预检所有现有的SQLite伴侣。 SQLITE_OPEN_NOFOLLOW保护主数据库最终组件； 描述符支援的私有目录和重复的inode检查保护 数据库、回滚日志、WAL和共享内存文件之前和 在SQLite创建日志状态后。
    // Preflight all existing SQLite companions before SQLite sees the path.
    // SQLITE_OPEN_NOFOLLOW protects the main database final component; the
    // descriptor-backed private directory and repeated inode checks protect
    // the database, rollback journal, WAL and shared-memory files before and
    // after SQLite creates journal state.
    enforce_file_permissions();
    vfs_ = std::make_unique<OpenAtSQLiteVfs>(directory_fd_, file_name_);
    const int flags = SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE |
                      SQLITE_OPEN_FULLMUTEX | SQLITE_OPEN_PRIVATECACHE |
                      SQLITE_OPEN_NOFOLLOW;
    if (sqlite3_open_v2(file_name_.c_str(), &database_, flags,
                        vfs_->name()) != SQLITE_OK ||
        database_ == nullptr) {
      sqlite3 *failed = database_;
      database_ = nullptr;
      HostError error = sqlite_error(
          failed, "CitizenSDK state store could not be opened");
      if (failed != nullptr) sqlite3_close_v2(failed);
      throw error;
    }
    enforce_file_permissions();
    configure_connection(database_);
    enforce_file_permissions();
  } catch (...) {
    close();
    throw;
  }
}

SQLiteStore::~SQLiteStore() { close(); }

void SQLiteStore::close() noexcept {
  std::lock_guard<std::recursive_mutex> guard(lock_);
  if (database_ != nullptr) {
    if (sqlite3_close(database_) != SQLITE_OK) std::terminate();
    database_ = nullptr;
  }
  vfs_.reset();
  if (directory_fd_ >= 0) {
    ::close(directory_fd_);
    directory_fd_ = -1;
  }
}

void SQLiteStore::enforce_file_permissions() {
  if (directory_fd_ < 0) {
    throw HostError(CITIZENSDK_ERROR_STORAGE,
                    "CitizenSDK state directory is closed");
  }
  const std::array<std::string, 4> names{
      file_name_, file_name_ + "-journal", file_name_ + "-wal",
      file_name_ + "-shm"};
  for (const auto &name : names) {
    struct stat path_status {};
    if (::fstatat(directory_fd_, name.c_str(), &path_status,
                  AT_SYMLINK_NOFOLLOW) != 0) {
      if (errno == ENOENT) continue;
      throw HostError(CITIZENSDK_ERROR_STORAGE,
                      "CitizenSDK database companion could not be inspected");
    }
    if (!S_ISREG(path_status.st_mode) || S_ISLNK(path_status.st_mode) ||
        path_status.st_nlink != 1 || path_status.st_uid != ::geteuid()) {
      throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                      "CitizenSDK database companion is not a private regular file");
    }
    UniqueFd file(::openat(directory_fd_, name.c_str(),
                           O_RDWR | O_CLOEXEC | O_NOFOLLOW));
    if (file.get() < 0) {
      throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                      "CitizenSDK database companion could not be locked safely");
    }
    struct stat opened {}, confirmed {};
    const bool valid = ::fstat(file.get(), &opened) == 0 &&
        S_ISREG(opened.st_mode) && opened.st_nlink == 1 &&
        opened.st_uid == ::geteuid() && ::fchmod(file.get(), 0600) == 0 &&
        ::fstatat(directory_fd_, name.c_str(), &confirmed,
                  AT_SYMLINK_NOFOLLOW) == 0 && S_ISREG(confirmed.st_mode) &&
        confirmed.st_nlink == 1 && confirmed.st_uid == ::geteuid() &&
        opened.st_dev == confirmed.st_dev && opened.st_ino == confirmed.st_ino;
    if (!valid) {
      throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                      "CitizenSDK database companion changed during validation");
    }
  }
  if (database_ != nullptr) {
    int moved = 1;
    const int code = sqlite3_file_control(
        database_, "main", SQLITE_FCNTL_HAS_MOVED, &moved);
    if (code != SQLITE_OK || moved != 0) {
      throw HostError(CITIZENSDK_ERROR_PERMISSION_DENIED,
                      "CitizenSDK database identity changed while open");
    }
  }
}

void SQLiteStore::execute(sqlite3 *database, const char *sql) {
  if (sqlite3_exec(database, sql, nullptr, nullptr, nullptr) != SQLITE_OK) {
    throw sqlite_error(database, "CitizenSDK SQLite command failed");
  }
}

}  // namespace citizen_sdk::linux

// 管理Linux相机采集、二维码识别及等待设备排空的停止流程。 / Manage Linux camera capture, QR recognition, and stop operations that await device draining.
#include <algorithm>
#include <condition_variable>
#include <deque>
#include <optional>
#include <atomic>
#include <cstring>
#include <cerrno>
#include <chrono>
#include <mutex>
#include <sys/ioctl.h>
#include <linux/videodev2.h>
#include <thread>
#include <utility>
#if CITIZENSDK_ENABLE_QR_CAPTURE
#include <gdk-pixbuf/gdk-pixbuf.h>
#include <sys/mman.h>
#include <fcntl.h>
#include <unistd.h>
#include <gst/app/gstappsink.h>
#include <gst/gst.h>
#include <gst/video/video.h>
#endif
namespace citizen_sdk::linux {

QrFrame copy_qr_frame(const uint8_t *data, std::size_t size, uint32_t width,
                      uint32_t height, int64_t stride, bool bgrx) {
  const uint64_t pitch = stride < 0 ? static_cast<uint64_t>(-(stride + 1)) + 1
                                   : static_cast<uint64_t>(stride);
  require(data != nullptr && width > 0 && width <= 4096 && height > 0 && height <= 4096 &&
              pitch >= static_cast<uint64_t>(width) * 4 && pitch <= 64U * 1024U * 1024U &&
              size <= 64U * 1024U * 1024U &&
              static_cast<uint64_t>(height - 1) * pitch + static_cast<uint64_t>(width) * 4 <= size,
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "摄像头像素边界无效");
  QrFrame result; result.width = width; result.height = height;
  const auto count = static_cast<std::size_t>(width) * height;
  result.rgba.resize(count * 4); result.luminance.resize(count);
  for (uint32_t y = 0; y < height; ++y) {
    const auto source_row = stride < 0 ? height - 1 - y : y;
    const auto *row = data + static_cast<std::size_t>(source_row) * static_cast<std::size_t>(pitch);
    for (uint32_t x = 0; x < width; ++x) {
      const auto offset = static_cast<std::size_t>(y) * width + x;
      const auto *pixel = row + static_cast<std::size_t>(x) * 4;
      auto *rgba = result.rgba.data() + offset * 4;
      rgba[0] = pixel[bgrx ? 2 : 0]; rgba[1] = pixel[1]; rgba[2] = pixel[bgrx ? 0 : 2];
      rgba[3] = bgrx ? 255 : pixel[3];
      result.luminance[offset] = static_cast<uint8_t>(
          (77U * rgba[0] + 150U * rgba[1] + 29U * rgba[2]) >> 8);
    }
  }
  return result;
}
struct QrCamera::Impl final {
  Frame frame;
  Failure failure;
  std::atomic<bool> stopping{false};
  std::thread worker;
  std::mutex control_lock;
#if CITIZENSDK_ENABLE_QR_CAPTURE
  GstElement *control_source{}; // 由采集线程持有；控制锁覆盖借用及退役。 / Held by the collection thread; the control lock covers borrowing and decommissioning.
#endif
  Impl(Frame value, Failure error) : frame(std::move(value)), failure(std::move(error)) {}
  void run() noexcept {
#if CITIZENSDK_ENABLE_QR_CAPTURE
    GstDeviceMonitor *monitor = nullptr;
    GstElement *pipeline = nullptr;
    GstBus *bus = nullptr;
    GList *devices = nullptr;
    try {
      GError *error = nullptr;
      if (!gst_init_check(nullptr, nullptr, &error)) {
        if (error != nullptr) g_error_free(error);
        throw HostError(CITIZENSDK_ERROR_UNAVAILABLE, "GStreamer 摄像头运行环境不可用");
      }
      monitor = gst_device_monitor_new();
      require(monitor != nullptr, CITIZENSDK_ERROR_UNAVAILABLE, "摄像头枚举不可用");
      GstCaps *filter = gst_caps_from_string("video/x-raw");
      const guint filter_id = gst_device_monitor_add_filter(monitor, "Video/Source", filter);
      gst_caps_unref(filter);
      require(filter_id != 0 && gst_device_monitor_start(monitor),
              CITIZENSDK_ERROR_UNAVAILABLE, "无法枚举摄像头，请检查设备与权限");
      devices = gst_device_monitor_get_devices(monitor);
      require(devices != nullptr, CITIZENSDK_ERROR_UNAVAILABLE, "未发现可用摄像头");
      pipeline = gst_pipeline_new(nullptr);
      require(pipeline != nullptr, CITIZENSDK_ERROR_UNAVAILABLE, "无法创建摄像头管线");
      GstElement *source = gst_device_create_element(GST_DEVICE(devices->data), nullptr);
      require(source != nullptr, CITIZENSDK_ERROR_UNAVAILABLE, "无法打开摄像头，请检查设备权限");
      gst_bin_add(GST_BIN(pipeline), source);
      { std::lock_guard<std::mutex> guard(control_lock); control_source = source; }
      auto add = [&](const char *factory) {
        GstElement *element = gst_element_factory_make(factory, nullptr);
        require(element != nullptr, CITIZENSDK_ERROR_UNAVAILABLE, "缺少正式 GStreamer 采集组件");
        gst_bin_add(GST_BIN(pipeline), element);
        return element;
      };
      GstElement *convert = add("videoconvert");
      GstElement *scale = add("videoscale");
      GstElement *caps_filter = add("capsfilter");
      GstElement *sink = add("appsink");
      GstCaps *caps = gst_caps_from_string("video/x-raw,format=RGBA,width=640,height=480");
      g_object_set(caps_filter, "caps", caps, nullptr);
      gst_caps_unref(caps);
      g_object_set(sink, "max-buffers", 1U, "drop", TRUE, "sync", FALSE, nullptr);
      require(gst_element_link_many(source, convert, scale, caps_filter, sink, nullptr),
              CITIZENSDK_ERROR_UNAVAILABLE, "摄像头像素格式无法转换");
      bus = gst_element_get_bus(pipeline);
      require(bus != nullptr &&
                  gst_element_set_state(pipeline, GST_STATE_PLAYING) != GST_STATE_CHANGE_FAILURE,
              CITIZENSDK_ERROR_UNAVAILABLE, "摄像头启动被拒绝");
      auto last_frame = std::chrono::steady_clock::now();
      while (!stopping.load()) {
        GstMessage *message = gst_bus_pop_filtered(bus,
            static_cast<GstMessageType>(GST_MESSAGE_ERROR | GST_MESSAGE_EOS));
        if (message != nullptr) {
          gst_message_unref(message);
          throw HostError(CITIZENSDK_ERROR_UNAVAILABLE, "摄像头断开或采集失败");
        }
        GstSample *sample = gst_app_sink_try_pull_sample(GST_APP_SINK(sink), 50 * GST_MSECOND);
        if (sample == nullptr) {
          if (std::chrono::steady_clock::now() - last_frame > std::chrono::seconds(10))
            throw HostError(CITIZENSDK_ERROR_TIMEOUT, "摄像头未返回帧");
          continue;
        }
        last_frame = std::chrono::steady_clock::now();
        GstVideoInfo info{};
        GstVideoFrame video{};
        GstCaps *sample_caps = gst_sample_get_caps(sample);
        GstBuffer *buffer = gst_sample_get_buffer(sample);
        const bool valid = sample_caps != nullptr && buffer != nullptr &&
            gst_video_info_from_caps(&info, sample_caps) &&
            GST_VIDEO_INFO_FORMAT(&info) == GST_VIDEO_FORMAT_RGBA &&
            GST_VIDEO_INFO_WIDTH(&info) > 0 && GST_VIDEO_INFO_WIDTH(&info) <= 4096 &&
            GST_VIDEO_INFO_HEIGHT(&info) > 0 && GST_VIDEO_INFO_HEIGHT(&info) <= 4096 &&
            gst_video_frame_map(&video, &info, buffer, GST_MAP_READ);
        if (!valid) {
          gst_sample_unref(sample);
          throw HostError(CITIZENSDK_ERROR_INTEGRITY, "摄像头返回无效亮度帧");
        }
        QrFrame output;
        const gint stride = GST_VIDEO_FRAME_PLANE_STRIDE(&video, 0);
        const auto width = GST_VIDEO_INFO_WIDTH(&info);
        const auto height = GST_VIDEO_INFO_HEIGHT(&info);
        if (stride < width * 4) {
          gst_video_frame_unmap(&video); gst_sample_unref(sample);
          throw HostError(CITIZENSDK_ERROR_INTEGRITY, "摄像头行跨度无效");
        }
        try {
          const auto *pixels = static_cast<const uint8_t *>(GST_VIDEO_FRAME_PLANE_DATA(&video, 0));
          const auto base = reinterpret_cast<uintptr_t>(video.map[0].data);
          const auto address = reinterpret_cast<uintptr_t>(pixels);
          require(pixels != nullptr && address >= base && address - base <= video.map[0].size,
                  CITIZENSDK_ERROR_INTEGRITY, "摄像头像素映射无效");
          output = copy_qr_frame(pixels, video.map[0].size - static_cast<std::size_t>(address - base),
              static_cast<uint32_t>(width), static_cast<uint32_t>(height), stride, false);
        } catch (...) {
          gst_video_frame_unmap(&video); gst_sample_unref(sample); throw;
        }
        gst_video_frame_unmap(&video); gst_sample_unref(sample);
        if (!stopping.load()) frame(std::move(output));
      }
    } catch (const HostError &error) {
      if (!stopping.load()) { try { failure(error.code(), error.what()); } catch (...) {} }
    } catch (...) {
      if (!stopping.load()) { try { failure(CITIZENSDK_ERROR_INTERNAL, "摄像头采集失败"); } catch (...) {} }
    }
    { std::lock_guard<std::mutex> guard(control_lock); control_source = nullptr; }
    if (pipeline != nullptr) gst_element_set_state(pipeline, GST_STATE_NULL);
    if (bus != nullptr) gst_object_unref(bus);
    if (pipeline != nullptr) gst_object_unref(pipeline);
    if (devices != nullptr) g_list_free_full(devices, g_object_unref);
    if (monitor != nullptr) { gst_device_monitor_stop(monitor); gst_object_unref(monitor); }
#else
    try { failure(CITIZENSDK_ERROR_UNSUPPORTED, "此构建未启用GStreamer摄像采集"); } catch (...) {}
#endif
  }
};
QrCamera::QrCamera(Frame frame, Failure failure)
    : impl_(std::make_unique<Impl>(std::move(frame), std::move(failure))) {
  require(impl_->frame && impl_->failure, CITIZENSDK_ERROR_INVALID_ARGUMENT, "采集回调不能为空");
}
QrCamera::~QrCamera() { stop(); }
void QrCamera::start() {
  require(!impl_->worker.joinable(), CITIZENSDK_ERROR_INVALID_STATE, "相机已经启动");
  impl_->stopping.store(false);
  impl_->worker = std::thread([this] { impl_->run(); });
}

citizensdk_error_code_t QrCamera::set_torch(bool enabled) noexcept {
#if CITIZENSDK_ENABLE_QR_CAPTURE
  try {
    std::lock_guard<std::mutex> guard(impl_->control_lock);
    if (impl_->stopping.load() || !impl_->control_source) return CITIZENSDK_ERROR_NOT_READY;
    auto *object = G_OBJECT(impl_->control_source);
    const auto *property = g_object_class_find_property(G_OBJECT_GET_CLASS(object), "device-fd");
    if (!property || !G_IS_PARAM_SPEC_INT(property)) return CITIZENSDK_ERROR_UNSUPPORTED;
    gint descriptor = -1;
    g_object_get(object, "device-fd", &descriptor, nullptr);
    if (descriptor < 0) return CITIZENSDK_ERROR_NOT_READY;
    const auto failure = [] {
      return errno == EACCES || errno == EPERM ? CITIZENSDK_ERROR_PERMISSION_DENIED
          : errno == EINVAL || errno == ENOTTY ? CITIZENSDK_ERROR_UNSUPPORTED
          : errno == EBUSY ? CITIZENSDK_ERROR_BUSY : CITIZENSDK_ERROR_UNAVAILABLE;
    };
    v4l2_queryctrl query{}; query.id = V4L2_CID_FLASH_LED_MODE;
    if (ioctl(descriptor, VIDIOC_QUERYCTRL, &query) < 0) return failure();
    if ((query.flags & V4L2_CTRL_FLAG_DISABLED) != 0) return CITIZENSDK_ERROR_UNSUPPORTED;
    v4l2_control control{}; control.id = V4L2_CID_FLASH_LED_MODE;
    control.value = enabled ? V4L2_FLASH_LED_MODE_TORCH : V4L2_FLASH_LED_MODE_NONE;
    if (ioctl(descriptor, VIDIOC_S_CTRL, &control) < 0) return failure();
    control.value = -1;
    if (ioctl(descriptor, VIDIOC_G_CTRL, &control) < 0) return failure();
    return control.value == (enabled ? V4L2_FLASH_LED_MODE_TORCH : V4L2_FLASH_LED_MODE_NONE)
        ? CITIZENSDK_OK : CITIZENSDK_ERROR_INTEGRITY;
  } catch (...) { return CITIZENSDK_ERROR_INTERNAL; }
#else
  (void)enabled; return CITIZENSDK_ERROR_UNSUPPORTED;
#endif
}

void QrCamera::stop() noexcept {
  impl_->stopping.store(true);
  if (impl_->worker.joinable()) {
    if (impl_->worker.get_id() == std::this_thread::get_id()) std::terminate();
    impl_->worker.join();
  }
}

namespace {
citizensdk_error_code_t capture_image_error(citizensdk_qr_image_status_t code) {
  switch (code) {
    case CITIZENSDK_QR_IMAGE_NO_CODE: return CITIZENSDK_ERROR_NOT_FOUND;
    case CITIZENSDK_QR_IMAGE_LIBRARY_ERROR: return CITIZENSDK_ERROR_INTERNAL;
    default: return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
}
std::vector<uint8_t> capture_document(citizensdk_handle_t sdk, const uint8_t *bytes, std::size_t size, uint32_t purpose) {
  uint64_t required = 0;
  auto code = citizensdk_qr_parse(sdk, {bytes, size}, purpose, nullptr, 0, &required);
  if (code == CITIZENSDK_ERROR_BUSY) return {};
  require(code == CITIZENSDK_OK, code, "二维码解析失败");
  require(required > 0 && required <= 65536, CITIZENSDK_ERROR_INTEGRITY, "二维码文档大小无效");
  std::vector<uint8_t> result(static_cast<std::size_t>(required));
  const auto capacity = required;
  code = citizensdk_qr_parse(sdk, {bytes, size}, purpose, result.data(), capacity, &required);
  require(code == CITIZENSDK_OK, code, "二维码解析失败");
  require(required == capacity, CITIZENSDK_ERROR_INTEGRITY, "二维码文档复制期间变化");
  // 用途由同一次Core解析直接验证，平台不再解析JSON位图。 / The purpose is directly verified by the same Core parsing, and the platform no longer parses the JSON bitmap.
  return result;
}
void validate_capture_frame(const QrFrame &frame) {
  const auto pixels = static_cast<uint64_t>(frame.width) * frame.height;
  require(frame.width > 0 && frame.width <= 4096 && frame.height > 0 && frame.height <= 4096 &&
      frame.luminance.size() == pixels && frame.rgba.size() == pixels * 4 &&
      (frame.rotation_degrees == 0 || frame.rotation_degrees == 90 ||
       frame.rotation_degrees == 180 || frame.rotation_degrees == 270),
      CITIZENSDK_ERROR_INTEGRITY, "采集帧尺寸或像素数量无效");
}
}

struct QrCapture::Impl {
  struct Command { uint64_t id; uint32_t action; bool enabled; };
  citizensdk_handle_t sdk;
  uint64_t id;
  uint32_t purpose;
  citizensdk_qr_capture_callbacks_v1_t callbacks;
  QrReceiver receiver;
  std::shared_ptr<void> owner;
  Terminal terminal;
  Factory factory;
  mutable std::mutex mutex;
  std::condition_variable changed;
  std::deque<Command> commands;
  std::optional<QrFrame> first_frame;
  Device device;
  uint64_t generation{}, last_operation{};
  uint32_t width{}, height{}, rotation{};
  citizensdk_error_code_t device_error{CITIZENSDK_OK};
  bool started{}, opened{}, closing{}, ended{}, starting{}, paused{true}, torch_on{}, retained{};
  std::optional<Command> active_command;

  Impl(citizensdk_handle_t core, uint64_t identity, uint32_t use,
       citizensdk_qr_capture_callbacks_v1_t cb, std::shared_ptr<void> lease, Terminal done, Factory make)
      : sdk(core), id(identity), purpose(use), callbacks(cb), owner(std::move(lease)),
        terminal(std::move(done)), factory(std::move(make)) {
    require(sdk != 0 && id != 0 && purpose >= 1 && purpose <= 8 && owner && terminal && factory,
        CITIZENSDK_ERROR_INVALID_ARGUMENT, "采集资源参数无效");
    require(cb.struct_size == sizeof(cb) && cb.abi_version == CITIZENSDK_HOST_ABI_VERSION &&
        cb.opened && cb.document && cb.error && cb.control && cb.closed && cb.retain && cb.release,
        CITIZENSDK_ERROR_INVALID_ARGUMENT, "采集回调不完整");
    callbacks.retain(callbacks.context); retained = true;
  }
  ~Impl() { if (retained) callbacks.release(callbacks.context); }
  template<class Function> void notify(Function function) noexcept {
    try { function(); }
    catch (...) { std::lock_guard<std::mutex> guard(mutex); closing = true; paused = true; changed.notify_all(); }
  }
  void stopped_device() noexcept {
    if (!device.stop) return;
    if (torch_on && device.torch) {
      const auto code = device.torch(false);
      if (code != CITIZENSDK_OK) notify([&] { callbacks.error(callbacks.context, id, code); });
    }
    torch_on = false;
    // 后端stop的合同是noexcept且真正join；不能用Future完成标记代替设备排空。 / The backend stop contract is noexcept and actually joins; a completed Future cannot substitute for device draining.
    try { device.stop(); } catch (...) { std::terminate(); }
    device = {};
  }
};

QrCapture::QrCapture(citizensdk_handle_t sdk, uint64_t id, uint32_t purpose,
                     citizensdk_qr_capture_callbacks_v1_t callbacks, std::shared_ptr<void> owner, Terminal terminal)
    : QrCapture(sdk, id, purpose, callbacks, std::move(owner), std::move(terminal),
        [](QrCamera::Frame frame, QrCamera::Failure failure) {
          auto camera = std::make_shared<QrCamera>(std::move(frame), std::move(failure));
          return Device{[camera] { camera->start(); }, [camera] { camera->stop(); },
                        [camera](bool enabled) { return camera->set_torch(enabled); }};
        }) {}
QrCapture::QrCapture(citizensdk_handle_t sdk, uint64_t id, uint32_t purpose,
                     citizensdk_qr_capture_callbacks_v1_t callbacks, std::shared_ptr<void> owner, Terminal terminal, Factory factory)
    : impl_(std::make_unique<Impl>(sdk, id, purpose, callbacks, std::move(owner), std::move(terminal), std::move(factory))) {}
QrCapture::~QrCapture() = default;

void QrCapture::start() {
  std::lock_guard<std::mutex> guard(impl_->mutex);
  require(!impl_->started, CITIZENSDK_ERROR_INVALID_STATE, "采集资源已经启动");
  auto self = shared_from_this();
  // 这是随采集结束的有限设备工作线程，不是第二个后台监督器。 / This is the limited equipment work thread that ends with the collection, not the second background supervisor.
  std::thread worker([self] { self->run(); });
  impl_->started = true;
  worker.detach();
}
citizensdk_error_code_t QrCapture::control(uint64_t operation_id, uint32_t action, uint8_t enabled) {
  std::lock_guard<std::mutex> guard(impl_->mutex);
  if (operation_id == 0 || action < 1 || action > 4 || enabled > 1 || (action != 3 && enabled != 0))
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  if (impl_->ended) return CITIZENSDK_ERROR_NOT_FOUND;
  if (operation_id <= impl_->last_operation) return CITIZENSDK_ERROR_CONFLICT;
  if (action != 4 && impl_->closing) return CITIZENSDK_ERROR_CANCELLED;
  if (action != 4 && !impl_->opened) return CITIZENSDK_ERROR_NOT_READY;
  if (action != 4 && impl_->commands.size() + (impl_->active_command ? 1U : 0U) >= 64) return CITIZENSDK_ERROR_QUEUE_FULL;
  if (action == 4) { impl_->closing = true; impl_->paused = true; }
  else {
    impl_->commands.push_back({operation_id, action, enabled != 0});
    if (action == 1) impl_->paused = true; // 接纳暂停后不再开始新的公开交付。 / No new public delivery will be started after the acceptance suspension.
  }
  impl_->last_operation = operation_id;
  impl_->changed.notify_all();
  return CITIZENSDK_OK;
}
void QrCapture::request_close() noexcept {
  std::lock_guard<std::mutex> guard(impl_->mutex);
  impl_->closing = true; impl_->paused = true; impl_->changed.notify_all();
}
bool QrCapture::closed() const noexcept {
  std::lock_guard<std::mutex> guard(impl_->mutex); return impl_->ended;
}
void QrCapture::fail(uint64_t generation, citizensdk_error_code_t code) noexcept {
  std::lock_guard<std::mutex> guard(impl_->mutex);
  if (impl_->ended || generation != impl_->generation) return;
  impl_->device_error = code == CITIZENSDK_OK ? CITIZENSDK_ERROR_INTEGRITY : code;
  impl_->closing = true; impl_->paused = true; impl_->changed.notify_all();
}
void QrCapture::receive(uint64_t generation, QrFrame frame) noexcept {
  try { validate_capture_frame(frame); }
  catch (...) { fail(generation, CITIZENSDK_ERROR_INTEGRITY); return; }
  try {
    {
      std::lock_guard<std::mutex> guard(impl_->mutex);
      if (impl_->closing || impl_->ended || generation != impl_->generation) return;
      if (impl_->width != 0) {
        if (frame.width != impl_->width || frame.height != impl_->height || frame.rotation_degrees != impl_->rotation) {
          impl_->device_error = CITIZENSDK_ERROR_INTEGRITY;
          impl_->closing = true; impl_->paused = true; impl_->changed.notify_all(); return;
        }
      }
      if (impl_->starting) {
        if (!impl_->first_frame) impl_->first_frame = std::move(frame);
        impl_->changed.notify_all(); return;
      }
      if (impl_->paused) return;
    }
    const citizensdk_qr_frame_v1_t value{sizeof(citizensdk_qr_frame_v1_t), CITIZENSDK_HOST_ABI_VERSION,
        frame.width, frame.height, frame.rotation_degrees, 0, generation,
        {frame.rgba.data(), frame.rgba.size()}, {frame.luminance.data(), frame.luminance.size()}};
    if (impl_->callbacks.frame) impl_->notify([&] { impl_->callbacks.frame(impl_->callbacks.context, impl_->id, &value); });
    {
      std::lock_guard<std::mutex> guard(impl_->mutex);
      if (impl_->closing || impl_->paused || generation != impl_->generation) return;
    }
    size_t required = 0;
    auto status = citizensdk_qr_image_decode_luminance(frame.luminance.data(), frame.luminance.size(),
        frame.width, frame.height, frame.width, nullptr, 0, &required);
    if (status == CITIZENSDK_QR_IMAGE_NO_CODE) return;
    require(status == CITIZENSDK_QR_IMAGE_OK || status == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL,
        capture_image_error(status), "二维码图像识别失败");
    require(required > 0 && required <= 2331, CITIZENSDK_ERROR_INTEGRITY, "二维码图像结果大小无效");
    std::vector<uint8_t> text(required);
    status = citizensdk_qr_image_decode_luminance(frame.luminance.data(), frame.luminance.size(),
        frame.width, frame.height, frame.width, text.data(), text.size(), &required);
    require(status == CITIZENSDK_QR_IMAGE_OK, capture_image_error(status), "二维码图像复制失败");
    require(required == text.size(), CITIZENSDK_ERROR_INTEGRITY, "二维码图像复制大小变化");
    const auto restored = impl_->receiver.receive(text.data(), text.size());
    if (restored.empty()) return;
    const auto document = capture_document(impl_->sdk, restored.data(), restored.size(), impl_->purpose);
    if (document.empty()) return;
    {
      std::lock_guard<std::mutex> guard(impl_->mutex);
      if (impl_->closing || impl_->paused || generation != impl_->generation) return;
    }
    impl_->notify([&] { impl_->callbacks.document(impl_->callbacks.context, impl_->id, generation, {document.data(), document.size()}); });
  } catch (const HostError &error) {
    bool deliver = false;
    { std::lock_guard<std::mutex> guard(impl_->mutex); deliver = !impl_->closing && !impl_->paused && generation == impl_->generation; }
    if (deliver) impl_->notify([&] { impl_->callbacks.error(impl_->callbacks.context, impl_->id, error.code()); });
  } catch (...) { fail(generation, CITIZENSDK_ERROR_INTERNAL); }
}

void QrCapture::run() noexcept {
  auto &state = *impl_;
  const auto start_device = [&](bool opening) -> std::optional<QrFrame> {
    uint64_t generation = 0;
    {
      std::lock_guard<std::mutex> guard(state.mutex);
      if (state.closing) return {};
      if (!opening && std::any_of(state.commands.begin(), state.commands.end(),
          [](const Impl::Command &command) { return command.action == 1; })) return {};
      require(state.generation != UINT64_MAX, CITIZENSDK_ERROR_UNAVAILABLE, "采集代际耗尽");
      generation = ++state.generation; state.starting = true;
      state.paused = false; state.first_frame.reset();
    }
    std::weak_ptr<QrCapture> weak = shared_from_this();
    state.device = state.factory(
        [weak, generation](QrFrame frame) { if (auto self = weak.lock()) self->receive(generation, std::move(frame)); },
        [weak, generation](citizensdk_error_code_t code, std::string) { if (auto self = weak.lock()) self->fail(generation, code); });
    require(state.device.start && state.device.stop && state.device.torch, CITIZENSDK_ERROR_INTEGRITY, "采集后端不完整");
    state.device.start();
    std::unique_lock<std::mutex> guard(state.mutex);
    state.changed.wait(guard, [&] { return state.first_frame.has_value() || state.closing || (!opening && state.paused); });
    std::optional<QrFrame> frame;
    if (state.first_frame.has_value()) frame.emplace(std::move(*state.first_frame));
    state.first_frame.reset();
    if (opening) state.paused = true;
    state.starting = false;
    return frame;
  };
  try {
    auto first = start_device(true);
    { std::lock_guard<std::mutex> guard(state.mutex); state.paused = true; }
    state.stopped_device();
    bool publish = false;
    { std::lock_guard<std::mutex> guard(state.mutex); publish = first.has_value() && !state.closing; state.opened = publish;
      if (publish) { state.width = first->width; state.height = first->height; state.rotation = first->rotation_degrees; } }
    if (publish) {
      state.notify([&] { state.callbacks.opened(state.callbacks.context, state.id, CITIZENSDK_OK,
          first->width, first->height, first->rotation_degrees); });
      bool preview = false;
      { std::lock_guard<std::mutex> guard(state.mutex); preview = !state.closing; }
      if (preview && state.callbacks.frame) {
        const citizensdk_qr_frame_v1_t frame{sizeof(citizensdk_qr_frame_v1_t), CITIZENSDK_HOST_ABI_VERSION,
          first->width, first->height, first->rotation_degrees, 0, state.generation,
          {first->rgba.data(), first->rgba.size()}, {first->luminance.data(), first->luminance.size()}};
        state.notify([&] { state.callbacks.frame(state.callbacks.context, state.id, &frame); });
      }
    }
    for (;;) {
      Impl::Command command{};
      {
        std::unique_lock<std::mutex> guard(state.mutex);
        state.changed.wait(guard, [&] { return state.closing || !state.commands.empty(); });
        if (state.closing) break;
        command = state.commands.front(); state.commands.pop_front(); state.active_command = command;
      }
      citizensdk_error_code_t code = CITIZENSDK_OK;
      if (command.action == 1) {
        { std::lock_guard<std::mutex> guard(state.mutex); state.paused = true; }
        state.stopped_device();
      } else if (command.action == 2) {
        bool active = false;
        { std::lock_guard<std::mutex> guard(state.mutex); active = !state.paused && static_cast<bool>(state.device.stop); }
        if (!active) {
          auto frame = start_device(false);
          bool running = false;
          { std::lock_guard<std::mutex> guard(state.mutex); running = frame.has_value() && !state.closing && !state.paused; }
          if (!running) {
            state.stopped_device();
            std::lock_guard<std::mutex> guard(state.mutex);
            code = state.device_error == CITIZENSDK_OK ? CITIZENSDK_ERROR_CANCELLED : state.device_error;
          }
          // 首帧由后续正常帧持续发布；不在worker内并行调用receive形成第二帧处理线程。 / The first frame is continuously released by the subsequent normal frame; the second frame processing thread is not called in parallel within the worker.
        }
      } else if (command.action == 3) {
        code = state.device.torch ? state.device.torch(command.enabled) : CITIZENSDK_ERROR_NOT_READY;
        if (code == CITIZENSDK_OK) state.torch_on = command.enabled;
      }
      state.notify([&] { state.callbacks.control(state.callbacks.context, state.id, command.id, code); });
      { std::lock_guard<std::mutex> guard(state.mutex); state.active_command.reset(); }
    }
  } catch (const HostError &error) {
    std::lock_guard<std::mutex> guard(state.mutex); state.device_error = error.code(); state.closing = true; state.paused = true;
  } catch (...) {
    std::lock_guard<std::mutex> guard(state.mutex); state.device_error = CITIZENSDK_ERROR_INTERNAL; state.closing = true; state.paused = true;
  }
  state.stopped_device();
  state.receiver.close(); // 物理采集排空后归还接收器，暂停期间保留已接收分片。 / Return the receiver after physical capture drains, retaining received fragments while paused.
  std::deque<Impl::Command> cancelled;
  std::optional<Impl::Command> interrupted;
  citizensdk_error_code_t terminal_code = CITIZENSDK_OK;
  bool opened = false;
  {
    std::lock_guard<std::mutex> guard(state.mutex);
    cancelled.swap(state.commands); interrupted = std::move(state.active_command); state.active_command.reset();
    terminal_code = state.device_error; opened = state.opened;
    state.ended = true; state.first_frame.reset();
  }
  if (!opened) state.notify([&] { state.callbacks.opened(state.callbacks.context, state.id,
      terminal_code == CITIZENSDK_OK ? CITIZENSDK_ERROR_CANCELLED : terminal_code, 0, 0, 0); });
  if (interrupted) state.notify([&] { state.callbacks.control(state.callbacks.context, state.id, interrupted->id,
      terminal_code == CITIZENSDK_OK ? CITIZENSDK_ERROR_CANCELLED : terminal_code); });
  for (const auto &command : cancelled)
    state.notify([&] { state.callbacks.control(state.callbacks.context, state.id, command.id, CITIZENSDK_ERROR_CANCELLED); });
  if (terminal_code != CITIZENSDK_OK) state.notify([&] { state.callbacks.error(state.callbacks.context, state.id, terminal_code); });
  state.notify([&] { state.callbacks.closed(state.callbacks.context, state.id, terminal_code); });
  // 先移出Host表并归还服务租约，再执行最后context.release；此后不再访问Core/Host。 / First move out of the Host table and return the service lease, and then execute the final context.release; after that, Core/Host will no longer be accessed.
  try { state.terminal(state.id); } catch (...) { std::terminate(); }
  state.terminal = {}; state.owner.reset();
  if (state.retained) { state.retained = false; state.callbacks.release(state.callbacks.context); }
}

QrFrame decode_qr_image_pixels(citizensdk_bytes_view_t encoded) {
  require(encoded.data && encoded.len > 0 && encoded.len <= 16U * 1024U * 1024U,
      CITIZENSDK_ERROR_INVALID_ARGUMENT, "图片输入长度无效");
#if CITIZENSDK_ENABLE_QR_CAPTURE
  const bool png = encoded.len >= 8 && std::memcmp(encoded.data, "\x89PNG\r\n\x1a\n", 8) == 0;
  const bool jpeg = encoded.len >= 2 && encoded.data[0] == 0xff && encoded.data[1] == 0xd8;
  const bool bmp = encoded.len >= 2 && encoded.data[0] == 'B' && encoded.data[1] == 'M';
  require(png || jpeg || bmp, CITIZENSDK_ERROR_UNSUPPORTED, "此平台不支持该图片格式");
  if (png) {
    // 只排除动画容器，不实现PNG解码；像素/格式/尺寸仍交唯一系统解码器。 / Only the animation container is excluded, and PNG decoding is not realized; the pixel/format/size is still handed over to the unique system decoder.
    std::size_t offset = 8;
    while (encoded.len - offset >= 12) {
      const uint64_t length = (static_cast<uint64_t>(encoded.data[offset]) << 24) |
          (static_cast<uint64_t>(encoded.data[offset + 1]) << 16) |
          (static_cast<uint64_t>(encoded.data[offset + 2]) << 8) | encoded.data[offset + 3];
      require(length <= encoded.len - offset - 12, CITIZENSDK_ERROR_DECODE, "图片块被截断");
      require(std::memcmp(encoded.data + offset + 4, "acTL", 4) != 0, CITIZENSDK_ERROR_UNSUPPORTED, "此平台不支持动画图片");
      offset += static_cast<std::size_t>(length) + 12;
    }
  }
  // 匿名内存描述符供系统尺寸探测使用，不落盘、不创建产品或缓存目录；先封存再解码。 / An anonymous memory descriptor is used for system size detection. It does not drop disks, does not create products or cache directories; it is sealed first and then decoded.
  struct Descriptor { int value{-1}; ~Descriptor() { if (value >= 0) ::close(value); } } descriptor;
  descriptor.value = memfd_create("citizensdk-image", MFD_CLOEXEC | MFD_ALLOW_SEALING);
  require(descriptor.value >= 0, errno == ENOSYS ? CITIZENSDK_ERROR_UNSUPPORTED : CITIZENSDK_ERROR_UNAVAILABLE,
      "图片内存描述符不可用");
  std::size_t offset = 0;
  while (offset < encoded.len) {
    const auto written = ::write(descriptor.value, encoded.data + offset, static_cast<std::size_t>(encoded.len) - offset);
    if (written < 0 && errno == EINTR) continue;
    require(written > 0, CITIZENSDK_ERROR_UNAVAILABLE, "图片内存写入失败");
    offset += static_cast<std::size_t>(written);
  }
  require(fcntl(descriptor.value, F_ADD_SEALS, F_SEAL_WRITE | F_SEAL_GROW | F_SEAL_SHRINK | F_SEAL_SEAL) == 0,
      CITIZENSDK_ERROR_UNAVAILABLE, "图片输入无法封存");
  const auto path = std::string("/proc/self/fd/") + std::to_string(descriptor.value);
  gint width = 0, height = 0;
  auto *format = gdk_pixbuf_get_file_info(path.c_str(), &width, &height);
  require(format && width > 0 && width <= 4096 && height > 0 && height <= 4096,
      CITIZENSDK_ERROR_DECODE, "图片尺寸无效或超过上限");
  gchar *format_name = gdk_pixbuf_format_get_name(format);
  const bool supported = format_name && (std::strcmp(format_name, "png") == 0 ||
      std::strcmp(format_name, "jpeg") == 0 || std::strcmp(format_name, "bmp") == 0);
  g_free(format_name);
  require(supported, CITIZENSDK_ERROR_UNSUPPORTED, "系统识别出不支持的图片格式");
  struct Pixbuf { GdkPixbuf *value{}; ~Pixbuf() { if (value) g_object_unref(value); } } pixels;
  GError *error = nullptr;
  pixels.value = gdk_pixbuf_new_from_file(path.c_str(), &error);
  const bool failed = error != nullptr;
  if (error) g_error_free(error); // 不回传可能带原始输入/路径的系统错误文本。 / Do not return the system error text that may have the original input/path.
  require(pixels.value != nullptr && !failed, CITIZENSDK_ERROR_DECODE, "系统图片解码失败");
  require(gdk_pixbuf_get_width(pixels.value) == width && gdk_pixbuf_get_height(pixels.value) == height &&
      gdk_pixbuf_get_bits_per_sample(pixels.value) == 8 &&
      gdk_pixbuf_get_colorspace(pixels.value) == GDK_COLORSPACE_RGB,
      CITIZENSDK_ERROR_INTEGRITY, "图片解码事实与尺寸探测不一致");
  const gint channels = gdk_pixbuf_get_n_channels(pixels.value), stride = gdk_pixbuf_get_rowstride(pixels.value);
  const auto *data = gdk_pixbuf_read_pixels(pixels.value);
  const auto length = gdk_pixbuf_get_byte_length(pixels.value);
  require(data && (channels == 3 || channels == 4) && stride >= width * channels &&
      static_cast<uint64_t>(height - 1) * static_cast<uint64_t>(stride) +
          static_cast<uint64_t>(width * channels) <= length,
      CITIZENSDK_ERROR_INTEGRITY, "系统图片缓冲被截断");
  QrFrame frame; frame.width = static_cast<uint32_t>(width); frame.height = static_cast<uint32_t>(height);
  const auto count = static_cast<std::size_t>(width) * static_cast<std::size_t>(height);
  frame.rgba.resize(count * 4); frame.luminance.resize(count);
  for (gint y = 0; y < height; ++y) for (gint x = 0; x < width; ++x) {
    const auto *pixel = data + static_cast<std::size_t>(y) * static_cast<std::size_t>(stride) +
        static_cast<std::size_t>(x) * static_cast<std::size_t>(channels);
    const auto index = static_cast<std::size_t>(y) * static_cast<std::size_t>(width) + static_cast<std::size_t>(x);
    frame.rgba[index * 4] = pixel[0]; frame.rgba[index * 4 + 1] = pixel[1]; frame.rgba[index * 4 + 2] = pixel[2];
    frame.rgba[index * 4 + 3] = channels == 4 ? pixel[3] : 255;
    frame.luminance[index] = static_cast<uint8_t>((77U * pixel[0] + 150U * pixel[1] + 29U * pixel[2]) >> 8);
  }
  return frame;
#else
  (void)encoded;
  throw HostError(CITIZENSDK_ERROR_UNSUPPORTED, "此构建未启用系统图片解码");
#endif
}

std::vector<uint8_t> decode_qr_image_documents(citizensdk_handle_t sdk,
                                              citizensdk_bytes_view_t encoded, uint32_t purpose) {
  require(sdk != 0 && purpose >= 1 && purpose <= 8, CITIZENSDK_ERROR_INVALID_ARGUMENT, "图像用途无效");
  auto frame = decode_qr_image_pixels(encoded);
  validate_capture_frame(frame);
  size_t required = 0;
  auto code = citizensdk_qr_image_decode_luminance_all(frame.luminance.data(), frame.luminance.size(),
      frame.width, frame.height, frame.width, nullptr, 0, &required);
  if (code == CITIZENSDK_QR_IMAGE_NO_CODE) return std::vector<uint8_t>(4, 0);
  require(code == CITIZENSDK_QR_IMAGE_OK || code == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL,
      capture_image_error(code), "图片二维码识别失败");
  require(required >= 4 && required <= 4 + 64 * (4 + 2331), CITIZENSDK_ERROR_INTEGRITY, "多码结果超过上限");
  std::vector<uint8_t> packet(required);
  code = citizensdk_qr_image_decode_luminance_all(frame.luminance.data(), frame.luminance.size(),
      frame.width, frame.height, frame.width, packet.data(), packet.size(), &required);
  require(code == CITIZENSDK_QR_IMAGE_OK, capture_image_error(code), "多码复制失败");
  require(required == packet.size(), CITIZENSDK_ERROR_INTEGRITY, "多码复制大小变化");
  std::size_t offset = 0;
  const auto read_u32 = [&]() {
    require(packet.size() - offset >= 4, CITIZENSDK_ERROR_INTEGRITY, "多码长度被截断");
    const uint32_t value = static_cast<uint32_t>(packet[offset]) |
        (static_cast<uint32_t>(packet[offset + 1]) << 8) | (static_cast<uint32_t>(packet[offset + 2]) << 16) |
        (static_cast<uint32_t>(packet[offset + 3]) << 24);
    offset += 4; return value;
  };
  const auto count = read_u32();
  require(count <= 64, CITIZENSDK_ERROR_INTEGRITY, "多码数量超过上限");
  std::vector<uint8_t> output;
  const auto append_u32 = [&](uint32_t value) {
    for (unsigned shift = 0; shift < 32; shift += 8) output.push_back(static_cast<uint8_t>(value >> shift));
  };
  append_u32(count);
  for (uint32_t index = 0; index < count; ++index) {
    const auto length = read_u32();
    require(length > 0 && length <= 2331 && packet.size() - offset >= length,
        CITIZENSDK_ERROR_INTEGRITY, "多码文本大小无效");
    const auto document = capture_document(sdk, packet.data() + offset, length, purpose);
    offset += length;
    append_u32(static_cast<uint32_t>(document.size()));
    output.insert(output.end(), document.begin(), document.end());
  }
  require(offset == packet.size() && output.size() <= 4U * 1024U * 1024U + 260,
      CITIZENSDK_ERROR_INTEGRITY, "多码结果闭集无效");
  return output;
}
}  // namespace citizen_sdk::linux

// 实现桌面宿主请求登记、资源租用及Core实例生命周期协调。 / Realize desktop host request registration, resource rental and Core instance lifecycle coordination.

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstring>
#include <exception>
#include <filesystem>
#include <iterator>
#include <limits>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <unordered_map>
#include <glib.h>

namespace citizen_sdk::linux {
namespace {

thread_local std::string last_error;
std::mutex &registry_lock() {
  static auto *value = new std::mutex();
  return *value;
}

/* 捕获一次保有租约，全部路由/取消闭包共享它；终态不提前释放并发取消仍借用的context。 / Capture one ownership lease shared by all routing/cancellation closures; reaching a terminal state must not release a context still borrowed by concurrent cancellation.
 */
struct HostRequest final {
  citizensdk_host_request_v1_t callbacks;
  citizensdk_handle_t core;
  citizensdk_request_id_t request_id{};
  std::atomic<bool> finished{false};
  HostRequest(const citizensdk_host_request_v1_t &value,
              citizensdk_handle_t handle)
      : callbacks(value), core(handle) {
    callbacks.retain(callbacks.context);
  }
  ~HostRequest() { callbacks.release(callbacks.context); }
};

struct HostEntry final {
  std::shared_ptr<Host> host;
  std::size_t active_calls{};
  bool retiring{false};
  bool abandoned{false};
};

std::unordered_map<citizensdk_host_handle_t, std::shared_ptr<HostEntry>> &
registry() {
  static auto *value = new std::unordered_map<citizensdk_host_handle_t,
                                              std::shared_ptr<HostEntry>>();
  return *value;
}
citizensdk_host_handle_t &next_host() {
  static auto *value = new citizensdk_host_handle_t(1);
  return *value;
}
bool &host_identity_exhausted() {
  static auto *value = new bool(false);
  return *value;
}

void set_error(const char *message) noexcept {
  try {
    last_error = message == nullptr ? "CitizenSDK Host failed" : message;
  } catch (...) {
    last_error.clear();
  }
}

void set_error(citizensdk_error_code_t code) noexcept {
  switch (code) {
  case CITIZENSDK_ERROR_INVALID_ARGUMENT:
    set_error("CitizenSDK Host argument is invalid");
    break;
  case CITIZENSDK_ERROR_INVALID_HANDLE:
    set_error("CitizenSDK Host handle is invalid");
    break;
  case CITIZENSDK_ERROR_INVALID_STATE:
    set_error("CitizenSDK Host state is invalid");
    break;
  case CITIZENSDK_ERROR_UNSUPPORTED:
    set_error("CitizenSDK Host capability is unsupported");
    break;
  case CITIZENSDK_ERROR_UNAVAILABLE:
    set_error("CitizenSDK Host capability is unavailable");
    break;
  case CITIZENSDK_ERROR_BUSY:
    set_error("CitizenSDK Host is busy");
    break;
  default:
    set_error("CitizenSDK Host operation failed");
    break;
  }
}

class HostLease final {
public:
  HostLease() = default;
  HostLease(const HostLease &) = delete;
  HostLease &operator=(const HostLease &) = delete;
  HostLease(HostLease &&other) noexcept : entry_(std::move(other.entry_)) {}
  HostLease &operator=(HostLease &&other) noexcept {
    if (this != &other) {
      release();
      entry_ = std::move(other.entry_);
    }
    return *this;
  }
  ~HostLease() { release(); }

  explicit operator bool() const noexcept { return entry_ && entry_->host; }
  Host *operator->() const noexcept { return entry_->host.get(); }
  const std::shared_ptr<HostEntry> &entry() const noexcept { return entry_; }

private:
  friend HostLease acquire_host(citizensdk_host_handle_t, bool) noexcept;
  explicit HostLease(std::shared_ptr<HostEntry> entry) noexcept
      : entry_(std::move(entry)) {}
  void release() noexcept {
    if (!entry_)
      return;
    try {
      std::lock_guard<std::mutex> guard(registry_lock());
      if (entry_->active_calls == 0)
        std::terminate();
      --entry_->active_calls;
    } catch (...) {
      std::terminate();
    }
    entry_.reset();
  }
  std::shared_ptr<HostEntry> entry_;
};

HostLease acquire_host(citizensdk_host_handle_t handle,
                       bool include_retiring = false) noexcept {
  try {
    std::lock_guard<std::mutex> guard(registry_lock());
    const auto found = registry().find(handle);
    if (found == registry().end() || !found->second ||
        (!include_retiring && found->second->retiring)) {
      return {};
    }
    ++found->second->active_calls;
    return HostLease(found->second);
  } catch (...) {
    // C ABI查找绝不能传播C++同步异常。 / A C ABI lookup must never propagate a C++ synchronization exception.
    return {};
  }
}

citizensdk_error_code_t begin_retirement(citizensdk_host_handle_t handle,
                                         const HostLease &lease, bool abandon) {
  std::lock_guard<std::mutex> guard(registry_lock());
  const auto found = registry().find(handle);
  if (found == registry().end() || found->second != lease.entry()) {
    return CITIZENSDK_ERROR_INVALID_HANDLE;
  }
  const auto &entry = found->second;
  if (entry->retiring) {
    return abandon && entry->abandoned ? CITIZENSDK_OK : CITIZENSDK_ERROR_BUSY;
  }
  // 此处绝不等待另一个公开调用；回调登记调用可能 / Never wait for another public call here. A callback-registration call may
  // 回调登记调用本身可能正在等待当前回调线程，而完成 provider 还可能需要 GTK 调用。 / itself be waiting for this callback thread, and GTK calls may be needed
  // 上述平台调用可能用于完成 provider；返回 BUSY 让两个调用方都能继续退出调用栈。 / to finish a provider. Returning BUSY keeps both callers able to unwind.
  if (!abandon && entry->active_calls != 1)
    return CITIZENSDK_ERROR_BUSY;
  entry->retiring = true;
  // 不要宣传成功的监督，直到其回调屏障和 工人的录取都已承诺。 并发放弃呼叫是BUSY 而这个第一个呼叫者仍然有一个可能的录取步骤需要执行。
  // Do not advertise successful supervision until its callback barrier and
  // worker admission have both committed. Concurrent abandon calls are BUSY
  // while this first caller still has a fallible admission step to perform.
  entry->abandoned = false;
  return CITIZENSDK_OK;
}

void cancel_retirement(const std::shared_ptr<HostEntry> &entry) noexcept {
  try {
    std::lock_guard<std::mutex> guard(registry_lock());
    entry->retiring = false;
    entry->abandoned = false;
  } catch (...) {
    std::terminate();
  }
}

std::string required_utf8(citizensdk_bytes_view_t view, uint64_t maximum,
                          const char *label) {
  const Bytes bytes = copy_view(view, maximum, label);
  require(!bytes.empty() &&
              std::find(bytes.begin(), bytes.end(), 0) == bytes.end() &&
              g_utf8_validate(reinterpret_cast<const gchar *>(bytes.data()),
                              static_cast<gssize>(bytes.size()), nullptr),
          CITIZENSDK_ERROR_INVALID_ARGUMENT, label);
  return std::string(bytes.begin(), bytes.end());
}

citizensdk_error_code_t expose(citizensdk_error_code_t code) noexcept {
  if (code != CITIZENSDK_OK)
    set_error(code);
  else
    last_error.clear();
  return code;
}

void supervise_abandoned_host(
    citizensdk_host_handle_t host_handle,
    const std::shared_ptr<HostEntry> &entry) noexcept {
  const std::shared_ptr<Host> host = entry->host;
  auto delay = std::chrono::milliseconds(10);
  for (;;) {
    bool leases_retired = false;
    try {
      std::lock_guard<std::mutex> guard(registry_lock());
      leases_retired = entry->abandoned && entry->active_calls == 0;
    } catch (...) {
    }
    if (!leases_retired) {
      try {
        std::this_thread::sleep_for(delay);
      } catch (...) {
      }
      delay = std::min(delay * 2, std::chrono::milliseconds(5000));
      continue;
    }
    try {
      (void)host->set_event_callback(nullptr, nullptr);
    } catch (...) {
    }
    const citizensdk_handle_t sdk = host->sdk();
    if (sdk != 0) {
      citizensdk_lifecycle_t lifecycle = 0;
      if (citizensdk_get_lifecycle(sdk, &lifecycle) == CITIZENSDK_OK &&
          lifecycle == CITIZENSDK_LIFECYCLE_RUNNING) {
        citizensdk_request_id_t request = 0;
        (void)citizensdk_stop(sdk, &request);
      }
    }
    if (host->close() == CITIZENSDK_OK) {
      try {
        std::lock_guard<std::mutex> guard(registry_lock());
        const auto found = registry().find(host_handle);
        if (found != registry().end() && found->second == entry) {
          registry().erase(found);
        }
        return;
      } catch (...) {
        // 保留 supervisor 的共享所有权，并重试从注册表退役。 / Keep the supervisor's shared ownership and retry registry retirement.
      }
    }
    try {
      std::this_thread::sleep_for(delay);
    } catch (...) {
    }
    delay = std::min(delay * 2, std::chrono::milliseconds(5000));
  }
}

} // namespace
} // namespace citizen_sdk::linux

// 全局C入口显式使用共用校验与异常映射。 / Global C entrance explicitly uses shared check and exception mapping.
extern "C" {

uint32_t citizensdk_host_abi_version(void) {
  return CITIZENSDK_HOST_ABI_VERSION;
}

uint32_t citizensdk_host_config_size(void) {
  return static_cast<uint32_t>(sizeof(citizensdk_host_config_v1_t));
}

citizensdk_error_code_t
citizensdk_host_create(const citizensdk_host_config_v1_t *config,
                       uint32_t modules, citizensdk_host_handle_t *out_host) {
  using namespace citizen_sdk::linux;
  if (out_host == nullptr)
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  *out_host = 0;
  try {
    citizen_sdk::require(config != nullptr &&
                             config->struct_size == sizeof(*config) &&
                             config->abi_version == CITIZENSDK_HOST_ABI_VERSION,
                         CITIZENSDK_ERROR_INVALID_ARGUMENT,
                         "CitizenSDK Host configuration ABI is invalid");
    const auto module_code = citizensdk_validate_modules(modules);
    citizen_sdk::require(module_code == CITIZENSDK_OK, module_code,
                         "CitizenSDK module selection is invalid");
    const std::string storage = required_utf8(
        config->storage_root_utf8, citizen_sdk::input_limits::kMaximumPathBytes,
        "CitizenSDK storage root is invalid UTF-8");
    const bool network_selected=(modules & (CITIZENSDK_MODULE_CHAIN|CITIZENSDK_MODULE_WALLET|CITIZENSDK_MODULE_SIGNING))!=0;
    std::string country;
    std::vector<uint8_t> network;
    if(network_selected) {
      country=required_utf8(config->country_code,2,"SDK country is invalid");
      uint64_t n=0;auto code=citizensdk_validate_network(config->country_code,config->network_config,modules,nullptr,0,&n);
      citizen_sdk::require(code==0,code,"SDK network validation failed");
      network.assign(config->network_config.data,config->network_config.data+config->network_config.len);
    } else citizen_sdk::require(config->country_code.len==0&&config->network_config.len==0,CITIZENSDK_ERROR_INVALID_ARGUMENT,"QR-only network input is not empty");
    citizen_sdk::require(config->isolated_storage<=1,CITIZENSDK_ERROR_INVALID_ARGUMENT,"Storage isolation flag is invalid");
    const std::string application_id =
        citizen_sdk::input_limits::validate_application_id(
            config->application_id_utf8);
    citizen_sdk::require(std::filesystem::u8path(storage).is_absolute(),CITIZENSDK_ERROR_INVALID_ARGUMENT,"SDK storage root must be absolute");
    auto bridge=std::make_shared<Host>(std::filesystem::u8path(storage),country,std::move(network),config->isolated_storage!=0,
        application_id,config->parent,modules);
    std::lock_guard<std::mutex> guard(registry_lock());
    citizen_sdk::require(!host_identity_exhausted(),
                         CITIZENSDK_ERROR_UNAVAILABLE,
                         "CitizenSDK Host identity space is exhausted");
    const citizensdk_host_handle_t handle = next_host();
    if (next_host() == std::numeric_limits<citizensdk_host_handle_t>::max()) {
      host_identity_exhausted() = true;
    } else {
      ++next_host();
    }
    auto entry = std::make_shared<HostEntry>();
    entry->host = std::move(bridge);
    citizen_sdk::require(registry().emplace(handle, std::move(entry)).second,
                         CITIZENSDK_ERROR_UNAVAILABLE,
                         "CitizenSDK Host identity space is exhausted");
    *out_host = handle;
    last_error.clear();
    return CITIZENSDK_OK;
  } catch (const citizen_sdk::HostError &error) {
    set_error(error.what());
    return error.code();
  } catch (...) {
    set_error("CitizenSDK Host creation failed");
    return CITIZENSDK_ERROR_INTERNAL;
  }
}

citizensdk_error_code_t
citizensdk_host_create_sdk(citizensdk_host_handle_t host_handle,
                           citizensdk_handle_t *out_sdk) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  return expose(host->create_sdk(out_sdk));
}

citizensdk_error_code_t
citizensdk_host_sdk(citizensdk_host_handle_t host_handle,
                    citizensdk_handle_t *out_sdk) {
  using namespace citizen_sdk::linux;
  if (out_sdk == nullptr)
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  *out_sdk = host->public_sdk();
  return expose(*out_sdk == 0 ? CITIZENSDK_ERROR_NOT_READY : CITIZENSDK_OK);
}

citizensdk_error_code_t
citizensdk_host_set_event_callback(citizensdk_host_handle_t host_handle,
                                   citizensdk_event_callback_t callback,
                                   void *context) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    return expose(host->set_event_callback(callback, context));
  } catch (...) {
    set_error("CitizenSDK Host callback barrier failed");
    return CITIZENSDK_ERROR_INTERNAL;
  }
}

citizensdk_error_code_t
citizensdk_host_submit_request(citizensdk_host_handle_t handle,
                               const citizensdk_host_request_v1_t *request,
                               citizensdk_request_id_t *out_request_id) {
  using namespace citizen_sdk::linux;
  if (out_request_id == nullptr)
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  *out_request_id = 0;
  if (request == nullptr || request->struct_size != sizeof(*request) ||
      request->abi_version != CITIZENSDK_HOST_ABI_VERSION ||
      request->accept == nullptr || request->complete == nullptr ||
      request->retain == nullptr || request->release == nullptr)
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  auto host = acquire_host(handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    const auto core = host->public_sdk();
    if (core == 0)
      return expose(CITIZENSDK_ERROR_INVALID_STATE);
    auto state = std::make_shared<HostRequest>(*request, core);
    const auto code = host->submit_private(
        [state](citizensdk_request_id_t *out) {
          return state->callbacks.accept(state->callbacks.context, state->core,
                                         out);
        },
        [state](citizensdk_result_handle_t result) noexcept {
          state->finished.store(true);
          // 原Core结果所有权转交一次；接收者必须按其真实种类释放或保有。 / The ownership of the original Core result is transferred once; the recipient must release or retain it according to its true type.
          state->callbacks.complete(state->callbacks.context, state->request_id,
                                    result);
        },
        &state->request_id,
        [state] {
          if (!state->finished.load() && state->callbacks.cancel != nullptr)
            state->callbacks.cancel(state->callbacks.context, state->core);
        });
    *out_request_id = state->request_id;
    return expose(code);
  } catch (...) {
    return expose(citizen_sdk::map_exception());
  }
}

citizensdk_error_code_t citizensdk_host_set_credential_provider(
    citizensdk_host_handle_t handle,
    const citizensdk_credential_provider_v1_t *provider) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    return expose(host->set_credential_provider(provider));
  } catch (...) {
    return expose(citizen_sdk::map_exception());
  }
}
citizensdk_error_code_t
citizensdk_host_respond_credential(citizensdk_host_handle_t handle,
                                   uint64_t host_operation_id,
                                   citizensdk_bytes_view_t credential) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    return expose(host->respond_credential(host_operation_id, credential));
  } catch (...) {
    return expose(citizen_sdk::map_exception());
  }
}
citizensdk_error_code_t
citizensdk_host_cancel_credential(citizensdk_host_handle_t handle,
                                  uint64_t host_operation_id) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    return expose(host->cancel_credential(host_operation_id));
  } catch (...) {
    return expose(citizen_sdk::map_exception());
  }
}

citizensdk_error_code_t citizensdk_host_set_parent_window(
    citizensdk_host_handle_t host_handle, void *parent) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  return expose(host->set_parent_window(parent));
}

citizensdk_error_code_t citizensdk_host_vault_availability(
    citizensdk_host_handle_t host_handle,
    citizensdk_host_vault_availability_t *out_availability) {
  using namespace citizen_sdk::linux;
  if (out_availability == nullptr)
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  *out_availability = host->vault_availability();
  return expose(CITIZENSDK_OK);
}

citizensdk_error_code_t
citizensdk_host_destroy(citizensdk_host_handle_t host_handle) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  bool retirement_started = false;
  try {
    citizensdk_error_code_t code = begin_retirement(host_handle, host, false);
    if (code != CITIZENSDK_OK)
      return expose(code);
    retirement_started = true;
    code = host->close();
    if (code != CITIZENSDK_OK) {
      cancel_retirement(host.entry());
      return expose(code);
    }
    std::lock_guard<std::mutex> guard(registry_lock());
    const auto found = registry().find(host_handle);
    if (found == registry().end() || found->second != host.entry()) {
      set_error("CitizenSDK closed Host registry ownership is inconsistent");
      return CITIZENSDK_ERROR_INTERNAL;
    }
    // begin_retirement 只持有自己的租约时已准许 destroy，并关闭全部普通入口。随后 include_retiring 的 abandon 探针可能持有仅注册表租约，但看到 retiring/non-abandoned 状态后不能借用 Host。其 shared_ptr 会在本次擦除后继续保活条目，不能让已经成功关闭的 Host 永久卡在 retiring 状态。
    // begin_retirement admitted destroy with exactly its own lease and closed
    // all ordinary entries. A later include_retiring abandon probe may hold a
    // registry-only lease, but sees retiring/non-abandoned and cannot borrow
    // Host. Its shared_ptr keeps the entry alive after this erase; it
    // must not strand a successfully closed Host in a permanent retiring state.
    registry().erase(found);
  } catch (...) {
    if (retirement_started)
      cancel_retirement(host.entry());
    set_error("CitizenSDK closed Host registry retirement failed");
    return CITIZENSDK_ERROR_INTERNAL;
  }
  return expose(CITIZENSDK_OK);
}

citizensdk_error_code_t
citizensdk_host_abandon(citizensdk_host_handle_t host_handle) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(host_handle, true);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    {
      std::lock_guard<std::mutex> guard(registry_lock());
      if (host.entry()->abandoned)
        return expose(CITIZENSDK_OK);
    }
    const citizensdk_error_code_t retirement =
        begin_retirement(host_handle, host, true);
    if (retirement != CITIZENSDK_OK)
      return expose(retirement);
  } catch (...) {
    set_error("CitizenSDK Host supervision admission failed");
    return CITIZENSDK_ERROR_INTERNAL;
  }
  try {
    const auto clear = host->set_event_callback(nullptr, nullptr);
    if (clear != CITIZENSDK_OK) {
      cancel_retirement(host.entry());
      return expose(clear);
    }
  } catch (...) {
    cancel_retirement(host.entry());
    set_error("CitizenSDK Host callback could not be retired for supervision");
    return CITIZENSDK_ERROR_INTERNAL;
  }
  std::thread supervisor;
  try {
    // 此锁释放前，worker 无法观察到该条目，因此 committed 标志同时表示 detach 和回调屏障成功；第二次 abandon 不能把失败尝试报告为成功。
    // The worker cannot observe the entry before this lock is released. The
    // committed flag therefore means both detach and the callback barrier
    // succeeded; no second abandon can report success for a failed attempt.
    std::lock_guard<std::mutex> guard(registry_lock());
    supervisor = std::thread([host_handle, entry = host.entry()] {
      supervise_abandoned_host(host_handle, entry);
    });
    supervisor.detach();
    host.entry()->abandoned = true;
  } catch (...) {
    if (supervisor.joinable())
      std::terminate();
    cancel_retirement(host.entry());
    set_error("CitizenSDK Host supervisor thread is unavailable");
    return CITIZENSDK_ERROR_UNAVAILABLE;
  }
  return expose(CITIZENSDK_OK);
}

citizensdk_error_code_t
citizensdk_host_last_error_copy(uint8_t *buffer, uint64_t capacity,
                                uint64_t *out_required) {
  using namespace citizen_sdk::linux;
  if (out_required == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  *out_required = static_cast<uint64_t>(last_error.size());
  if (buffer == nullptr)
    return capacity == 0 ? CITIZENSDK_OK : CITIZENSDK_ERROR_INVALID_ARGUMENT;
  if (capacity < last_error.size())
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  std::copy(last_error.begin(), last_error.end(), buffer);
  return CITIZENSDK_OK;
}

citizensdk_error_code_t citizensdk_host_open_qr_capture(
    citizensdk_host_handle_t handle, uint32_t purpose,
    const citizensdk_qr_capture_callbacks_v1_t *callbacks,
    uint64_t *out_resource) {
  using namespace citizen_sdk::linux;
  if (!out_resource)
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  *out_resource = 0;
  if (!callbacks || callbacks->struct_size != sizeof(*callbacks) ||
      callbacks->abi_version != CITIZENSDK_HOST_ABI_VERSION)
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  auto host = acquire_host(handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    return expose(host->open_qr_capture(purpose, *callbacks, out_resource));
  } catch (...) {
    return expose(citizen_sdk::map_exception());
  }
}
citizensdk_error_code_t
citizensdk_host_control_qr_capture(citizensdk_host_handle_t handle,
                                   uint64_t resource, uint64_t operation,
                                   uint32_t action, uint8_t enabled) {
  using namespace citizen_sdk::linux;
  auto host = acquire_host(handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    return expose(
        host->control_qr_capture(resource, operation, action, enabled));
  } catch (...) {
    return expose(citizen_sdk::map_exception());
  }
}
citizensdk_error_code_t
citizensdk_host_decode_qr_image(citizensdk_host_handle_t handle,
                                citizensdk_bytes_view_t encoded,
                                uint32_t purpose, uint8_t *buffer,
                                uint64_t capacity, uint64_t *out_required) {
  using namespace citizen_sdk::linux;
  if (!out_required || (!buffer && capacity != 0))
    return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
  auto host = acquire_host(handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  try {
    const auto bytes = host->decode_qr_image(encoded, purpose);
    if (buffer && capacity < bytes.size())
      return expose(CITIZENSDK_ERROR_INVALID_ARGUMENT);
    if (buffer && !bytes.empty())
      std::memcpy(buffer, bytes.data(), bytes.size());
    *out_required = static_cast<uint64_t>(bytes.size());
    return expose(CITIZENSDK_OK);
  } catch (...) {
    return expose(citizen_sdk::map_exception());
  }
}

} // extern "C"

// 实现桌面平台受控资源创建、借用和生命周期释放。 / Realize the creation, borrowing and lifecycle release of controlled resources on the desktop platform.


#include <algorithm>
#include <cstring>
#include <exception>
#include <iterator>
#include <limits>
#include <thread>
#include <utility>

#if CITIZENSDK_ENABLE_QR_CAPTURE
#include <gtk/gtk.h>
#endif

namespace citizen_sdk::linux {

struct GtkParentRef::Impl final {
  std::mutex lock;
#if CITIZENSDK_ENABLE_QR_CAPTURE
  GWeakRef weak{};
  bool initialized{false};
#endif
};

GtkParentLease::GtkParentLease(void *window, std::thread::id ui_thread) noexcept
    : window_(window), ui_thread_(ui_thread) {}

GtkParentLease::GtkParentLease(GtkParentLease &&other) noexcept
    : window_(other.window_), ui_thread_(other.ui_thread_) {
  other.window_ = nullptr;
}

GtkParentLease &GtkParentLease::operator=(GtkParentLease &&other) noexcept {
  if (this != &other) {
    clear();
    window_ = other.window_;
    ui_thread_ = other.ui_thread_;
    other.window_ = nullptr;
  }
  return *this;
}

GtkParentLease::~GtkParentLease() { clear(); }

void GtkParentLease::clear() noexcept {
#if CITIZENSDK_ENABLE_QR_CAPTURE
  if (window_ != nullptr) {
    if (std::this_thread::get_id() != ui_thread_)
      std::terminate();
    g_object_unref(window_);
    window_ = nullptr;
  }
#else
  window_ = nullptr;
#endif
}

GtkParentRef::GtkParentRef(void *window, std::thread::id ui_thread)
    : impl_(std::make_unique<Impl>()), ui_thread_(ui_thread) {
#if CITIZENSDK_ENABLE_QR_CAPTURE
  g_weak_ref_init(&impl_->weak, nullptr);
  impl_->initialized = true;
#endif
  const citizensdk_error_code_t code = set(window);
  if (code != CITIZENSDK_OK) {
    throw HostError(code, "CitizenSDK GTK parent window is invalid");
  }
}

GtkParentRef::~GtkParentRef() {
#if CITIZENSDK_ENABLE_QR_CAPTURE
  if (impl_ && impl_->initialized) {
    std::lock_guard<std::mutex> guard(impl_->lock);
    g_weak_ref_clear(&impl_->weak);
    impl_->initialized = false;
  }
#endif
}

citizensdk_error_code_t GtkParentRef::set(void *window) noexcept {
  if (!on_ui_thread())
    return CITIZENSDK_ERROR_BUSY;
#if !CITIZENSDK_ENABLE_QR_CAPTURE
  return window == nullptr ? CITIZENSDK_OK : CITIZENSDK_ERROR_UNSUPPORTED;
#else
  if (window != nullptr && (!GTK_IS_WINDOW(window) ||
                            gtk_widget_in_destruction(GTK_WIDGET(window)))) {
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  try {
    std::lock_guard<std::mutex> guard(impl_->lock);
    g_weak_ref_set(&impl_->weak,
                   window == nullptr ? nullptr : G_OBJECT(window));
    return CITIZENSDK_OK;
  } catch (...) {
    return CITIZENSDK_ERROR_INTERNAL;
  }
#endif
}

GtkParentLease GtkParentRef::acquire() const noexcept {
  if (!on_ui_thread())
    return {};
#if !CITIZENSDK_ENABLE_QR_CAPTURE
  return {};
#else
  try {
    std::lock_guard<std::mutex> guard(impl_->lock);
    GObject *object = static_cast<GObject *>(g_weak_ref_get(&impl_->weak));
    if (object == nullptr)
      return {};
    if (!GTK_IS_WINDOW(object) ||
        gtk_widget_in_destruction(GTK_WIDGET(object))) {
      g_object_unref(object);
      return {};
    }
    return GtkParentLease(object, ui_thread_);
  } catch (...) {
    return {};
  }
#endif
}

bool GtkParentRef::on_ui_thread() const noexcept {
  return std::this_thread::get_id() == ui_thread_;
}

namespace {

std::array<uint8_t, 16> id16(citizensdk_host_id128_t value) {
  std::array<uint8_t, 16> result{};
  std::copy(std::begin(value.bytes), std::end(value.bytes), result.begin());
  return result;
}

WalletKey wallet_key(citizensdk_host_wallet_key_ref_v1_t value) {
  require(value.struct_size >= sizeof(value) &&
              value.abi_version == CITIZENSDK_ABI_VERSION &&
              value.wallet_index == 0 && value.reserved == 0,
          CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "wallet key reference ABI is invalid");
  return {value.wallet_index, id16(value.generation)};
}

void complete_status(uint64_t operation_id, void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion,
                     citizensdk_error_code_t code) {
  citizensdk_host_status_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = code;
  completion(sdk_context, &result);
}

Host &host(void *context) {
  require(context != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK Host context is missing");
  return *static_cast<Host *>(context);
}

citizensdk_error_code_t vault_availability(
    void *context, uint64_t operation_id, void *sdk_context,
    citizensdk_host_vault_availability_completion_v1_t completion) {
  if (context == nullptr || completion == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  citizensdk_host_vault_availability_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = CITIZENSDK_OK;
  result.availability = static_cast<Host *>(context)->vault_availability();
  completion(sdk_context, &result);
  return CITIZENSDK_OK;
}

// 该入口只完成本次追加认证，持久事务和目标账户集合由Core唯一管理。 / This entry point completes only the current append authentication; Core alone manages persistent transactions and the target-account set.
citizensdk_error_code_t vault_authorize_add_accounts(
    void *context, uint64_t operation_id,
    citizensdk_host_wallet_key_ref_v1_t key,
    citizensdk_host_id128_t provisioning_id, void *sdk_context,
    citizensdk_host_status_completion_v1_t completion) {
  if (completion == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  try {
    host(context).vault_authorize_add_accounts(operation_id, wallet_key(key),
                                               id16(provisioning_id));
    complete_status(operation_id, sdk_context, completion, CITIZENSDK_OK);
    return CITIZENSDK_OK;
  } catch (...) {
    return map_exception();
  }
}

citizensdk_error_code_t
vault_ensure(void *context, uint64_t operation_id,
             citizensdk_host_wallet_key_ref_v1_t key,
             citizensdk_host_id128_t provisioning_id, void *sdk_context,
             citizensdk_host_status_completion_v1_t completion) {
  if (completion == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  try {
    host(context).vault_ensure(operation_id, wallet_key(key),
                               id16(provisioning_id));
    complete_status(operation_id, sdk_context, completion, CITIZENSDK_OK);
    return CITIZENSDK_OK;
  } catch (...) {
    return map_exception();
  }
}

citizensdk_error_code_t
vault_has(void *context, uint64_t operation_id,
          citizensdk_host_wallet_key_ref_v1_t key, void *sdk_context,
          citizensdk_host_bool_completion_v1_t completion) {
  if (completion == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  try {
    citizensdk_host_bool_result_v1_t result{};
    result.struct_size = sizeof(result);
    result.abi_version = CITIZENSDK_ABI_VERSION;
    result.host_operation_id = operation_id;
    result.error_code = CITIZENSDK_OK;
    result.value = host(context).vault_has(wallet_key(key)) ? 1 : 0;
    completion(sdk_context, &result);
    return CITIZENSDK_OK;
  } catch (...) {
    return map_exception();
  }
}

citizensdk_error_code_t
wallet_key_presence(void *context, uint64_t operation_id, uint32_t wallet_index,
                    void *sdk_context,
                    citizensdk_host_bool_completion_v1_t completion) {
  if (!completion)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  try {
    citizensdk_host_bool_result_v1_t result{};
    result.struct_size = sizeof(result);
    result.abi_version = CITIZENSDK_ABI_VERSION;
    result.host_operation_id = operation_id;
    result.error_code = CITIZENSDK_OK;
    result.value = host(context).has_any_wallet_key(wallet_index) ? 1 : 0;
    completion(sdk_context, &result);
    return CITIZENSDK_OK;
  } catch (...) {
    return map_exception();
  }
}

citizensdk_error_code_t
vault_wrap(void *context, uint64_t operation_id,
           citizensdk_host_wallet_key_ref_v1_t key,
           citizensdk_host_id128_t provisioning_id,
           citizensdk_bytes_view_t plaintext, void *sdk_context,
           citizensdk_host_bytes_completion_v1_t completion) {
  if (completion == nullptr || plaintext.data == nullptr ||
      plaintext.len != CITIZENSDK_HOST_DEK_BYTES)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  try {
    const Bytes wrapped = host(context).vault_wrap(
        operation_id, wallet_key(key), id16(provisioning_id), plaintext.data);
    citizensdk_host_bytes_result_v1_t result{};
    result.struct_size = sizeof(result);
    result.abi_version = CITIZENSDK_ABI_VERSION;
    result.host_operation_id = operation_id;
    result.error_code = CITIZENSDK_OK;
    result.kind = CITIZENSDK_HOST_BYTES_WRAPPED_DEK;
    result.bytes = {wrapped.data(), static_cast<uint64_t>(wrapped.size())};
    completion(sdk_context, &result);
    return CITIZENSDK_OK;
  } catch (...) {
    return map_exception();
  }
}

citizensdk_error_code_t
vault_unwrap(void *context, uint64_t operation_id,
             citizensdk_host_wallet_key_ref_v1_t key,
             citizensdk_bytes_view_t wrapped,
             citizensdk_mutable_bytes_view_t output, void *sdk_context,
             citizensdk_host_status_completion_v1_t completion) {
  if (completion == nullptr || output.data == nullptr ||
      output.len != CITIZENSDK_HOST_DEK_BYTES)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  try {
    host(context).vault_unwrap(
        operation_id, wallet_key(key),
        copy_view(wrapped, 4096, "wrapped wallet DEK is malformed"),
        output.data);
    complete_status(operation_id, sdk_context, completion, CITIZENSDK_OK);
    return CITIZENSDK_OK;
  } catch (...) {
    secure_zero(output.data, static_cast<std::size_t>(output.len));
    return map_exception();
  }
}

citizensdk_error_code_t
vault_retire(void *context, uint64_t operation_id,
             citizensdk_host_wallet_key_ref_v1_t key,
             citizensdk_host_id128_t cleanup_id, void *sdk_context,
             citizensdk_host_status_completion_v1_t completion) {
  if (completion == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  try {
    host(context).vault_retire(wallet_key(key), id16(cleanup_id));
    complete_status(operation_id, sdk_context, completion, CITIZENSDK_OK);
    return CITIZENSDK_OK;
  } catch (...) {
    return map_exception();
  }
}

} // namespace

Host::Host(std::filesystem::path storage_root, std::string country_code,
           std::vector<uint8_t> network_config, bool isolated_storage,
           std::string application_id, void *parent,
           uint32_t modules)
    : ui_thread_(std::this_thread::get_id()),
      parent_window_(parent, ui_thread_),
      country_code_(std::move(country_code)), network_config_(std::move(network_config)), modules_(modules) {
  if ((modules & (CITIZENSDK_MODULE_CHAIN|CITIZENSDK_MODULE_WALLET|CITIZENSDK_MODULE_SIGNING)) != 0) {
    const auto base=isolated_storage ? storage_root : storage_root/application_id/"citizensdk"/"v1";
    const auto root=base.u8string();
    uint64_t handle=0;
    const auto storage_code = citizensdk_storage_open(bytes_view(country_code_), {network_config_.data(),network_config_.size()},bytes_view(root),isolated_storage?1:0,modules,&handle);
    require(storage_code == CITIZENSDK_OK, storage_code,"SDK storage namespace is unavailable");
    storage_lease_=std::shared_ptr<uint64_t>(new uint64_t(handle),[](uint64_t*p){citizensdk_storage_close(*p);delete p;});
    auto field=[&](uint32_t key){uint64_t n=0;auto code=citizensdk_storage_field(handle,key,nullptr,0,&n);require(code==0,code,"storage field failed");std::string value(n,'\0');code=citizensdk_storage_field(handle,key,reinterpret_cast<uint8_t*>(value.data()),n,&n);require(code==0,code,"storage field failed");return value;};
    const auto selected=std::filesystem::u8path(field(1));scope_=field(2);key_namespace_=field(3);
    if ((modules & (CITIZENSDK_MODULE_CHAIN|CITIZENSDK_MODULE_HISTORY)) != 0)
      database_=std::make_unique<citizen_sdk::Database<SQLiteStore,HostError>>(selected/"public");
    if ((modules & (CITIZENSDK_MODULE_WALLET|CITIZENSDK_MODULE_SIGNING)) != 0) {
      secure_database_=std::make_unique<citizen_sdk::Database<SQLiteStore,HostError>>(selected/"secure",true);
      metadata_=std::make_unique<VaultStore>(secure_database_->config());
      vault_=std::make_unique<SecretVault>(*metadata_);
    }
  }
  configure_vtables();
}

Host::~Host() = default;

// 采集与图像解码沿用同一服务租约；租约拥有Host，排空前Core/存储不能被释放。 / Capture and image decoding share the same service lease; the lease owns Host, so Core/storage must not be released before draining.
struct Host::CaptureOwner final {
  std::shared_ptr<Host> host;
  ServiceLease service;
  explicit CaptureOwner(std::shared_ptr<Host> value)
      : host(std::move(value)), service(*host) {}
};

citizensdk_error_code_t
Host::open_qr_capture(uint32_t purpose,
                      const citizensdk_qr_capture_callbacks_v1_t &callbacks,
                      uint64_t *out_resource) {
  require(out_resource != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "采集输出不能为空");
  std::shared_ptr<QrCapture> capture;
  uint64_t id = 0;
  {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    require(!teardown_started_ && !close_in_progress_ && !create_in_progress_ &&
                !services_retired_ && sdk_ != 0,
            CITIZENSDK_ERROR_INVALID_STATE, "Host尚未就绪或正在关闭");
    require((modules_ & CITIZENSDK_MODULE_QR) != 0,
            CITIZENSDK_ERROR_UNSUPPORTED, "未启用二维码模块");
    require(captures_.size() < 4, CITIZENSDK_ERROR_QUEUE_FULL,
            "采集资源已达上限");
    require(!capture_ids_exhausted_, CITIZENSDK_ERROR_UNAVAILABLE,
            "采集资源编号已耗尽");
    auto owner = std::make_shared<CaptureOwner>(shared_from_this());
    id = next_capture_;
    if (next_capture_ == UINT64_MAX)
      capture_ids_exhausted_ = true;
    else
      ++next_capture_;
    std::weak_ptr<Host> weak = shared_from_this();
    capture = std::make_shared<QrCapture>(
        sdk_, id, purpose, callbacks, owner, [weak](uint64_t resource) {
          const auto host = weak.lock();
          if (!host)
            std::terminate(); // CaptureOwner在terminal返回前必须仍拥有Host。 / CaptureOwner must still have Host before the terminal returns.
          std::lock_guard<std::recursive_mutex> guard(host->call_lock_);
          host->captures_.erase(resource);
        });
    captures_.emplace(id, capture);
  }
  try {
    capture->start();
  } catch (...) {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    captures_.erase(id);
    throw;
  }
  *out_resource = id;
  return CITIZENSDK_OK;
}
citizensdk_error_code_t Host::control_qr_capture(uint64_t resource,
                                                 uint64_t operation,
                                                 uint32_t action,
                                                 uint8_t enabled) {
  std::shared_ptr<QrCapture> capture;
  {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    const auto found = captures_.find(resource);
    if (found == captures_.end())
      return CITIZENSDK_ERROR_NOT_FOUND;
    capture = found->second;
  }
  // 不持Host锁进入资源门，避免回调重入控制时形成反向锁序。 / Enter the resource gate without holding the Host lock to avoid the formation of a reverse lock sequence when the callback re-enters the control.
  return capture->control(operation, action, enabled);
}
void Host::close_qr_captures() {
  std::vector<std::shared_ptr<QrCapture>> captures;
  {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    for (const auto &entry : captures_)
      captures.push_back(entry.second);
  }
  for (const auto &capture : captures)
    capture->request_close();
}
Bytes Host::decode_qr_image(citizensdk_bytes_view_t encoded, uint32_t purpose) {
  citizensdk_handle_t sdk = 0;
  std::shared_ptr<CaptureOwner> owner;
  {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    require(!teardown_started_ && !close_in_progress_ && !services_retired_ &&
                sdk_ != 0,
            CITIZENSDK_ERROR_INVALID_STATE, "Host尚未就绪或正在关闭");
    require((modules_ & CITIZENSDK_MODULE_QR) != 0,
            CITIZENSDK_ERROR_UNSUPPORTED, "未启用二维码模块");
    owner = std::make_shared<CaptureOwner>(shared_from_this());
    sdk = sdk_;
  }
  return decode_qr_image_documents(sdk, encoded, purpose);
}

void Host::configure_vtables() noexcept {
  vault_vtable_ = {sizeof(vault_vtable_),
                   CITIZENSDK_ABI_VERSION,
                   this,
                   ::citizen_sdk::linux::vault_availability,
                   ::citizen_sdk::linux::vault_ensure,
                   ::citizen_sdk::linux::vault_has,
                   ::citizen_sdk::linux::vault_wrap,
                   ::citizen_sdk::linux::vault_unwrap,
                   ::citizen_sdk::linux::vault_retire,
                   ::citizen_sdk::linux::vault_authorize_add_accounts,
                   wallet_key_presence};
}

citizensdk_error_code_t Host::create_sdk(citizensdk_handle_t *out_sdk) {
  if (out_sdk == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  *out_sdk = 0;
  {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    if (sdk_ != 0 || teardown_started_ || create_in_progress_ ||
        close_in_progress_ || services_retired_) {
      return CITIZENSDK_ERROR_INVALID_STATE;
    }
    create_in_progress_ = true;
  }
  try {
    const std::string name = "CitizenSDK";
    const std::string version = CITIZENSDK_HOST_VERSION;
    citizensdk_create_options_t options{};
    options.struct_size = sizeof(options);
    options.abi_version = CITIZENSDK_ABI_VERSION;
    options.country_code=bytes_view(country_code_);
    options.network_config={network_config_.data(),static_cast<uint64_t>(network_config_.size())};
    options.system_name = {reinterpret_cast<const uint8_t *>(name.data()),
                           name.size()};
    options.system_version = {reinterpret_cast<const uint8_t *>(version.data()),
                              version.size()};
    citizensdk_store_v1_t public_config{}, secure_config{};
    citizensdk_stores_v1_t stores{};
    stores.struct_size = sizeof(stores);
    stores.abi_version = CITIZENSDK_ABI_VERSION;
    stores.scope=bytes_view(scope_);
    if (database_) {
      public_config = database_->config();
      stores.public_store = &public_config;
    }
    if (secure_database_) {
      secure_config = secure_database_->config();
      stores.secure_store = &secure_config;
      stores.secret_vault = &vault_vtable_;
    }
    citizensdk_handle_t created = 0;
    auto code = citizensdk_create(&options, modules_, &stores, &created);
    if (code != CITIZENSDK_OK) {
      // 非零错误句柄代表只允许销毁的 Core 实例；应保留它，让 close()/abandon 能安全回收全部 Rust 及 provider 所有权。
      // A nonzero error handle is a destroy-only Core instance. Preserve it so
      // close()/abandon can reclaim all Rust and provider ownership safely.
      if (created != 0) {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        sdk_ = created;
        teardown_started_ = true;
      }
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      create_in_progress_ = false;
      return code;
    }
    if (created == 0) {
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      create_in_progress_ = false;
      return CITIZENSDK_ERROR_INTEGRITY;
    }
    {
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      sdk_ = created;
    }
    if (code == CITIZENSDK_OK)
      code = citizensdk_set_event_callback(created, receive_core_event, this);
    if (code == CITIZENSDK_OK) {
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      callback_installed_ = true;
    }
    if (code == CITIZENSDK_OK) {
      code = citizensdk_subscribe_capability_changes(created);
      if (code == CITIZENSDK_OK) {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        capability_subscribed_ = true;
      }
    }
    if (code != CITIZENSDK_OK) {
      bool callback_installed = false;
      {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        teardown_started_ = true;
        callback_installed = callback_installed_;
      }
      if (callback_installed &&
          citizensdk_set_event_callback(created, nullptr, nullptr) ==
              CITIZENSDK_OK) {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        callback_installed_ = false;
        callback_installed = false;
      }
      if (!callback_installed && citizensdk_destroy(created) == CITIZENSDK_OK) {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        sdk_ = 0;
      }
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      create_in_progress_ = false;
      return code;
    }
    {
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      create_in_progress_ = false;
      *out_sdk = sdk_;
    }
    return CITIZENSDK_OK;
  } catch (...) {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    create_in_progress_ = false;
    return map_exception();
  }
}

citizensdk_handle_t Host::sdk() const noexcept {
  std::lock_guard<std::recursive_mutex> guard(call_lock_);
  return sdk_;
}

citizensdk_handle_t Host::public_sdk() const noexcept {
  std::lock_guard<std::recursive_mutex> guard(call_lock_);
  return sdk_ != 0 && !teardown_started_ && !create_in_progress_ &&
                 !close_in_progress_ && !services_retired_ &&
                 callback_installed_ && capability_subscribed_
             ? sdk_
             : 0;
}

citizensdk_error_code_t
Host::set_event_callback(citizensdk_event_callback_t callback, void *context) {
  if (callback == nullptr) {
    std::lock_guard<std::mutex> guard(callback_lock_);
    if (callback_thread_ == std::this_thread::get_id()) {
      // 其他线程的 setter 可能正在等待当前回调返回。自退役不能等待该 setter，也不能拒绝唯一安全的 C++ 析构屏障。setter 拥有替换后的 context；被 abandon 的 Host 由 supervisor 在该租约结束后退役其替换上下文。
      // A foreign setter may be waiting for this exact callback to return.
      // Self-retirement must not wait for that setter or reject the only safe
      // C++ destructor barrier. The setter owns its replacement context; an
      // abandoned Host's supervisor retires that replacement after its lease.
      public_callback_ = nullptr;
      public_callback_context_ = nullptr;
      return CITIZENSDK_OK;
    }
  }
  {
    std::lock_guard<std::recursive_mutex> call(call_lock_);
    if ((teardown_started_ || close_in_progress_ || services_retired_) &&
        callback != nullptr) {
      return CITIZENSDK_ERROR_INVALID_STATE;
    }
    if (callback_update_in_progress_)
      return CITIZENSDK_ERROR_BUSY;
    callback_update_in_progress_ = true;
  }
  citizensdk_error_code_t result = CITIZENSDK_OK;
  try {
    std::unique_lock<std::mutex> guard(callback_lock_);
    if (callback_thread_ == std::this_thread::get_id()) {
      if (callback != nullptr) {
        result = CITIZENSDK_ERROR_BUSY;
      } else {
        public_callback_ = nullptr;
        public_callback_context_ = nullptr;
      }
    } else {
      callback_idle_.wait(guard, [&] { return callbacks_active_ == 0; });
      public_callback_ = callback;
      public_callback_context_ = callback ? context : nullptr;
    }
  } catch (...) {
    result = map_exception();
  }
  {
    std::lock_guard<std::recursive_mutex> call(call_lock_);
    callback_update_in_progress_ = false;
  }
  return result;
}

void Host::receive_core_event(void *context,
                              const citizensdk_event_t *event) noexcept {
  if (context != nullptr && event != nullptr) {
    static_cast<Host *>(context)->dispatch_core_event(*event);
  }
}

void Host::dispatch_core_event(const citizensdk_event_t &event) noexcept {
  if (event.event_type == CITIZENSDK_EVENT_REQUEST_COMPLETED) {
    // Core 保证每个实例只有一个独立派发线程。在此保留早到完成，可在调用方发布请求路由期间保持该线程身份；此处既不缓冲事件，也不限制事件数量。
    // Core guarantees one dedicated dispatch thread per instance. Holding an
    // early completion here preserves that thread identity while the caller
    // publishes the request route; it neither buffers nor caps events.
    completion_admission_.await_route(event.request_id);
  }
  dispatch_routed_event(event);
}

void Host::dispatch_routed_event(const citizensdk_event_t &event) noexcept {
  RequestRouter::Handler private_handler;
  try {
    private_handler = private_requests_.take(event);
  } catch (...) {
    if (event.result != 0)
      (void)citizensdk_result_release(event.result);
    return;
  }
  if (private_handler) {
    // 调用前即将所有权交给已登记的私有 handler。所有生产 handler 都必须 noexcept，且恰好释放一次。若未来 handler 违反合同，在此再次释放可能二次释放异常发生前刚被消耗的句柄。
    // Ownership transfers to the registered private handler before the call.
    // All production handlers are noexcept and release exactly once. If a
    // future handler violates that contract, re-releasing here could double
    // release a handle already consumed immediately before the exception.
    try {
      private_handler(event.result);
    } catch (...) {
    }
    return;
  }
  citizensdk_event_callback_t callback = nullptr;
  void *context = nullptr;
  {
    std::lock_guard<std::mutex> guard(callback_lock_);
    callback = public_callback_;
    context = public_callback_context_;
    if (callback != nullptr) {
      ++callbacks_active_;
      callback_thread_ = std::this_thread::get_id();
    }
  }
  if (callback != nullptr) {
    try {
      // 原始 C 回调所有权在此转移；回调不得抛异常，并须将非零结果恰好释放一次。若回调违反合同，Host 无法安全推断它是否已经释放结果。
      // Raw C callback ownership transfers here. It must not throw and must
      // release a nonzero result exactly once; Host cannot safely infer
      // whether a callback that violates that contract already released it.
      callback(context, &event);
    } catch (...) {
    }
  } else if (event.result != 0) {
    (void)citizensdk_result_release(event.result);
  }
  {
    std::lock_guard<std::mutex> guard(callback_lock_);
    if (callback != nullptr) {
      --callbacks_active_;
      callback_thread_ = {};
      callback_idle_.notify_all();
    }
  }
}

citizensdk_error_code_t Host::set_parent_window(void *window) noexcept {
  std::lock_guard<std::recursive_mutex> call(call_lock_);
  if (teardown_started_ || create_in_progress_ || close_in_progress_ ||
      services_retired_) {
    return CITIZENSDK_ERROR_INVALID_STATE;
  }
  return parent_window_.set(window);
}
GtkParentLease Host::acquire_parent_window() const noexcept {
  return parent_window_.acquire();
}
citizensdk_host_vault_availability_t Host::vault_availability() noexcept {
  try {
    return service_call([&] {
      return vault_ ? vault_->availability()
                    : CITIZENSDK_HOST_VAULT_UNSUPPORTED;
    });
  } catch (...) {
    return CITIZENSDK_HOST_VAULT_UNAVAILABLE;
  }
}

citizensdk_error_code_t Host::set_credential_provider(
    const citizensdk_credential_provider_v1_t *provider) {
  std::lock_guard<std::recursive_mutex> guard(call_lock_);
  // 创建Core后不替换凭据归属；避免请求过程中改宿主、悬空context或改变认证事实。 / After creating Core, do not replace the credentials attribution; avoid changing the host, suspending context or changing the authentication fact during the request process.
  if (sdk_ != 0 || create_in_progress_ || close_in_progress_ ||
      services_retired_)
    return CITIZENSDK_ERROR_INVALID_STATE;
  return vault_ ? vault_->set_credential_provider(provider)
                : CITIZENSDK_ERROR_UNSUPPORTED;
}
citizensdk_error_code_t
Host::respond_credential(uint64_t host_operation_id,
                         citizensdk_bytes_view_t credential) {
  return service_call([&] {
    return vault_ ? vault_->respond_credential(host_operation_id, credential)
                  : CITIZENSDK_ERROR_UNSUPPORTED;
  });
}
citizensdk_error_code_t Host::cancel_credential(uint64_t host_operation_id) {
  return service_call([&] {
    return vault_ ? vault_->cancel_credential(host_operation_id)
                  : CITIZENSDK_ERROR_UNSUPPORTED;
  });
}

citizensdk_error_code_t Host::close() {
  bool teardown_started = false;
  const auto cancel_close = [&](citizensdk_error_code_t code) noexcept {
    std::lock_guard<std::recursive_mutex> guard(call_lock_);
    close_in_progress_ = false;
    cancel_service_close(teardown_started_);
    return code;
  };
  try {
    // 无UI资源自行结束Core租约；仅发取消请求，不清空真实终态路由。 / End the Core lease by yourself without UI resources; only send cancellation requests and do not empty the real terminal route.
    close_qr_captures();
    private_requests_.cancel_all();
    // 回调不持有Host锁；租约防止其他关闭线程在取消期间释放金库。 / Callbacks do not hold the Host lock; the lease prevents another closing thread from releasing the vault during cancellation.
    // 已进入单向拆卸的重试不重新接纳服务，也不妨碍原关闭状态机继续收敛。 / The retry that has entered the one-way disassembly does not re-endopt the service, nor does it prevent the original shutdown state machine from continuing to converge.
    std::unique_ptr<ServiceLease> credential_lease;
    {
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      if (close_in_progress_ || create_in_progress_)
        return CITIZENSDK_ERROR_BUSY;
      if (!teardown_started_ && !services_retired_)
        credential_lease = std::make_unique<ServiceLease>(*this);
    }
    if (credential_lease && vault_)
      vault_->cancel_credentials();
    credential_lease.reset();
    citizensdk_handle_t sdk = 0;
    bool subscribed = false;
    bool callback_installed = false;
    {
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      if (close_in_progress_ || create_in_progress_) {
        return CITIZENSDK_ERROR_BUSY;
      }
      if (!begin_service_close())
        return CITIZENSDK_OK;
      close_in_progress_ = true;
      teardown_started = teardown_started_;
      if (!completion_admission_.idle()) {
        return cancel_close(CITIZENSDK_ERROR_BUSY);
      }
      if (callback_update_in_progress_ || !private_requests_.empty() ||
          (vault_ && !vault_->idle())) {
        return cancel_close(CITIZENSDK_ERROR_BUSY);
      }
      sdk = sdk_;
      subscribed = capability_subscribed_;
      callback_installed = callback_installed_;
    }

    {
      std::lock_guard<std::mutex> callback_guard(callback_lock_);
      if (callback_thread_ == std::this_thread::get_id()) {
        return cancel_close(CITIZENSDK_ERROR_BUSY);
      }
    }
    // 根接口调用可能同步或并发重入 Host 回调，跨越该外部调用边界时绝不持有 call_lock_。
    // Root calls can synchronously or concurrently re-enter Host callbacks.
    // Never hold call_lock_ across that foreign boundary.
    if (sdk != 0 && !teardown_started) {
      citizensdk_lifecycle_t core_lifecycle = 0;
      const auto lifecycle_code =
          citizensdk_get_lifecycle(sdk, &core_lifecycle);
      if (lifecycle_code != CITIZENSDK_OK) {
        return cancel_close(lifecycle_code);
      }
      if (core_lifecycle == CITIZENSDK_LIFECYCLE_RUNNING ||
          core_lifecycle == CITIZENSDK_LIFECYCLE_STARTING ||
          core_lifecycle == CITIZENSDK_LIFECYCLE_IMPORTING_STATE) {
        return cancel_close(CITIZENSDK_ERROR_BUSY);
      }
    }

    // 轻量生命周期准入检查确认能够继续拆卸之前，不得清除应用观察者。因此 BUSY 关闭会使原本打开的 Host 仍保持完整可观察性并可重试。
    // Do not clear the application's observer until the cheap lifecycle gate
    // proves teardown can progress. A BUSY close therefore leaves an otherwise
    // open Host fully observable and retryable.
    const auto public_callback_code = set_event_callback(nullptr, nullptr);
    if (public_callback_code != CITIZENSDK_OK) {
      return cancel_close(public_callback_code);
    }

    if (sdk != 0 && subscribed) {
      {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        teardown_started_ = true;
        teardown_started = true;
      }
      const auto code = citizensdk_unsubscribe_capability_changes(sdk);
      if (code != CITIZENSDK_OK)
        return cancel_close(code);
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      capability_subscribed_ = false;
    }
    if (sdk != 0 && callback_installed) {
      {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        teardown_started_ = true;
        teardown_started = true;
      }
      const auto code = citizensdk_set_event_callback(sdk, nullptr, nullptr);
      if (code != CITIZENSDK_OK)
        return cancel_close(code);
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      callback_installed_ = false;
    }
    if (sdk != 0) {
      {
        std::lock_guard<std::recursive_mutex> guard(call_lock_);
        teardown_started_ = true;
        teardown_started = true;
      }
      const auto code = citizensdk_destroy(sdk);
      if (code != CITIZENSDK_OK)
        return cancel_close(code);
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      sdk_ = 0;
    }

    {
      // Core 成功销毁保证宿主服务借用与回调均已结束。begin_close() 已拒绝活动服务租约，并关闭新服务准入；此时在调用锁内提交服务关闭状态。
      // A successful Core destroy guarantees its host-service borrows and
      // callbacks have ended. begin_close() has already rejected active service
      // leases and closed new service admission. The call lock now commits
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      services_retired_ = true;
      vault_.reset();
      if (secure_database_)
        secure_database_->close();
      metadata_.reset();
      secure_database_.reset();
      if (database_)
        database_->close();
      close_in_progress_ = false;
      commit_service_closed();
    }
    return CITIZENSDK_OK;
  } catch (...) {
    return cancel_close(map_exception());
  }
}

citizensdk_error_code_t Host::submit_private(
    const std::function<citizensdk_error_code_t(citizensdk_request_id_t *)>
        &accept,
    RequestRouter::Handler handler, citizensdk_request_id_t *out_request,
    RequestRouter::Cancellation cancel) {
  if (!accept || !handler || out_request == nullptr) {
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  *out_request = 0;
  std::lock_guard<std::mutex> submission(private_submit_lock_);
  {
    std::lock_guard<std::recursive_mutex> call(call_lock_);
    if (sdk_ == 0 || teardown_started_ || create_in_progress_ ||
        close_in_progress_ || services_retired_) {
      return CITIZENSDK_ERROR_INVALID_STATE;
    }
  }
  try {
    private_requests_.prime(std::move(handler), std::move(cancel));
    try {
      completion_admission_.begin();
    } catch (...) {
      private_requests_.cancel_primed();
      throw;
    }
  } catch (...) {
    return map_exception();
  }
  citizensdk_request_id_t request = 0;
  citizensdk_error_code_t code = CITIZENSDK_ERROR_INTERNAL;
  try {
    code = accept(&request);
  } catch (...) {
    code = map_exception();
  }
  if (request == 0) {
    private_requests_.cancel_primed();
    completion_admission_.publish_route();
    *out_request = request;
    return code == CITIZENSDK_OK ? CITIZENSDK_ERROR_INTEGRITY : code;
  }
  // 在接受（）之前，处理程序被完全分配。 绑定整数ID是 非分配，因此每个被接受的结果——包括成功的准备 钱包隐藏在错误返回的验收中——有一个清理所有者。
  // The handler was fully allocated before accept(). Binding the integer ID is
  // non-allocating, so every accepted result—including a successful prepared
  // wallet hidden inside an error-returning acceptance—has a cleanup owner.
  private_requests_.bind(request);
  // 发布屏障前写出真实编号，早到终态回调可安全观察已绑定请求。 / Write the real number before releasing the barrier, and you can safely observe the bound request when you arrive at the final callback early.
  *out_request = request;
  completion_admission_.publish_route();
  return code;
}

bool Host::has_any_wallet_key(uint32_t index) {
  return service_call([&] { return vault_->has_any_wallet_key(index); });
}
void Host::vault_authorize_add_accounts(
    uint64_t host_operation_id, const WalletKey &key,
    const std::array<uint8_t, 16> &operation_id) {
  service_call([&] {
    require(vault_ != nullptr, CITIZENSDK_ERROR_UNSUPPORTED,
            "wallet host is disabled");
    vault_->authorize_add_accounts(host_operation_id, key, operation_id);
  });
}
void Host::vault_ensure(uint64_t host_operation_id, const WalletKey &key,
                        const std::array<uint8_t, 16> &operation_id) {
  service_call([&] {
    require(vault_ != nullptr, CITIZENSDK_ERROR_UNSUPPORTED,
            "wallet host is disabled");
    vault_->ensure_wallet_kek(host_operation_id, key, operation_id);
  });
}
bool Host::vault_has(const WalletKey &key) {
  return service_call([&] {
    require(vault_ != nullptr, CITIZENSDK_ERROR_UNSUPPORTED,
            "wallet host is disabled");
    return vault_->has_wallet_kek(key);
  });
}
Bytes Host::vault_wrap(uint64_t host_operation_id, const WalletKey &key,
                       const std::array<uint8_t, 16> &operation_id,
                       const uint8_t plaintext_dek[32]) {
  return service_call([&] {
    require(vault_ != nullptr, CITIZENSDK_ERROR_UNSUPPORTED,
            "wallet host is disabled");
    return vault_->wrap_dek(host_operation_id, key, operation_id,
                            plaintext_dek);
  });
}
void Host::vault_unwrap(uint64_t host_operation_id, const WalletKey &key,
                        const Bytes &wrapped_dek,
                        uint8_t plaintext_dek_out[32]) {
  service_call([&] {
    require(vault_ != nullptr, CITIZENSDK_ERROR_UNSUPPORTED,
            "wallet host is disabled");
    vault_->unwrap_dek(host_operation_id, key, wrapped_dek, plaintext_dek_out);
  });
}
void Host::vault_retire(const WalletKey &key,
                        const std::array<uint8_t, 16> &operation_id) {
  service_call([&] {
    require(vault_ != nullptr, CITIZENSDK_ERROR_UNSUPPORTED,
            "wallet host is disabled");
    vault_->retire_wallet_kek(key, operation_id);
  });
}

} // namespace citizen_sdk::linux



namespace citizen_sdk::linux {

void Host::begin_service() {
  std::lock_guard<std::mutex> guard(service_lock_);
  if (service_state_ == ServiceState::kClosing ||
      service_state_ == ServiceState::kClosed) {
    throw HostError(CITIZENSDK_ERROR_INVALID_STATE,
                    "CitizenSDK Host services are closing or closed");
  }
  if (service_count_ == std::numeric_limits<uint64_t>::max()) {
    throw HostError(CITIZENSDK_ERROR_UNAVAILABLE,
                    "CitizenSDK Host service lease capacity is exhausted");
  }
  ++service_count_;
}

void Host::finish_service() noexcept {
  std::lock_guard<std::mutex> guard(service_lock_);
  if (service_count_ == 0)
    std::terminate();
  --service_count_;
}

bool Host::begin_service_close() {
  std::lock_guard<std::mutex> guard(service_lock_);
  if (service_state_ == ServiceState::kClosed)
    return false;
  if (service_close_active_ || service_count_ != 0) {
    throw HostError(CITIZENSDK_ERROR_BUSY,
                    "CitizenSDK Host still owns a service or close attempt");
  }
  service_state_ = ServiceState::kClosing;
  service_close_active_ = true;
  return true;
}

void Host::cancel_service_close(bool teardown_started) noexcept {
  std::lock_guard<std::mutex> guard(service_lock_);
  service_close_active_ = false;
  if (service_state_ == ServiceState::kClosing && !teardown_started)
    service_state_ = ServiceState::kOpen;
}

void Host::commit_service_closed() noexcept {
  std::lock_guard<std::mutex> guard(service_lock_);
  service_close_active_ = false;
  service_state_ = ServiceState::kClosed;
}

} // namespace citizen_sdk::linux
#endif
