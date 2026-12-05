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
#include <windows.h>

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
    SecureZeroMemory(memory, size);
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

// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

#ifndef WINDOWS_HOST_HPP
#define WINDOWS_HOST_HPP


// 声明Windows链信任资产的持有和安全读取接口。 / Declare the holding and secure reading interface of Windows chain trust assets.


#include <filesystem>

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

// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

#ifndef WINDOWS_SECURITY_HPP
#define WINDOWS_SECURITY_HPP


// 声明Windows CNG硬件密钥能力、属性校验和错误映射。 / Declare Windows CNG hardware key capability, attribute check and error mapping.


#include <cstdint>
#include <optional>
#include <string>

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


// 声明跨进程代际锁、系统金库服务和受控机密操作接口。 / Declare cross-process intergenerational lock, system vault service and controlled confidential operation interface.


#include <array>
#include <vector>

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


#endif // WINDOWS_SECURITY_HPP

// 声明Windows HANDLE VFS及SQLite同步资源和提交前安全检查。 / Declare Windows HANDLE VFS and SQLite synchronization resources and pre-submission security check.

#ifndef WINDOWS_SQLITE_HPP
#define WINDOWS_SQLITE_HPP

#include <filesystem>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <type_traits>
#include <vector>
#include <sqlite3.h>

namespace citizen_sdk::windows {

class HandleSQLiteVfs;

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
        // 安全检查和结果构造都在 COMMIT 之前；持久提交后不能再抛错。 / SECURITY CHECK AND RESULT CONSTRUCTION ARE BEFORE COMMIT; NO MORE MISTAKES CAN BE THROWn AFTER PERSISTENT SUBMISSION.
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
  void enforce_file_permissions();
  std::recursive_mutex lock_;
  sqlite3 *database_{};
  std::shared_ptr<Directory> directory_;
  std::string file_name_;
  std::unique_ptr<HandleSQLiteVfs> vfs_;
};

}  // namespace citizen_sdk::windows

#endif

// 声明Windows相机帧、像素转换、灯光及捕获生命周期接口。 / Declare the Windows camera frame, pixel conversion, lighting and capture lifecycle interface.

#ifndef WINDOWS_CAMERA_HPP
#define WINDOWS_CAMERA_HPP
#include <cstdint>
#include <cstddef>
#include <functional>
#include <memory>
#include <string>
#include <vector>
namespace citizen_sdk::windows {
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
}  // namespace citizen_sdk::windows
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

namespace citizen_sdk::windows {

class QrCapture;

class Host final : public std::enable_shared_from_this<Host> {
public:
  Host(std::filesystem::path storage_root, std::string country_code,
       std::vector<uint8_t> network_config, bool isolated_storage,
       std::string application_id,
       void *hwnd, uint32_t modules);
  Host(const Host &) = delete;
  Host &operator=(const Host &) = delete;
  ~Host();

