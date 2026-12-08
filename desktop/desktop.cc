#if !defined(CITIZENSDK_DESKTOP_REQUESTS_ONLY)
#include "desktop.h"

#include "../core/store.h"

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
#if defined(_WIN32)
#include <windows.h>
#else
#include <openssl/crypto.h>
#endif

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
#if defined(_WIN32)
    SecureZeroMemory(memory, size);
#else
    OPENSSL_cleanse(memory, size);
#endif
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

#else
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
#if defined(_WIN32)
#include <windows.h>
#define CITIZENSDK_DESKTOP_PLATFORM windows
#else
#include <glib.h>
#define CITIZENSDK_DESKTOP_PLATFORM linux
#endif

namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM {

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

citizensdk_error_code_t Host::cancel_credential(uint64_t host_operation_id) {
  return service_call([&] {
    return vault_ ? vault_->cancel_credential(host_operation_id)
                  : CITIZENSDK_ERROR_UNSUPPORTED;
  });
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
  // 回调登记调用本身可能正在等待当前回调线程，而完成 provider 还可能需要平台调用。 / itself be waiting for this callback thread, and platform calls may be needed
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
#if defined(_WIN32)
              bytes.size() <=
                  static_cast<std::size_t>(std::numeric_limits<int>::max()) &&
              MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
                                  reinterpret_cast<const char *>(bytes.data()),
                                  static_cast<int>(bytes.size()), nullptr,
                                  0) > 0,
#else
              g_utf8_validate(reinterpret_cast<const gchar *>(bytes.data()),
                              static_cast<gssize>(bytes.size()), nullptr),
#endif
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
} // namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM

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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  return expose(host->create_sdk(out_sdk));
}

citizensdk_error_code_t
citizensdk_host_sdk(citizensdk_host_handle_t host_handle,
                    citizensdk_handle_t *out_sdk) {
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
  auto host = acquire_host(host_handle);
  if (!host)
    return expose(CITIZENSDK_ERROR_INVALID_HANDLE);
  return expose(host->set_parent_window(parent));
}

citizensdk_error_code_t citizensdk_host_vault_availability(
    citizensdk_host_handle_t host_handle,
    citizensdk_host_vault_availability_t *out_availability) {
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
  using namespace citizen_sdk::CITIZENSDK_DESKTOP_PLATFORM;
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
#undef CITIZENSDK_DESKTOP_PLATFORM
#endif