  citizensdk_error_code_t create_sdk(citizensdk_handle_t *out_sdk);
  uint32_t modules() const noexcept { return modules_; }
  citizensdk_handle_t sdk() const noexcept;
  citizensdk_handle_t public_sdk() const noexcept;
  citizensdk_error_code_t
  set_event_callback(citizensdk_event_callback_t callback, void *context);
  citizensdk_error_code_t set_parent_window(void *hwnd) noexcept;
  WindowLease acquire_parent_window() const noexcept;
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
  WindowRef parent_window_;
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

} // namespace citizen_sdk::windows

#endif

#ifndef CITIZENSDK_CHECK
// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

// 以已验证目录句柄读取Windows链资产，拒绝链接、替换和不可信文件。 / Read Windows chain assets with the verified directory handle and reject links, replacements and untrustworthy files.
#include <algorithm>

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

// 按原链接目标归并同功能平台服务，保持原命名空间、接口及资源语义。 / Mergent the same functional platform services according to the original link goal, and maintain the original namespace, interface and resource semantics.

// 协调Windows金库记录、TPM和授权，以代际锁管理机密及永久退役。 / Coordinate Windows vault records, TPM and authorization to manage confidentiality and permanent retirement with intergenerational locks.

#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <ncrypt.h>
#include <map>
#include <future>
#include <chrono>
#include <algorithm>
#include <utility>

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
  require(output != nullptr, CITIZENSDK_ERROR_INVALID_ARGUMENT,
          "CitizenSDK DEK output must be an exact Rust-owned 32-byte view");
  secure_zero(output, 32);
  try {
    require(wrapped.size() == kRsaBytes, CITIZENSDK_ERROR_INVALID_ARGUMENT,
            "CitizenSDK wrapped DEK must be an RSA-2048 block");
    // 输出已清零后再检查命名空间，拒绝路径也不留下调用方缓冲区内容。
    require(object.key_name.rfind(cng_key_prefix(key_namespace_),0)==0,CITIZENSDK_ERROR_INTEGRITY,"TPM key belongs to another namespace");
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

// Windows HANDLE VFS与SQLite连接资源；schema和业务事务规则归Rust Store。 / Windows HANDLE VFS and SQLite connection resources; Rust Store owns schema and business-transaction rules.

#include <algorithm>
#include <cstdio>
#include <array>
#include <atomic>
#include <cctype>
#include <cstring>
#include <exception>
#include <limits>
#include <map>
#include <new>
#include <string_view>
#include <utility>

#ifndef SQLITE_OPEN_NOFOLLOW
#error "CitizenSDK requires SQLite SQLITE_OPEN_NOFOLLOW support"
#endif

namespace citizen_sdk::windows {
namespace {
HostError sqlite_error(sqlite3 *database, const char *message) {
#if defined(CITIZENSDK_SQLITE_TEST_DIAGNOSTICS)
  if (database != nullptr) {
    std::fprintf(stderr,
                 "CitizenSDK SQLite test diagnostic: operation=%s primary=%d extended=%d\n",
                 message == nullptr ? "unknown" : message,
                 sqlite3_errcode(database), sqlite3_extended_errcode(database));
  }
#endif
  return HostError(CITIZENSDK_ERROR_STORAGE,
                   database == nullptr ? message : sqlite3_errmsg(database));
}

void sqlite_test_shm_diagnostic(const char *stage, int page, int size,
                                int extend, DWORD system_error = 0) noexcept {
#if defined(CITIZENSDK_SQLITE_TEST_DIAGNOSTICS)
  std::fprintf(stderr,
               "CitizenSDK SQLite SHM test diagnostic: stage=%s page=%d page_size=%d extend=%d system_error=%lu\n",
               stage, page, size, extend, static_cast<unsigned long>(system_error));
#else
  (void)stage; (void)page; (void)size; (void)extend; (void)system_error;
#endif
}

int lock_range(HANDLE handle, bool exclusive, DWORD start, DWORD count) noexcept {
  OVERLAPPED overlap{};
  overlap.Offset = start;
  if (::LockFileEx(handle, LOCKFILE_FAIL_IMMEDIATELY |
          (exclusive ? LOCKFILE_EXCLUSIVE_LOCK : 0), 0, count, 0, &overlap)) return SQLITE_OK;
  const DWORD error = ::GetLastError();
  return error == ERROR_LOCK_VIOLATION || error == ERROR_IO_PENDING
      ? SQLITE_BUSY : SQLITE_IOERR_LOCK;
}

int unlock_range(HANDLE handle, DWORD start, DWORD count) noexcept {
  OVERLAPPED overlap{};
  overlap.Offset = start;
  return ::UnlockFileEx(handle, 0, count, 0, &overlap) ? SQLITE_OK : SQLITE_IOERR_UNLOCK;
}

std::string file_identity(const FILE_ID_INFO &identity) {
  std::string key(reinterpret_cast<const char *>(&identity.VolumeSerialNumber),
                  sizeof(identity.VolumeSerialNumber));
  key.append(reinterpret_cast<const char *>(identity.FileId.Identifier),
             sizeof(identity.FileId.Identifier));
  return key;
}
}  // namespace

// 不委托官方 VFS 的路径 I/O，也不使用只供 SQLite 测试的 SET_HANDLE 换柄指令。 / Do not entrust the path I/O of the official VFS, and do not use the SET_HANDLE handle change instruction only for SQLite testing.
class HandleSQLiteVfs final {
 public:
  HandleSQLiteVfs(std::shared_ptr<Directory> directory, std::string database_name)
      : directory_(std::move(directory)), database_name_(std::move(database_name)) {
    require(directory_ != nullptr && allowed_name(database_name_.c_str()),
            CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK SQLite VFS configuration is invalid");
    delegate_ = sqlite3_vfs_find(nullptr);
    require(delegate_ != nullptr, CITIZENSDK_ERROR_UNAVAILABLE,
            "CitizenSDK SQLite system services are unavailable");
    static std::atomic<uint64_t> next{1};
    uint64_t value = next.load();
    for (;;) {
      require(value != 0 && value != std::numeric_limits<uint64_t>::max(),
              CITIZENSDK_ERROR_UNAVAILABLE, "CitizenSDK SQLite VFS identities exhausted");
      if (next.compare_exchange_weak(value, value + 1)) break;
    }
    name_ = "citizensdk-handle-" + std::to_string(value);
    vfs_.iVersion = 3;
    vfs_.szOsFile = static_cast<int>(sizeof(OpenFile));
    vfs_.mxPathname = 255;
    vfs_.zName = name_.c_str();
    vfs_.pAppData = this;
    vfs_.xOpen = open_callback;
    vfs_.xDelete = delete_callback;
    vfs_.xAccess = access_callback;
    vfs_.xFullPathname = full_path_callback;
    vfs_.xDlOpen = [](sqlite3_vfs *, const char *) -> void * { return nullptr; };
    vfs_.xDlError = [](sqlite3_vfs *, int size, char *out) {
      if (size > 0 && out != nullptr) out[0] = '\0';
    };
    vfs_.xDlSym = [](sqlite3_vfs *, void *, const char *) -> void (*)(void) { return nullptr; };
    vfs_.xDlClose = [](sqlite3_vfs *, void *) {};
    vfs_.xRandomness = [](sqlite3_vfs *v, int n, char *out) {
      auto *d = owner(v)->delegate_;
      return d->xRandomness == nullptr ? 0 : d->xRandomness(d, n, out);
    };
    vfs_.xSleep = [](sqlite3_vfs *v, int n) {
      auto *d = owner(v)->delegate_;
      return d->xSleep == nullptr ? 0 : d->xSleep(d, n);
    };
    vfs_.xCurrentTime = [](sqlite3_vfs *v, double *out) {
      auto *d = owner(v)->delegate_;
      return d->xCurrentTime == nullptr ? SQLITE_ERROR : d->xCurrentTime(d, out);
    };
    vfs_.xGetLastError = [](sqlite3_vfs *, int size, char *out) {
      if (size > 0 && out != nullptr) out[0] = '\0';
      return 0;
    };
    vfs_.xCurrentTimeInt64 = [](sqlite3_vfs *v, sqlite3_int64 *out) {
      auto *d = owner(v)->delegate_;
      if (d->iVersion >= 2 && d->xCurrentTimeInt64 != nullptr) return d->xCurrentTimeInt64(d, out);
      double time = 0;
      const int code = d->xCurrentTime == nullptr ? SQLITE_ERROR : d->xCurrentTime(d, &time);
      if (code == SQLITE_OK && out != nullptr) *out = static_cast<sqlite3_int64>(time * 86400000.0);
      return code;
    };
    vfs_.xSetSystemCall = [](sqlite3_vfs *, const char *, sqlite3_syscall_ptr) { return SQLITE_NOTFOUND; };
    vfs_.xGetSystemCall = [](sqlite3_vfs *, const char *) -> sqlite3_syscall_ptr { return nullptr; };
    vfs_.xNextSystemCall = [](sqlite3_vfs *, const char *) -> const char * { return nullptr; };
    require(sqlite3_vfs_register(&vfs_, 0) == SQLITE_OK, CITIZENSDK_ERROR_STORAGE,
            "CitizenSDK SQLite HANDLE VFS registration failed");
    registered_ = true;
  }
  ~HandleSQLiteVfs() { if (registered_) (void)sqlite3_vfs_unregister(&vfs_); }
  const char *name() const noexcept { return name_.c_str(); }

 private:
  static constexpr DWORD kPending = 0x40000000;
  static constexpr DWORD kReserved = kPending + 1;
  static constexpr DWORD kShared = kPending + 2;
  static constexpr DWORD kSharedCount = 510;
  static constexpr DWORD kShmBase = (22 + SQLITE_SHM_NLOCK) * 4;
  static constexpr DWORD kDeadman = kShmBase + SQLITE_SHM_NLOCK;

  struct Region final {
    UniqueHandle mapping;
    void *base{};
    std::size_t delta{};
    Region() = default;
    Region(const Region &) = delete;
    Region &operator=(const Region &) = delete;
    Region(Region &&other) noexcept : mapping(std::move(other.mapping)),
        base(std::exchange(other.base, nullptr)), delta(other.delta) {}
    Region &operator=(Region &&other) noexcept {
      if (this != &other) {
        if (base != nullptr) (void)::UnmapViewOfFile(base);
        mapping = std::move(other.mapping);
        base = std::exchange(other.base, nullptr);
        delta = other.delta;
      }
      return *this;
    }
    ~Region() { if (base != nullptr) (void)::UnmapViewOfFile(base); }
  };

  struct ShmConnection;
  struct ShmNode final {
    std::shared_ptr<Directory> directory;
    std::wstring name;
    std::string key;
    UniqueHandle handle;
    FILE_ID_INFO identity{};
    std::mutex mutex;
    bool poisoned{};
    int page_size{};
    std::vector<Region> regions;
    std::vector<ShmConnection *> connections;
  };
  struct ShmConnection final {
    std::shared_ptr<ShmNode> node;
    unsigned shared_mask{};
    unsigned exclusive_mask{};
  };
  struct FileState final {
    HandleSQLiteVfs *owner{};
    UniqueHandle handle;
    FILE_ID_INFO identity{};
    std::string name;
    std::mutex io_mutex;
    int level{SQLITE_LOCK_NONE};
    bool poisoned{};
    bool shared{}, reserved{}, pending{}, exclusive{};
    std::unique_ptr<ShmConnection> shm;
  };
  struct OpenFile final { sqlite3_file base; FileState *state; };
  inline static std::mutex shm_mutex_;
  inline static std::map<std::string, std::weak_ptr<ShmNode>> shm_nodes_;

  static HandleSQLiteVfs *owner(sqlite3_vfs *value) noexcept {
    return static_cast<HandleSQLiteVfs *>(value->pAppData);
  }
  static FileState *state(sqlite3_file *value) noexcept {
    return reinterpret_cast<OpenFile *>(value)->state;
  }
  bool allowed_name(const char *value) const noexcept {
    if (value == nullptr) return false;
    const std::string_view name(value);
    if (name.empty() || name.find_first_of("/\\:") != std::string_view::npos) return false;
    if (name == database_name_) return true;
    if (name.size() <= database_name_.size() || name.substr(0, database_name_.size()) != database_name_) return false;
    const auto suffix = name.substr(database_name_.size());
    return suffix == "-wal" || suffix == "-shm" || suffix == "-journal";
  }
  static bool valid(FileState *file) noexcept {
    try {
      if (file == nullptr || file->owner == nullptr || !file->handle || file->poisoned) return false;
      file->owner->directory_->verify_file(file->handle.get());
      return Directory::same_identity(file->identity, Directory::identity(file->handle.get()));
    } catch (...) { return false; }
  }
  static void valid_shm(const ShmNode &node) {
    require(static_cast<bool>(node.handle) && !node.poisoned, CITIZENSDK_ERROR_STORAGE,
            "CitizenSDK SHM is closed or its lock state is uncertain");
    node.directory->verify_file(node.handle.get());
    require(Directory::same_identity(node.identity, Directory::identity(node.handle.get())),
            CITIZENSDK_ERROR_PERMISSION_DENIED, "CitizenSDK SHM identity changed");
  }

  static int open_callback(sqlite3_vfs *vfs, const char *name, sqlite3_file *out,
                           int flags, int *out_flags) noexcept {
    if (vfs == nullptr || out == nullptr || vfs->pAppData == nullptr) return SQLITE_CANTOPEN;
    std::memset(out, 0, sizeof(OpenFile));
    try {
      auto *self = owner(vfs);
      // temp_store=MEMORY；没有不受控临时路径或匿名磁盘文件旁路。 / temp_store=MEMORY; there is no uncontrolled temporary path or anonymous disk file bypass.
      if (!self->allowed_name(name) || (flags & SQLITE_OPEN_DELETEONCLOSE) != 0 ||
          ((flags & SQLITE_OPEN_MAIN_DB) != 0 && (flags & SQLITE_OPEN_NOFOLLOW) == 0)) return SQLITE_CANTOPEN;
      const bool readonly = (flags & SQLITE_OPEN_READONLY) != 0;
      const ULONG disposition = (flags & SQLITE_OPEN_CREATE) == 0 ? 1 :
          ((flags & SQLITE_OPEN_EXCLUSIVE) != 0 ? 2 : 3);
      auto value = std::make_unique<FileState>();
      value->owner = self;
      value->name = name;
      value->handle = self->directory_->open(Directory::utf16(value->name),
          GENERIC_READ | (readonly ? 0 : GENERIC_WRITE), disposition);
      value->identity = Directory::identity(value->handle.get());
      auto *file = reinterpret_cast<OpenFile *>(out);
      file->state = value.release();
      file->base.pMethods = &methods_;
      if (out_flags != nullptr) *out_flags = readonly ? SQLITE_OPEN_READONLY : SQLITE_OPEN_READWRITE;
      return SQLITE_OK;
    } catch (const std::bad_alloc &) { return SQLITE_NOMEM; }
    catch (...) { return SQLITE_CANTOPEN; }
  }
  static int delete_callback(sqlite3_vfs *vfs, const char *name, int) noexcept {
    try {
      auto *self = owner(vfs);
      if (!self->allowed_name(name)) return SQLITE_IOERR_DELETE;
      auto file = self->directory_->find(Directory::utf16(name), DELETE | GENERIC_READ | GENERIC_WRITE);
      if (!file) return SQLITE_IOERR_DELETE_NOENT;
      FILE_DISPOSITION_INFO deletion{TRUE};
      // Windows 官方 VFS 不提供目录 fsync；此处只报告真实句柄删除结果。 / Windows official VFS does not provide the directory fsync; only the real handle deletion results are reported here.
      return ::SetFileInformationByHandle(file->get(), FileDispositionInfo, &deletion, sizeof(deletion))
          ? SQLITE_OK : SQLITE_IOERR_DELETE;
    } catch (...) { return SQLITE_IOERR_DELETE; }
  }
  static int access_callback(sqlite3_vfs *vfs, const char *name, int flags, int *out) noexcept {
    if (out == nullptr) return SQLITE_IOERR_ACCESS;
    *out = 0;
    try {
      auto *self = owner(vfs);
      if (!self->allowed_name(name) || (flags != SQLITE_ACCESS_EXISTS &&
          flags != SQLITE_ACCESS_READ && flags != SQLITE_ACCESS_READWRITE)) return SQLITE_IOERR_ACCESS;
      auto file = self->directory_->find(Directory::utf16(name),
          GENERIC_READ | (flags == SQLITE_ACCESS_READWRITE ? GENERIC_WRITE : 0));
      *out = file.has_value() ? 1 : 0;
      return SQLITE_OK;
    } catch (...) { return SQLITE_IOERR_ACCESS; }
  }
  static int full_path_callback(sqlite3_vfs *vfs, const char *name, int size, char *out) noexcept {
    if (!owner(vfs)->allowed_name(name) || out == nullptr || size <= 0) return SQLITE_CANTOPEN;
    const std::size_t length = std::strlen(name);
    if (length >= static_cast<std::size_t>(size)) return SQLITE_CANTOPEN;
    std::memcpy(out, name, length + 1);
    return SQLITE_OK;
  }
  static int close_file(sqlite3_file *value) noexcept {
    auto *file = reinterpret_cast<OpenFile *>(value);
    int code = SQLITE_OK;
    if (file->state != nullptr && file->state->shm) code = shm_unmap(value, 0);
    delete file->state;
    file->state = nullptr;
    file->base.pMethods = nullptr;
    return code;
  }
  static bool range_ok(int count, sqlite3_int64 offset) noexcept {
    return count >= 0 && offset >= 0 && offset <= std::numeric_limits<sqlite3_int64>::max() - count;
  }
  static int read_file(sqlite3_file *value, void *out, int count, sqlite3_int64 offset) noexcept {
    auto *file = state(value);
    if (!range_ok(count, offset) || !valid(file) || (count > 0 && out == nullptr)) return SQLITE_IOERR_READ;
    std::lock_guard<std::mutex> guard(file->io_mutex);
    LARGE_INTEGER position{}; position.QuadPart = offset;
    if (!::SetFilePointerEx(file->handle.get(), position, nullptr, FILE_BEGIN)) return SQLITE_IOERR_READ;
    auto *cursor = static_cast<uint8_t *>(out);
    int remaining = count;
    while (remaining > 0) {
      DWORD actual = 0;
      if (!::ReadFile(file->handle.get(), cursor, static_cast<DWORD>(remaining), &actual, nullptr)) return SQLITE_IOERR_READ;
      if (actual == 0) { std::memset(cursor, 0, remaining); return SQLITE_IOERR_SHORT_READ; }
      cursor += actual; remaining -= static_cast<int>(actual);
    }
    return SQLITE_OK;
  }
  static int write_file(sqlite3_file *value, const void *input, int count, sqlite3_int64 offset) noexcept {
    auto *file = state(value);
    if (!range_ok(count, offset) || !valid(file) || (count > 0 && input == nullptr)) return SQLITE_IOERR_WRITE;
    std::lock_guard<std::mutex> guard(file->io_mutex);
    LARGE_INTEGER position{}; position.QuadPart = offset;
    if (!::SetFilePointerEx(file->handle.get(), position, nullptr, FILE_BEGIN)) return SQLITE_IOERR_WRITE;
    auto *cursor = static_cast<const uint8_t *>(input);
    int remaining = count;
    while (remaining > 0) {
      DWORD actual = 0;
      if (!::WriteFile(file->handle.get(), cursor, static_cast<DWORD>(remaining), &actual, nullptr) || actual == 0) return SQLITE_IOERR_WRITE;
      cursor += actual; remaining -= static_cast<int>(actual);
    }
    return SQLITE_OK;
  }
  static int truncate_file(sqlite3_file *value, sqlite3_int64 size) noexcept {
    auto *file = state(value);
    if (size < 0 || !valid(file)) return SQLITE_IOERR_TRUNCATE;
    std::lock_guard<std::mutex> guard(file->io_mutex);
    FILE_END_OF_FILE_INFO end{}; end.EndOfFile.QuadPart = size;
    return ::SetFileInformationByHandle(file->handle.get(), FileEndOfFileInfo, &end, sizeof(end))
        ? SQLITE_OK : SQLITE_IOERR_TRUNCATE;
  }
  static int sync_file(sqlite3_file *value, int) noexcept {
    auto *file = state(value);
    return valid(file) && ::FlushFileBuffers(file->handle.get()) ? SQLITE_OK : SQLITE_IOERR_FSYNC;
  }
  static int file_size(sqlite3_file *value, sqlite3_int64 *out) noexcept {
    auto *file = state(value);
    LARGE_INTEGER size{};
    if (out == nullptr || !valid(file) || !::GetFileSizeEx(file->handle.get(), &size) || size.QuadPart < 0) return SQLITE_IOERR_FSTAT;
    *out = size.QuadPart; return SQLITE_OK;
  }
  static int lock_file(sqlite3_file *value, int requested) noexcept {
    auto *file = state(value);
    if (!valid(file)) return SQLITE_IOERR_LOCK;
    if (requested <= file->level) return SQLITE_OK;
    const HANDLE handle = file->handle.get();
    if (requested == SQLITE_LOCK_SHARED) {
      int code = lock_range(handle, false, kPending, 1);
      if (code != SQLITE_OK) return code;
      code = lock_range(handle, false, kShared, kSharedCount);
      const int released = unlock_range(handle, kPending, 1);
      if (code == SQLITE_OK) { file->shared = true; file->level = SQLITE_LOCK_SHARED; }
      if (released != SQLITE_OK) file->poisoned = true;
      return released == SQLITE_OK ? code : released;
    }
    if (requested == SQLITE_LOCK_RESERVED) {
      const int code = lock_range(handle, true, kReserved, 1);
      if (code == SQLITE_OK) { file->reserved = true; file->level = SQLITE_LOCK_RESERVED; }
      return code;
    }
    if (requested != SQLITE_LOCK_PENDING && requested != SQLITE_LOCK_EXCLUSIVE) return SQLITE_IOERR_LOCK;
    if (!file->pending) {
      const int code = lock_range(handle, true, kPending, 1);
      if (code != SQLITE_OK) return code;
      file->pending = true;
    }
    file->level = SQLITE_LOCK_PENDING;
    if (requested == SQLITE_LOCK_PENDING) return SQLITE_OK;
    // Windows 不能用独占锁直接覆盖自己的共享锁；PENDING 保持期间先释放再升级。 / Windows cannot directly overwrite its own shared lock with the exclusive lock; release it before upgrading during the PENDING maintenance period.
    if (file->shared) {
      if (unlock_range(handle, kShared, kSharedCount) != SQLITE_OK) {
        file->poisoned = true;
        return SQLITE_IOERR_UNLOCK;
      }
      file->shared = false;
    }
    const int code = lock_range(handle, true, kShared, kSharedCount);
    if (code == SQLITE_OK) { file->exclusive = true; file->level = SQLITE_LOCK_EXCLUSIVE; return SQLITE_OK; }
    if (lock_range(handle, false, kShared, kSharedCount) != SQLITE_OK) {
      file->poisoned = true;
      return SQLITE_IOERR_LOCK;
    }
    file->shared = true;
    return code;
  }
  static int unlock_file(sqlite3_file *value, int requested) noexcept {
    auto *file = state(value);
    if (file == nullptr || !file->handle) return SQLITE_IOERR_UNLOCK;
    if (requested != SQLITE_LOCK_NONE && requested != SQLITE_LOCK_SHARED) return SQLITE_IOERR_UNLOCK;
    if (requested >= file->level) return SQLITE_OK;
    const HANDLE handle = file->handle.get();
    int result = SQLITE_OK;
    // 释放既有锁不是新 I/O 准入；ACL/线程身份变化和分配失败不能阻断清理。 / Releasing the existing lock is not a new I/O access; ACL/thread identity change and allocation failure cannot block the cleaning.
    // 全程只使用仍存活的原句柄与持锁记账，不重读 SID/DACL、不分配内存。 / The whole process only uses the surviving original handle and locked accounting, does not re-read SID/DACL, and does not allocate memory.
    const auto release = [&](bool &held, DWORD start, DWORD count) noexcept {
      if (!held) return;
      if (unlock_range(handle, start, count) == SQLITE_OK) held = false;
      else { file->poisoned = true; result = SQLITE_IOERR_UNLOCK; }
    };
    release(file->exclusive, kShared, kSharedCount);
    if (requested == SQLITE_LOCK_SHARED && !file->shared && !file->exclusive) {
      if (lock_range(handle, false, kShared, kSharedCount) == SQLITE_OK) file->shared = true;
      else { file->poisoned = true; result = SQLITE_IOERR_UNLOCK; }
    }
    if (requested == SQLITE_LOCK_NONE) release(file->shared, kShared, kSharedCount);
    release(file->reserved, kReserved, 1);
    release(file->pending, kPending, 1);
    if (result == SQLITE_OK) file->level = requested;
    return result;
  }
  static int reserved_lock(sqlite3_file *value, int *out) noexcept {
    auto *file = state(value);
    if (out == nullptr || !valid(file)) return SQLITE_IOERR_CHECKRESERVEDLOCK;
    if (file->reserved || file->exclusive) { *out = 1; return SQLITE_OK; }
    const int code = lock_range(file->handle.get(), true, kReserved, 1);
    if (code == SQLITE_BUSY) { *out = 1; return SQLITE_OK; }
    if (code != SQLITE_OK) return SQLITE_IOERR_CHECKRESERVEDLOCK;
    *out = 0;
    if (unlock_range(file->handle.get(), kReserved, 1) == SQLITE_OK) return SQLITE_OK;
    file->poisoned = true;
    return SQLITE_IOERR_CHECKRESERVEDLOCK;
  }
  static int control(sqlite3_file *value, int operation, void *argument) noexcept {
    auto *file = state(value);
    if (file == nullptr) return SQLITE_IOERR;
    if (operation == SQLITE_FCNTL_LOCKSTATE && argument != nullptr) {
      *static_cast<int *>(argument) = file->level; return SQLITE_OK;
    }
    if (operation == SQLITE_FCNTL_HAS_MOVED && argument != nullptr) {
      *static_cast<int *>(argument) = valid(file) ? 0 : 1; return SQLITE_OK;
    }
    if (operation == SQLITE_FCNTL_VFSNAME && argument != nullptr) {
      *static_cast<char **>(argument) = sqlite3_mprintf("%s", file->owner->name_.c_str());
      return *static_cast<char **>(argument) == nullptr ? SQLITE_NOMEM : SQLITE_OK;
    }
    if (operation == SQLITE_FCNTL_SYNC) return sync_file(value, 0);
    return SQLITE_NOTFOUND;
  }

  static int open_shm(FileState &file) {
    if (file.shm) return SQLITE_OK;
    auto connection = std::make_unique<ShmConnection>();
    const auto key = file_identity(file.identity);
    std::lock_guard<std::mutex> registry(shm_mutex_);
    auto existing = shm_nodes_.find(key);
    auto node = existing == shm_nodes_.end() ? std::shared_ptr<ShmNode>() : existing->second.lock();
    if (!node) {
      node = std::make_shared<ShmNode>();
      node->directory = file.owner->directory_;
      node->name = Directory::utf16(file.name + "-shm");
      node->key = key;
      node->handle = node->directory->open(node->name, GENERIC_READ | GENERIC_WRITE, 3);
      node->identity = Directory::identity(node->handle.get());
      int code = lock_range(node->handle.get(), true, kDeadman, 1);
      if (code == SQLITE_OK) {
        FILE_END_OF_FILE_INFO end{};
        if (!::SetFileInformationByHandle(node->handle.get(), FileEndOfFileInfo, &end, sizeof(end))) return SQLITE_IOERR_SHMSIZE;
        // 同 HANDLE 允许共享锁覆盖独占锁；一次 unlock 先释放独占锁，不留 DMS 空窗。 / The same HANDLE allows the shared lock to cover the exclusive lock; once unlock, the exclusive lock is released first, leaving no DMS empty window.
        code = lock_range(node->handle.get(), false, kDeadman, 1);
        if (code != SQLITE_OK || unlock_range(node->handle.get(), kDeadman, 1) != SQLITE_OK) return SQLITE_IOERR_SHMLOCK;
      } else if (code == SQLITE_BUSY) {
        code = lock_range(node->handle.get(), false, kDeadman, 1);
        if (code != SQLITE_OK) return code;
      } else return SQLITE_IOERR_SHMLOCK;
      shm_nodes_[key] = node;
    }
    std::lock_guard<std::mutex> guard(node->mutex);
    valid_shm(*node);
    connection->node = node;
    node->connections.push_back(connection.get());
    file.shm = std::move(connection);
    return SQLITE_OK;
  }
  static int shm_map(sqlite3_file *value, int page, int size, int extend, void volatile **out) noexcept {
    if (out == nullptr) {
      sqlite_test_shm_diagnostic("null-output", page, size, extend);
      return SQLITE_IOERR_SHMMAP;
    }
    *out = nullptr;
    auto *file = state(value);
    if (!valid(file) || page < 0 || size <= 0) {
      sqlite_test_shm_diagnostic("invalid-input", page, size, extend);
      return SQLITE_IOERR_SHMMAP;
    }
    const char *stage = "open-shm";
    try {
      const int code = open_shm(*file);
      if (code != SQLITE_OK) return code;
      auto node = file->shm->node;
      std::lock_guard<std::mutex> guard(node->mutex);
      stage = "validate-shm";
      valid_shm(*node);
      if (node->page_size != 0 && node->page_size != size) return SQLITE_IOERR_SHMSIZE;
      node->page_size = size;
      // WAL 可在长期读事务期间合法增长；不添加 64 页等产品合同之外的上限。 / WAL can legitimately grow during long-running read transactions; add no limits such as 64 pages outside the product contract.
      const uint64_t pages = static_cast<uint64_t>(page) + 1;
      if (pages > std::numeric_limits<uint64_t>::max() / static_cast<uint64_t>(size) ||
          pages > node->regions.max_size()) return SQLITE_IOERR_SHMSIZE;
      const uint64_t required = pages * static_cast<uint64_t>(size);
      if (required > static_cast<uint64_t>(std::numeric_limits<LONGLONG>::max())) return SQLITE_IOERR_SHMSIZE;
      if constexpr (sizeof(std::size_t) < sizeof(uint64_t)) {
        if (required > std::numeric_limits<std::size_t>::max()) return SQLITE_IOERR_SHMSIZE;
      }
      LARGE_INTEGER current{};
      if (!::GetFileSizeEx(node->handle.get(), &current) || current.QuadPart < 0) return SQLITE_IOERR_SHMSIZE;
      if (static_cast<uint64_t>(current.QuadPart) < required && extend == 0) return SQLITE_OK;
      if (node->regions.size() < pages) node->regions.resize(static_cast<std::size_t>(pages));
      auto &region = node->regions[page];
      if (region.base == nullptr) {
        SYSTEM_INFO info{}; ::GetSystemInfo(&info);
        if (info.dwAllocationGranularity == 0) {
          sqlite_test_shm_diagnostic("allocation-granularity", page, size, extend);
          return SQLITE_IOERR_SHMMAP;
        }
        const uint64_t offset = static_cast<uint64_t>(page) * static_cast<uint64_t>(size);
        const uint64_t aligned = offset - offset % info.dwAllocationGranularity;
        const auto delta = static_cast<std::size_t>(offset - aligned);
        // 映射大小可扩展同一 SHM 文件；偏移按 Windows allocation granularity 对齐。 / The mapping size can be extended to the same SHM file; the offset is aligned according to the Windows allocation granularity.
        stage = "CreateFileMappingW";
        HANDLE raw_mapping = ::CreateFileMappingW(node->handle.get(), nullptr, PAGE_READWRITE,
            static_cast<DWORD>(required >> 32), static_cast<DWORD>(required), nullptr);
        const DWORD mapping_error = raw_mapping == nullptr ? ::GetLastError() : ERROR_SUCCESS;
        UniqueHandle mapping(raw_mapping);
        if (!mapping) {
          sqlite_test_shm_diagnostic("CreateFileMappingW", page, size, extend, mapping_error);
          return SQLITE_IOERR_SHMMAP;
        }
        stage = "MapViewOfFile";
        void *base = ::MapViewOfFile(mapping.get(), FILE_MAP_READ | FILE_MAP_WRITE,
            static_cast<DWORD>(aligned >> 32), static_cast<DWORD>(aligned), delta + static_cast<std::size_t>(size));
        if (base == nullptr) {
          sqlite_test_shm_diagnostic("MapViewOfFile", page, size, extend, ::GetLastError());
          return SQLITE_IOERR_SHMMAP;
        }
        region.mapping = std::move(mapping); region.base = base; region.delta = delta;
      }
      *out = static_cast<uint8_t *>(region.base) + region.delta;
      return SQLITE_OK;
    } catch (const std::bad_alloc &) { return SQLITE_NOMEM; }
    catch (...) {
      sqlite_test_shm_diagnostic(stage, page, size, extend);
      return SQLITE_IOERR_SHMMAP;
    }
  }
  static int shm_lock(sqlite3_file *value, int offset, int count, int flags) noexcept {
    auto *file = state(value);
    if (file == nullptr || !file->handle || !file->shm || offset < 0 || count < 1 ||
        offset > SQLITE_SHM_NLOCK - count) return SQLITE_IOERR_SHMLOCK;
    const bool acquire = (flags & SQLITE_SHM_LOCK) != 0;
    const bool exclusive = (flags & SQLITE_SHM_EXCLUSIVE) != 0;
    if (flags != ((acquire ? SQLITE_SHM_LOCK : SQLITE_SHM_UNLOCK) |
        (exclusive ? SQLITE_SHM_EXCLUSIVE : SQLITE_SHM_SHARED)) || (!exclusive && count != 1)) return SQLITE_IOERR_SHMLOCK;
    if (acquire && !valid(file)) return SQLITE_IOERR_SHMLOCK;
    try {
      auto &connection = *file->shm;
      auto node = connection.node;
      std::lock_guard<std::mutex> guard(node->mutex);
      if (!node->handle) return SQLITE_IOERR_SHMLOCK;
      // SQLite 结束写事务可能忽略 UNLOCK 的返回值；释放不可依赖新的 ACL/SID 读取。 / SQLite may ignore the UNLOCK return value when ending a write transaction; release must not depend on new ACL/SID reads.
      if (acquire) valid_shm(*node);
      const unsigned mask = ((1u << count) - 1u) << offset;
      unsigned others_shared = 0, others_exclusive = 0;
      for (auto *other : node->connections) {
        if (other != &connection) { others_shared |= other->shared_mask; others_exclusive |= other->exclusive_mask; }
      }
      unsigned &held = exclusive ? connection.exclusive_mask : connection.shared_mask;
      if (acquire) {
        if ((held & mask) == mask) return SQLITE_OK;
        if (((connection.shared_mask | connection.exclusive_mask) & mask) != 0 ||
            (others_exclusive & mask) != 0 || (exclusive && (others_shared & mask) != 0)) return SQLITE_BUSY;
        if (exclusive || (others_shared & mask) == 0) {
          // Windows 解锁必须对应原加锁范围；逐字节获取，失败撤销本次全部锁。 / Windows unlocking must correspond to the original lock range; byte-by-byte acquisition, failure to cancel all locks this time.
          unsigned acquired = 0;
          for (int bit = offset; bit < offset + count; ++bit) {
            const int code = lock_range(node->handle.get(), exclusive, kShmBase + bit, 1);
            if (code != SQLITE_OK) {
              for (int undo = offset; undo < bit; ++undo) {
                if (unlock_range(node->handle.get(), kShmBase + undo, 1) != SQLITE_OK) {
                  node->poisoned = true;
                  held |= 1u << undo;
                }
              }
              return node->poisoned || code != SQLITE_BUSY ? SQLITE_IOERR_SHMLOCK : SQLITE_BUSY;
            }
            acquired |= 1u << bit;
          }
          held |= acquired;
        }
        held |= mask;
      } else {
        if ((held & mask) == 0) return SQLITE_OK;
        if ((held & mask) != mask) return SQLITE_IOERR_SHMLOCK;
        if (exclusive || (others_shared & mask) == 0) {
          int result = SQLITE_OK;
          for (int bit = offset; bit < offset + count; ++bit) {
            if (unlock_range(node->handle.get(), kShmBase + bit, 1) != SQLITE_OK) {
              node->poisoned = true;
              result = SQLITE_IOERR_SHMLOCK;
            } else held &= ~(1u << bit);
          }
          if (result != SQLITE_OK) return result;
        }
        held &= ~mask;
      }
      return SQLITE_OK;
    } catch (...) { return SQLITE_IOERR_SHMLOCK; }
  }
  static int shm_unmap(sqlite3_file *value, int delete_file) noexcept {
    auto *file = state(value);
    if (file == nullptr || !file->shm) return SQLITE_OK;
    auto *connection = file->shm.get();
    auto node = connection->node;
    std::lock_guard<std::mutex> registry(shm_mutex_);
    std::lock_guard<std::mutex> guard(node->mutex);
    int result = SQLITE_OK;
    // 清理不做新的 SID/DACL 准入；真实解锁失败也必须摘除连接，不能留下悬空指针。 / Clean up without new SID/DACL access; real unlock failure must also remove the connection, and the suspended pointer cannot be left.
    // 锁状态不确定时毒化同 FileId 节点，直到最后一个连接关闭才释放句柄。 / When the lock status is uncertain, it is poisoned with the FileId node, and the handle is not released until the last connection is closed.
    unsigned others_shared = 0;
    for (auto *other : node->connections) if (other != connection) others_shared |= other->shared_mask;
    for (int bit = 0; bit < SQLITE_SHM_NLOCK; ++bit) {
      const unsigned mask = 1u << bit;
      if ((connection->exclusive_mask & mask) || ((connection->shared_mask & mask) && !(others_shared & mask))) {
        if (unlock_range(node->handle.get(), kShmBase + bit, 1) != SQLITE_OK) {
          node->poisoned = true;
          result = SQLITE_IOERR_SHMLOCK;
        }
      }
    }
    node->connections.erase(std::remove(node->connections.begin(), node->connections.end(), connection), node->connections.end());
    file->shm.reset();
    if (node->connections.empty()) {
      shm_nodes_.erase(node->key);
      node->regions.clear();
      node->handle.reset();
      if (delete_file != 0 && result == SQLITE_OK) {
        try {
          auto target = node->directory->find(node->name, DELETE | GENERIC_READ | GENERIC_WRITE);
          if (target) {
            if (!Directory::same_identity(node->identity, Directory::identity(target->get()))) return SQLITE_IOERR_DELETE;
            FILE_DISPOSITION_INFO deletion{TRUE};
            if (!::SetFileInformationByHandle(target->get(), FileDispositionInfo, &deletion, sizeof(deletion))) return SQLITE_IOERR_DELETE;
          }
        } catch (const HostError &error) {
          // 另一进程仍持有 SHM 时保留文件，不能删除其活动映射或绕过分享模式。 / Another process retains files while still holding SHM, and cannot delete its activity mapping or bypass the sharing mode.
          if (error.code() != CITIZENSDK_ERROR_BUSY) return SQLITE_IOERR_DELETE;
        } catch (...) { return SQLITE_IOERR_DELETE; }
      }
    }
    return result;
  }
  inline static const sqlite3_io_methods methods_ = {
    3, close_file, read_file, write_file, truncate_file, sync_file, file_size,
    lock_file, unlock_file, reserved_lock, control,
    [](sqlite3_file *) { return 4096; }, [](sqlite3_file *) { return 0; },
    shm_map, shm_lock, [](sqlite3_file *) { std::atomic_thread_fence(std::memory_order_seq_cst); },
    shm_unmap, [](sqlite3_file *, sqlite3_int64, int, void **out) {
      if (out == nullptr) return SQLITE_IOERR;
      *out = nullptr; return SQLITE_OK;
    }, [](sqlite3_file *file, sqlite3_int64, void *) { return valid(state(file)) ? SQLITE_OK : SQLITE_IOERR; }
  };
  std::shared_ptr<Directory> directory_;
  std::string database_name_, name_;
  sqlite3_vfs *delegate_{};
  sqlite3_vfs vfs_{};
  bool registered_{};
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


SQLiteStore::SQLiteStore(const std::filesystem::path &directory, const char *file_name) {
  require(file_name != nullptr && file_name[0] != '\0' &&
              std::strchr(file_name, '/') == nullptr && std::strchr(file_name, '\\') == nullptr,
          CITIZENSDK_ERROR_INVALID_ARGUMENT, "CitizenSDK SQLite file name is invalid");
  file_name_ = file_name;
  directory_ = std::make_shared<Directory>(directory);
  try {
    enforce_file_permissions();
    vfs_ = std::make_unique<HandleSQLiteVfs>(directory_, file_name_);
    const int flags = SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE | SQLITE_OPEN_FULLMUTEX |
                      SQLITE_OPEN_PRIVATECACHE | SQLITE_OPEN_NOFOLLOW;
    if (sqlite3_open_v2(file_name_.c_str(), &database_, flags, vfs_->name()) != SQLITE_OK ||
        database_ == nullptr) {
      sqlite3 *failed = database_;
      database_ = nullptr;
      HostError error = sqlite_error(failed, "CitizenSDK state store could not be opened");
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
  directory_.reset();
}

void SQLiteStore::enforce_file_permissions() {
  require(directory_ != nullptr, CITIZENSDK_ERROR_STORAGE, "CitizenSDK state directory is closed");
  directory_->verify();
  // 主库和每个 sidecar 都独立做同句柄检查；不能仅保护主库后让 SQLite 另开路径。 / The main library and each sidecar do the same handle check independently; you can't just protect the main library and let SQLite open another path.
  const std::array<std::string, 4> names{
    file_name_, file_name_ + "-journal", file_name_ + "-wal", file_name_ + "-shm"
  };
  for (const auto &name : names) {
    auto file = directory_->find(Directory::utf16(name), GENERIC_READ | GENERIC_WRITE);
    if (file) directory_->verify_file(file->get());
  }
  if (database_ != nullptr) {
    int moved = 1;
    require(sqlite3_file_control(database_, "main", SQLITE_FCNTL_HAS_MOVED, &moved) == SQLITE_OK &&
                moved == 0, CITIZENSDK_ERROR_PERMISSION_DENIED,
            "CitizenSDK database identity changed while open");
  }
}

void SQLiteStore::execute(sqlite3 *database, const char *sql) {
  if (sqlite3_exec(database, sql, nullptr, nullptr, nullptr) != SQLITE_OK) {
    throw sqlite_error(database, "CitizenSDK SQLite command failed");
  }
}

}  // namespace citizen_sdk::windows

// 管理Windows相机帧、二维码识别和真实设备回调排空。 / Manage Windows camera frames, QR recognition, and actual device-callback draining.
#include <algorithm>
#include <condition_variable>
#include <deque>
#include <optional>
#include <windows.h>
#include <mfapi.h>
#include <wincodec.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <mfcaptureengine.h>
#include <ks.h>
#include <ksmedia.h>
#include <wrl/client.h>
#include <atomic>
#include <chrono>
#include <cstring>
#include <mutex>
#include <thread>
#include <utility>
namespace citizen_sdk::windows {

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
using Microsoft::WRL::ComPtr;
namespace {
struct Samples final {
  std::mutex lock;
  std::condition_variable changed;
  ComPtr<IMFSample> sample;
  HRESULT error{S_OK};
  bool ended{};
  bool sample_ready{};
  unsigned callbacks{};
};
class ReaderCallback final : public IMFSourceReaderCallback {
 public:
  explicit ReaderCallback(std::shared_ptr<Samples> state) : state_(std::move(state)) {}
  STDMETHODIMP QueryInterface(REFIID id, void **out) override {
    if (out == nullptr) return E_POINTER;
    *out = nullptr;
    if (id == __uuidof(IUnknown) || id == __uuidof(IMFSourceReaderCallback))
      *out = static_cast<IMFSourceReaderCallback *>(this);
    else return E_NOINTERFACE;
    AddRef(); return S_OK;
  }
  STDMETHODIMP_(ULONG) AddRef() override { return ++references_; }
  STDMETHODIMP_(ULONG) Release() override {
    const ULONG remaining = --references_; if (remaining == 0) delete this; return remaining;
  }
  STDMETHODIMP OnReadSample(HRESULT status, DWORD, DWORD flags, LONGLONG, IMFSample *sample) override {
    std::lock_guard<std::mutex> guard(state_->lock);
    ++state_->callbacks;
    if (FAILED(status)) state_->error = status;
    if ((flags & MF_SOURCE_READERF_ENDOFSTREAM) != 0) state_->ended = true;
    if ((flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) != 0)
      state_->error = MF_E_INVALIDMEDIATYPE;
    state_->sample_ready = true;
    state_->sample = sample;
    --state_->callbacks; state_->changed.notify_all(); return S_OK;
  }
  STDMETHODIMP OnFlush(DWORD) override { state_->changed.notify_all(); return S_OK; }
  STDMETHODIMP OnEvent(DWORD, IMFMediaEvent *event) override {
    HRESULT status = S_OK;
    if (event != nullptr && SUCCEEDED(event->GetStatus(&status)) && FAILED(status)) {
      std::lock_guard<std::mutex> guard(state_->lock);
      state_->error = status; state_->changed.notify_all();
    }
    return S_OK;
  }
 private:
  std::atomic<ULONG> references_{1};
  std::shared_ptr<Samples> state_;
};
void check(HRESULT status, const char *message) {
  require(SUCCEEDED(status), status == E_ACCESSDENIED ? CITIZENSDK_ERROR_PERMISSION_DENIED
                                                   : CITIZENSDK_ERROR_UNAVAILABLE, message);
}
}
struct QrCamera::Impl final {
  Frame frame;
  Failure failure;
  std::atomic<bool> stopping{false};
  std::shared_ptr<Samples> samples{std::make_shared<Samples>()};
  std::thread worker;
  std::mutex control_lock;
  ComPtr<IMFMediaSource> control_source;
  Impl(Frame value, Failure error) : frame(std::move(value)), failure(std::move(error)) {}
  void run() noexcept {
    bool com_started = false;
    bool media_started = false;
    ComPtr<IMFMediaSource> source;
    ComPtr<IMFSourceReader> reader;
    ComPtr<ReaderCallback> callback;
    IMFActivate **devices = nullptr;
    UINT32 count = 0;
    try {
      check(CoInitializeEx(nullptr, COINIT_MULTITHREADED), "COM 摄像头线程初始化失败");
      com_started = true;
      check(MFStartup(MF_VERSION, MFSTARTUP_FULL), "Media Foundation 不可用");
      media_started = true;
      ComPtr<IMFAttributes> attributes;
      check(MFCreateAttributes(&attributes, 3), "摄像头枚举不可用");
      check(attributes->SetGUID(MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                                MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID), "摄像头类型设置失败");
      check(MFEnumDeviceSources(attributes.Get(), &devices, &count), "无法枚举摄像头");
      require(count != 0 && devices != nullptr, CITIZENSDK_ERROR_UNAVAILABLE, "未发现可用摄像头");
      check(devices[0]->ActivateObject(IID_PPV_ARGS(&source)), "摄像头不可用，请检查 Windows 相机权限");
      { std::lock_guard<std::mutex> guard(control_lock); control_source = source; }
      callback.Attach(new ReaderCallback(samples));
      attributes.Reset();
      check(MFCreateAttributes(&attributes, 3), "摄像头读取器初始化失败");
      check(attributes->SetUnknown(MF_SOURCE_READER_ASYNC_CALLBACK, callback.Get()), "异步采集配置失败");
      check(attributes->SetUINT32(MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE), "像素转换配置失败");
      check(MFCreateSourceReaderFromMediaSource(source.Get(), attributes.Get(), &reader), "摄像头启动被拒绝");
      ComPtr<IMFMediaType> requested;
      check(MFCreateMediaType(&requested), "像素类型创建失败");
      check(requested->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video), "视频格式无效");
      check(requested->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_RGB32), "RGB32 格式不可用");
      check(reader->SetCurrentMediaType(static_cast<DWORD>(MF_SOURCE_READER_FIRST_VIDEO_STREAM), nullptr, requested.Get()),
            "摄像头不支持安全有界像素转换");
      ComPtr<IMFMediaType> actual;
      check(reader->GetCurrentMediaType(static_cast<DWORD>(MF_SOURCE_READER_FIRST_VIDEO_STREAM), &actual), "无法读取实际像素格式");
      UINT32 width = 0, height = 0;
      check(MFGetAttributeSize(actual.Get(), MF_MT_FRAME_SIZE, &width, &height), "摄像头尺寸无效");
      require(width > 0 && height > 0 && width <= 4096 && height <= 4096,
              CITIZENSDK_ERROR_INVALID_ARGUMENT, "摄像头尺寸超过上限");
      UINT32 encoded_stride = 0;
      LONG stride = 0;
      if (SUCCEEDED(actual->GetUINT32(MF_MT_DEFAULT_STRIDE, &encoded_stride))) {
        static_assert(sizeof(stride) == sizeof(encoded_stride));
        std::memcpy(&stride, &encoded_stride, sizeof(stride));
      } else check(MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.Data1, width, &stride),
                   "摄像头行跨度不可用");
      const auto pitch = static_cast<std::size_t>(stride < 0 ? -static_cast<int64_t>(stride) : stride);
      require(pitch >= static_cast<std::size_t>(width) * 4 && pitch <= 16 * 1024 * 1024 &&
                  pitch * height <= 64 * 1024 * 1024,
              CITIZENSDK_ERROR_INVALID_ARGUMENT, "摄像头帧跨度超过上限");
      while (!stopping.load()) {
        {
          std::lock_guard<std::mutex> guard(samples->lock); samples->sample.Reset(); samples->sample_ready = false;
          if (FAILED(samples->error) || samples->ended)
            throw HostError(CITIZENSDK_ERROR_UNAVAILABLE, "摄像头断开或读取失败");
        }
        check(reader->ReadSample(static_cast<DWORD>(MF_SOURCE_READER_FIRST_VIDEO_STREAM), 0, nullptr, nullptr, nullptr, nullptr),
              "摄像头采集请求失败");
        ComPtr<IMFSample> sample;
        {
          std::unique_lock<std::mutex> guard(samples->lock);
          if (!samples->changed.wait_for(guard, std::chrono::seconds(10), [&] {
            return stopping.load() || samples->sample_ready || FAILED(samples->error) || samples->ended;
          })) throw HostError(CITIZENSDK_ERROR_TIMEOUT, "摄像头未返回帧");
          if (stopping.load()) break;
          if (FAILED(samples->error) || samples->ended)
            throw HostError(CITIZENSDK_ERROR_UNAVAILABLE, "摄像头断开或采集失败");
          sample = std::move(samples->sample);
        }
        if (!sample) continue;
        ComPtr<IMFMediaBuffer> buffer;
        check(sample->ConvertToContiguousBuffer(&buffer), "摄像头帧缓冲读取失败");
        BYTE *data = nullptr; DWORD length = 0;
        check(buffer->Lock(&data, nullptr, &length), "摄像头帧无法映射");
        QrFrame output;
        try {
          require(data != nullptr && length >= pitch * height, CITIZENSDK_ERROR_INTEGRITY,
                  "摄像头像素缓冲被截断");
          output = copy_qr_frame(data, length, width, height, stride, true);
        } catch (...) { buffer->Unlock(); throw; }
        check(buffer->Unlock(), "摄像头帧解除映射失败");
        if (!stopping.load()) frame(std::move(output));
      }
    } catch (const HostError &error) {
      if (!stopping.load()) { try { failure(error.code(), error.what()); } catch (...) {} }
    } catch (...) {
      if (!stopping.load()) { try { failure(CITIZENSDK_ERROR_INTERNAL, "摄像头采集失败"); } catch (...) {} }
    }
    // 停止底层设备在前，释放回调引用在后；上层 stop() 只在此线程退出后完成。 / Stop the underlying device before and release the callback reference after; the upper stop() is only completed after exiting this thread.
    { std::lock_guard<std::mutex> guard(control_lock); control_source.Reset(); }
    if (reader) reader->Flush(static_cast<DWORD>(MF_SOURCE_READER_ALL_STREAMS));
    if (source) source->Shutdown();
    reader.Reset(); source.Reset(); callback.Reset();
    { std::lock_guard<std::mutex> guard(samples->lock); samples->sample.Reset(); }
    if (devices != nullptr) {
      for (UINT32 index = 0; index < count; ++index) devices[index]->Release();
      CoTaskMemFree(devices);
    }
    if (media_started) MFShutdown();
    if (com_started) CoUninitialize();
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
  impl_->samples = std::make_shared<Samples>(); // 新一次采集不接收上一代迟到的MF回调。 / The new collection will not receive the late MF callback of the previous generation.
  impl_->worker = std::thread([this] { impl_->run(); });
}

citizensdk_error_code_t QrCamera::set_torch(bool enabled) noexcept {
#if defined(__IMFExtendedCameraController_INTERFACE_DEFINED__) && defined(__IMFExtendedCameraControl_INTERFACE_DEFINED__)
  const auto initialized = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
  if (FAILED(initialized)) return CITIZENSDK_ERROR_UNAVAILABLE;
  struct ComScope { ~ComScope() { CoUninitialize(); } } com_scope;
  try {
    std::lock_guard<std::mutex> guard(impl_->control_lock);
    if (impl_->stopping.load() || !impl_->control_source) return CITIZENSDK_ERROR_NOT_READY;
    ComPtr<IMFGetService> service;
    ComPtr<IMFExtendedCameraController> controller;
    auto status = impl_->control_source.As(&service);
    if (FAILED(status)) return CITIZENSDK_ERROR_UNSUPPORTED;
    status = service->GetService(GUID_NULL, IID_PPV_ARGS(&controller));
    if (FAILED(status)) return status == E_ACCESSDENIED
        ? CITIZENSDK_ERROR_PERMISSION_DENIED : CITIZENSDK_ERROR_UNSUPPORTED;
    ComPtr<IMFExtendedCameraControl> control;
    status = controller->GetExtendedCameraControl(static_cast<DWORD>(MF_CAPTURE_ENGINE_MEDIASOURCE),
        KSPROPERTY_CAMERACONTROL_EXTENDED_TORCHMODE, &control);
    if (FAILED(status)) return CITIZENSDK_ERROR_UNSUPPORTED;
    const auto flags = enabled ? KSCAMERA_EXTENDEDPROP_VIDEOTORCH_ON : KSCAMERA_EXTENDEDPROP_VIDEOTORCH_OFF;
    if (enabled && (control->GetCapabilities() & flags) == 0) return CITIZENSDK_ERROR_UNSUPPORTED;
    status = control->SetFlags(flags);
    if (SUCCEEDED(status)) status = control->CommitSettings();
    if (FAILED(status)) return status == E_ACCESSDENIED
        ? CITIZENSDK_ERROR_PERMISSION_DENIED : CITIZENSDK_ERROR_UNAVAILABLE;
    ComPtr<IMFExtendedCameraControl> current;
    status = controller->GetExtendedCameraControl(static_cast<DWORD>(MF_CAPTURE_ENGINE_MEDIASOURCE),
        KSPROPERTY_CAMERACONTROL_EXTENDED_TORCHMODE, &current);
    if (FAILED(status)) return CITIZENSDK_ERROR_UNAVAILABLE;
    return current->GetFlags() == flags ? CITIZENSDK_OK : CITIZENSDK_ERROR_INTEGRITY;
  } catch (...) { return CITIZENSDK_ERROR_INTERNAL; }
#else
  (void)enabled; return CITIZENSDK_ERROR_UNSUPPORTED;
#endif
}

void QrCamera::stop() noexcept {
  impl_->stopping.store(true); impl_->samples->changed.notify_all();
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
    auto frame = std::move(state.first_frame); state.first_frame.reset();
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
  const auto apartment = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
  require(SUCCEEDED(apartment) || apartment == RPC_E_CHANGED_MODE, CITIZENSDK_ERROR_UNAVAILABLE, "图像COM环境不可用");
  struct Apartment { bool owned; ~Apartment() { if (owned) CoUninitialize(); } } lease{SUCCEEDED(apartment)};
  const auto check_image = [](HRESULT code) {
    require(SUCCEEDED(code), code == WINCODEC_ERR_COMPONENTNOTFOUND || code == WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT
        ? CITIZENSDK_ERROR_UNSUPPORTED : CITIZENSDK_ERROR_DECODE, "系统图片解码失败");
  };
  // 输入副本比所有WIC对象更早声明，保证其最后销毁，禁止流引用先悬空。 / The input copy is declared earlier than all WIC objects to ensure its final destruction, and it is forbidden to suspend the stream reference first.
  std::vector<uint8_t> input(encoded.data, encoded.data + static_cast<std::size_t>(encoded.len));
  Microsoft::WRL::ComPtr<IWICImagingFactory> factory;
  check_image(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&factory)));
  Microsoft::WRL::ComPtr<IWICStream> stream;
  check_image(factory->CreateStream(&stream));
  check_image(stream->InitializeFromMemory(input.data(), static_cast<DWORD>(input.size())));
  Microsoft::WRL::ComPtr<IWICBitmapDecoder> decoder;
  check_image(factory->CreateDecoderFromStream(stream.Get(), nullptr, WICDecodeMetadataCacheOnDemand, &decoder));
  Microsoft::WRL::ComPtr<IWICBitmapFrameDecode> source;
  check_image(decoder->GetFrame(0, &source));
  UINT width = 0, height = 0;
  check_image(source->GetSize(&width, &height));
  require(width > 0 && width <= 4096 && height > 0 && height <= 4096,
      CITIZENSDK_ERROR_INVALID_ARGUMENT, "图片尺寸超过上限");
  Microsoft::WRL::ComPtr<IWICFormatConverter> converter;
  check_image(factory->CreateFormatConverter(&converter));
  check_image(converter->Initialize(source.Get(), GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone,
                                   nullptr, 0.0, WICBitmapPaletteTypeCustom));
  const auto length = static_cast<std::size_t>(width) * height * 4;
  std::vector<uint8_t> rgba(length);
  check_image(converter->CopyPixels(nullptr, width * 4, static_cast<UINT>(length), rgba.data()));
  return copy_qr_frame(rgba.data(), rgba.size(), width, height, static_cast<int64_t>(width) * 4, false);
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
}  // namespace citizen_sdk::windows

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
#include <windows.h>

namespace citizen_sdk::windows {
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
  // 回调登记调用本身可能正在等待当前回调线程，而完成 provider 还可能需要 Win32 调用。 / itself be waiting for this callback thread, and Win32 calls may be needed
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
              bytes.size() <=
                  static_cast<std::size_t>(std::numeric_limits<int>::max()) &&
              MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
                                  reinterpret_cast<const char *>(bytes.data()),
                                  static_cast<int>(bytes.size()), nullptr,
                                  0) > 0,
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
} // namespace citizen_sdk::windows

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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  return expose(host->create_sdk(out_sdk));
}

citizensdk_error_code_t
citizensdk_host_sdk(citizensdk_host_handle_t host_handle,
                    citizensdk_handle_t *out_sdk) {
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
    citizensdk_host_handle_t host_handle, void *hwnd) {
  using namespace citizen_sdk::windows;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  return expose(host->set_parent_window(hwnd));
}

citizensdk_error_code_t citizensdk_host_vault_availability(
    citizensdk_host_handle_t host_handle,
    citizensdk_host_vault_availability_t *out_availability) {
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
  using namespace citizen_sdk::windows;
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
#include <cstdio>
#include <cstring>
#include <exception>
#include <iterator>
#include <limits>
#include <thread>
#include <utility>

namespace citizen_sdk::windows {
namespace {

void test_create_diagnostic(const char *stage,
                            citizensdk_error_code_t code) noexcept {
#if defined(CITIZENSDK_HOST_TEST_DIAGNOSTICS)
  // 测试只报告固定阶段与公开错误码，不打印资产、路径或Core返回正文。 / Tests report only fixed stages and public error codes; do not print assets, paths, or Core response bodies.
  std::fprintf(stderr, "CitizenSDK Windows Host create stage=%s code=%u\n",
               stage, static_cast<unsigned>(code));
#else
  (void)stage;
  (void)code;
#endif
}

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
           std::string application_id, void *hwnd,
           uint32_t modules)
    : ui_thread_(std::this_thread::get_id()),
      parent_window_(
          hwnd, ui_thread_,
          (modules & (CITIZENSDK_MODULE_WALLET | CITIZENSDK_MODULE_SIGNING |
                      CITIZENSDK_MODULE_QR)) != 0),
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
      vault_=std::make_unique<SecretVault>(*metadata_,parent_window_,key_namespace_);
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
                   ::citizen_sdk::windows::vault_availability,
                   ::citizen_sdk::windows::vault_ensure,
                   ::citizen_sdk::windows::vault_has,
                   ::citizen_sdk::windows::vault_wrap,
                   ::citizen_sdk::windows::vault_unwrap,
                   ::citizen_sdk::windows::vault_retire,
                   ::citizen_sdk::windows::vault_authorize_add_accounts,
                   wallet_key_presence};
}

citizensdk_error_code_t Host::create_sdk(citizensdk_handle_t *out_sdk) {
  if (out_sdk == nullptr)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  *out_sdk = 0;
  const char *stage = "assets";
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
      test_create_diagnostic(stage, code);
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
      test_create_diagnostic(stage, CITIZENSDK_ERROR_INTEGRITY);
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      create_in_progress_ = false;
      return CITIZENSDK_ERROR_INTEGRITY;
    }
    {
      std::lock_guard<std::recursive_mutex> guard(call_lock_);
      sdk_ = created;
    }
    stage = "provider-setup";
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
      test_create_diagnostic(stage, code);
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
    const auto code = map_exception();
    test_create_diagnostic(stage, code);
    return code;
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
WindowLease Host::acquire_parent_window() const noexcept {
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

    // Core 已释放后仍必须等 Win32 所在线程确认 HWND 退休；BUSY 保留整个 / After Core is released, it still has to wait for the thread where Win32 is located to confirm HWND retirement; BUSY keeps the whole
    // Host/store/vault 所有权供 supervisor 重试，禁止跨线程 DestroyWindow。 / Host/store/vault ownership is for supervisor to retry, and cross-thread DestroyWindow is prohibited.
    const auto window_code = parent_window_.retire();
    if (window_code != CITIZENSDK_OK)
      return cancel_close(window_code);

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

} // namespace citizen_sdk::windows



namespace citizen_sdk::windows {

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

} // namespace citizen_sdk::windows
#endif
