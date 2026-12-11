#include "../core/abi.h"
#include "../core/store.h"
// 声明Android JNI宿主资源、数据库上下文和Core回调桥接。 / Declare Android JNI host resources, database context and Core callback bridge.

#ifndef ANDROID_HOST_HPP
#define ANDROID_HOST_HPP

// 管理 Android JNI 宿主与 Core 实例的生命周期、准备资源和异步回调登记。 / Manage the lifecycle, prepare resources and asynchronous callback registration of Android JNI host and Core instances.
#include <jni.h>

#include <atomic>
#include <cstdint>
#include <mutex>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace citizen::sdk::jni {

// JNI仅借用同一Host资源；不登记第二套句柄或状态。 / JNI only borrows the same Host resource; does not register the second set of handles or status.
struct DatabaseContext {
  JavaVM *vm;
  jobject host;
  bool secure;
};
jboolean store_generation(JNIEnv *, jclass, jobject, jint, jint, jbyteArray,
                          jbyteArray);
jbyteArray store_generations(JNIEnv *, jclass, jobject);
class Host final {
public:
  Host(JavaVM *vm, JNIEnv *env, jobject host_services);
  ~Host();
  Host(const Host &) = delete;
  Host &operator=(const Host &) = delete;

  bool create(JNIEnv *env, const std::vector<uint8_t> &country,
              const std::vector<uint8_t> &network,
              const std::vector<uint8_t> &scope, uint32_t modules);
  bool bind(JNIEnv *env, jobject native_owner);
  bool destroy(JNIEnv *env);

  citizensdk_handle_t handle() const { return handle_; }
  jobject host_services() const { return host_services_; }
  JavaVM *vm() const { return vm_; }

  void remember_prepared(uint64_t token,
                         citizensdk_prepared_wallet_handle_t handle);
  bool prepared(uint64_t token, citizensdk_prepared_wallet_handle_t *out) const;
  bool forget_prepared(uint64_t token,
                       citizensdk_prepared_wallet_handle_t *out);

  void remember_vault_status(uint64_t operation_id, void *sdk_context,
                             citizensdk_host_status_completion_v1_t completion);
  bool reject_vault_status(uint64_t operation_id);
  void complete_vault_status(uint64_t operation_id, int32_t error_code);

  int32_t release_completion(uint64_t result, bool keep);
  void dispatch_event(const citizensdk_event_t &event);
  bool has_qr_review(uint64_t result) const;
  int32_t inspect_wallets(citizensdk_request_id_t *out);
  bool has_wallet_inspection(uint64_t result) const;
  int32_t release_wallet_inspection(uint64_t result);
  void release_qr_review(uint64_t result);

private:
  struct PendingVaultStatus {
    void *sdk_context;
    citizensdk_host_status_completion_v1_t completion;
  };

  JavaVM *vm_;
  jobject host_services_;
  jobject native_owner_ = nullptr;
  citizensdk_handle_t handle_ = 0;
  bool callback_bound_ = false;
  bool capability_subscribed_ = false;
  citizensdk_store_v1_t database_{};
  DatabaseContext public_context_{};
  DatabaseContext secure_context_{};
  citizensdk_store_v1_t secure_database_{};
  citizensdk_host_secret_vault_v1_t vault_{};

  mutable std::mutex prepared_mutex_;
  std::unordered_map<uint64_t, citizensdk_prepared_wallet_handle_t> prepared_;
  std::mutex vault_status_mutex_;
  std::unordered_map<uint64_t, PendingVaultStatus> vault_status_operations_;
  mutable std::mutex qr_mutex_;
  std::unordered_set<uint64_t> qr_reviews_;
  mutable std::mutex inspection_mutex_;
  std::unordered_set<uint64_t> inspection_requests_;
  std::unordered_set<uint64_t> wallet_inspections_;
};

} // namespace citizen::sdk::jni

#endif // ANDROID_HOST_HPP
// 声明JNI实现共用的宿主桥接及参数转换辅助接口。 / It is declared that JNI implements the shared host bridging and parameter conversion auxiliary interface.

#ifndef JNI_HPP
#define JNI_HPP

#include <jni.h>

#include <cstdint>
#include <string>
#include <vector>

namespace citizen::sdk::jni {

void throw_sdk(JNIEnv *env, citizensdk_error_code_t code,
               const char *fallback_message);
bool take_bytes(JNIEnv *env, jbyteArray source, std::vector<uint8_t> *out);
bool take_ints(JNIEnv *env, jintArray source, std::vector<uint32_t> *out);
jbyteArray to_byte_array(JNIEnv *env, const std::vector<uint8_t> &bytes);

class Host;
jobject read_result(JNIEnv *, Host *, uint64_t);
jobject read_capabilities(JNIEnv *, uint64_t);

} // namespace citizen::sdk::jni

#endif // JNI_HPP

// 将Core宿主回调接入JVM数据库和金库，管理线程附着及请求资源。 / Connect Core host callbacks to the JVM database and vault, managing thread attachment and request resources.

#include <cstring>
#include <limits>
#include <utility>

namespace citizen::sdk::jni {
namespace {

constexpr int32_t kOk = CITIZENSDK_OK;
constexpr int32_t kInternal = CITIZENSDK_ERROR_INTERNAL;

struct ScopedEnv {
  JavaVM *vm;
  JNIEnv *env = nullptr;
  bool attached = false;

  explicit ScopedEnv(JavaVM *value) : vm(value) {
    const jint state =
        vm->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6);
    if (state == JNI_EDETACHED &&
        vm->AttachCurrentThread(&env, nullptr) == JNI_OK) {
      attached = true;
    }
  }
  ~ScopedEnv() {
    if (attached)
      vm->DetachCurrentThread();
  }
};

citizensdk_bytes_view_t view(const std::vector<uint8_t> &bytes) {
  return {bytes.empty() ? nullptr : bytes.data(),
          static_cast<uint64_t>(bytes.size())};
}

jbyteArray java_bytes(JNIEnv *env, const uint8_t *data, size_t length) {
  if (length > static_cast<size_t>(std::numeric_limits<jsize>::max()))
    return nullptr;
  jbyteArray result = env->NewByteArray(static_cast<jsize>(length));
  if (result != nullptr && length != 0) {
    env->SetByteArrayRegion(result, 0, static_cast<jsize>(length),
                            reinterpret_cast<const jbyte *>(data));
  }
  return result;
}

jbyteArray java_id(JNIEnv *env, const citizensdk_host_id128_t &id) {
  return java_bytes(env, id.bytes, sizeof(id.bytes));
}

int32_t exception_code(JNIEnv *env) {
  if (!env->ExceptionCheck())
    return kInternal;
  jthrowable failure = env->ExceptionOccurred();
  env->ExceptionClear();
  int32_t code = kInternal;
  jclass sqlite_error =
      env->FindClass("android/database/sqlite/SQLiteException");
  if (sqlite_error && env->IsInstanceOf(failure, sqlite_error)) {
    env->DeleteLocalRef(sqlite_error);
    env->DeleteLocalRef(failure);
    return CITIZENSDK_ERROR_STORAGE;
  }
  if (sqlite_error)
    env->DeleteLocalRef(sqlite_error);
  if (env->ExceptionCheck())
    env->ExceptionClear();
  // 密文Core投影抛公开SDK异常，设备金库抛VaultFailure；共享错误提取，绝不把异常映射成OK。 / The ciphertext Core wrapper throws public SDK exceptions, while the device vault throws VaultFailure; share error extraction and never map an exception to OK.
  const char *classes[] = {
      "org/citizen/sdk/Vault$VaultFailure",
      "org/citizen/sdk/CitizenSdkException"};
  for (const char *name : classes) {
    jclass type = env->FindClass(name);
    const bool match =
        !env->ExceptionCheck() && type && env->IsInstanceOf(failure, type);
    if (match) {
      jmethodID getter = env->GetMethodID(
          type, "getCode", "()Lorg/citizen/sdk/CitizenSdkErrorCode;");
      jobject value = getter ? env->CallObjectMethod(failure, getter) : nullptr;
      if (!env->ExceptionCheck() && value) {
        jclass value_type = env->GetObjectClass(value);
        jmethodID number = value_type
                               ? env->GetMethodID(value_type, "getValue", "()I")
                               : nullptr;
        if (number)
          code = env->CallIntMethod(value, number);
        if (value_type)
          env->DeleteLocalRef(value_type);
        env->DeleteLocalRef(value);
      }
    }
    if (env->ExceptionCheck()) {
      env->ExceptionClear();
      code = kInternal;
    }
    if (type)
      env->DeleteLocalRef(type);
    if (match)
      break;
  }
  if (failure)
    env->DeleteLocalRef(failure);
  return code >= 1 && code <= CITIZENSDK_ERROR_CANCELLED ? code : kInternal;
}

void complete_status(uint64_t operation_id, void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion,
                     int32_t code) {
  if (completion == nullptr)
    return;
  citizensdk_host_status_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = code;
  completion(sdk_context, &result);
}

void complete_bool(uint64_t operation_id, void *sdk_context,
                   citizensdk_host_bool_completion_v1_t completion,
                   int32_t code, bool value) {
  if (completion == nullptr)
    return;
  citizensdk_host_bool_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = code;
  result.value = code == kOk && value ? 1 : 0;
  completion(sdk_context, &result);
}

int32_t vault_availability(
    void *context, uint64_t operation_id, void *sdk_context,
    citizensdk_host_vault_availability_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, "vaultAvailability", "()I");
  jint availability = id == nullptr
                          ? CITIZENSDK_HOST_VAULT_UNAVAILABLE
                          : env->CallIntMethod(bridge->host_services(), id);
  env->DeleteLocalRef(type);
  if (env->ExceptionCheck())
    return exception_code(env);
  citizensdk_host_vault_availability_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = kOk;
  result.availability = static_cast<uint32_t>(availability);
  completion(sdk_context, &result);
  return kOk;
}

int32_t vault_status_call(Host *bridge, const char *method,
                          uint64_t operation_id,
                          citizensdk_host_wallet_key_ref_v1_t wallet,
                          citizensdk_host_id128_t operation, void *sdk_context,
                          citizensdk_host_status_completion_v1_t completion) {
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, method, "(I[B[B)I");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray operation_id_bytes = java_id(env, operation);
  jint code =
      id == nullptr || generation == nullptr || operation_id_bytes == nullptr
          ? kInternal
          : env->CallIntMethod(bridge->host_services(), id,
                               static_cast<jint>(wallet.wallet_index),
                               generation, operation_id_bytes);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (operation_id_bytes != nullptr)
    env->DeleteLocalRef(operation_id_bytes);
  if (env->ExceptionCheck())
    return exception_code(env);
  complete_status(operation_id, sdk_context, completion, code);
  return kOk;
}

int32_t vault_ensure(void *context, uint64_t operation_id,
                     citizensdk_host_wallet_key_ref_v1_t wallet,
                     citizensdk_host_id128_t provisioning, void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion) {
  return vault_status_call(static_cast<Host *>(context),
                           "ensureWalletKek", operation_id, wallet,
                           provisioning, sdk_context, completion);
}

int32_t vault_has(void *context, uint64_t operation_id,
                  citizensdk_host_wallet_key_ref_v1_t wallet, void *sdk_context,
                  citizensdk_host_bool_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, "hasWalletKek", "(I[B)Z");
  jbyteArray generation = java_id(env, wallet.generation);
  jboolean value =
      id == nullptr || generation == nullptr
          ? JNI_FALSE
          : env->CallBooleanMethod(bridge->host_services(), id,
                                   static_cast<jint>(wallet.wallet_index),
                                   generation);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (env->ExceptionCheck())
    return exception_code(env);
  complete_bool(operation_id, sdk_context, completion, kOk, value == JNI_TRUE);
  return kOk;
}

int32_t wallet_key_presence(void *context, uint64_t operation_id,
                            uint32_t wallet_index, void *sdk_context,
                            citizensdk_host_bool_completion_v1_t completion) {
  if (!context || !completion)
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  auto *bridge = static_cast<Host *>(context);
  ScopedEnv scoped(bridge->vm());
  if (!scoped.env)
    return kInternal;
  auto *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  if (!type)
    return exception_code(env);
  jmethodID method = env->GetMethodID(type, "hasAnyWalletKey", "(I)Z");
  if (!method) {
    env->DeleteLocalRef(type);
    return exception_code(env);
  }
  const auto present = env->CallBooleanMethod(bridge->host_services(), method,
                                              static_cast<jint>(wallet_index));
  env->DeleteLocalRef(type);
  if (env->ExceptionCheck())
    return exception_code(env);
  complete_bool(operation_id, sdk_context, completion, kOk,
                present == JNI_TRUE);
  return kOk;
}

int32_t vault_wrap(void *context, uint64_t operation_id,
                   citizensdk_host_wallet_key_ref_v1_t wallet,
                   citizensdk_host_id128_t provisioning,
                   citizensdk_bytes_view_t plaintext_dek, void *sdk_context,
                   citizensdk_host_bytes_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  if (plaintext_dek.data == nullptr ||
      plaintext_dek.len != CITIZENSDK_HOST_DEK_BYTES) {
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr)
    return kInternal;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id =
      env->GetMethodID(type, "wrapDek", "(I[B[BLjava/nio/ByteBuffer;)[B");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray operation = java_id(env, provisioning);
  jobject direct =
      env->NewDirectByteBuffer(const_cast<uint8_t *>(plaintext_dek.data),
                               static_cast<jlong>(plaintext_dek.len));
  jbyteArray wrapped = id == nullptr || generation == nullptr ||
                               operation == nullptr || direct == nullptr
                           ? nullptr
                           : static_cast<jbyteArray>(env->CallObjectMethod(
                                 bridge->host_services(), id,
                                 static_cast<jint>(wallet.wallet_index),
                                 generation, operation, direct));
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (operation != nullptr)
    env->DeleteLocalRef(operation);
  if (direct != nullptr)
    env->DeleteLocalRef(direct);
  if (env->ExceptionCheck() || wrapped == nullptr) {
    if (wrapped != nullptr)
      env->DeleteLocalRef(wrapped);
    return exception_code(env);
  }
  jbyte *raw = env->GetByteArrayElements(wrapped, nullptr);
  if (raw == nullptr) {
    env->DeleteLocalRef(wrapped);
    return kInternal;
  }
  citizensdk_host_bytes_result_v1_t result{};
  result.struct_size = sizeof(result);
  result.abi_version = CITIZENSDK_ABI_VERSION;
  result.host_operation_id = operation_id;
  result.error_code = kOk;
  result.kind = CITIZENSDK_HOST_BYTES_WRAPPED_DEK;
  result.bytes = {reinterpret_cast<const uint8_t *>(raw),
                  static_cast<uint64_t>(env->GetArrayLength(wrapped))};
  completion(sdk_context, &result);
  env->ReleaseByteArrayElements(wrapped, raw, JNI_ABORT);
  env->DeleteLocalRef(wrapped);
  return kOk;
}

int32_t vault_unwrap(void *context, uint64_t operation_id,
                     citizensdk_host_wallet_key_ref_v1_t wallet,
                     citizensdk_bytes_view_t wrapped_dek,
                     citizensdk_mutable_bytes_view_t plaintext_dek_out,
                     void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  if (wrapped_dek.data == nullptr || wrapped_dek.len == 0 ||
      plaintext_dek_out.data == nullptr ||
      plaintext_dek_out.len != CITIZENSDK_HOST_DEK_BYTES) {
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  bridge->remember_vault_status(operation_id, sdk_context, completion);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr) {
    bridge->reject_vault_status(operation_id);
    return kInternal;
  }
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id =
      env->GetMethodID(type, "unwrapDek", "(JJI[B[BLjava/nio/ByteBuffer;)I");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray wrapped =
      java_bytes(env, wrapped_dek.data, static_cast<size_t>(wrapped_dek.len));
  jobject direct = env->NewDirectByteBuffer(
      plaintext_dek_out.data, static_cast<jlong>(plaintext_dek_out.len));
  jint code = id == nullptr || generation == nullptr || wrapped == nullptr ||
                      direct == nullptr
                  ? kInternal
                  : env->CallIntMethod(
                        bridge->host_services(), id,
                        static_cast<jlong>(reinterpret_cast<intptr_t>(bridge)),
                        static_cast<jlong>(operation_id),
                        static_cast<jint>(wallet.wallet_index), generation,
                        wrapped, direct);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (wrapped != nullptr)
    env->DeleteLocalRef(wrapped);
  if (direct != nullptr)
    env->DeleteLocalRef(direct);
  if (env->ExceptionCheck())
    code = exception_code(env);
  if (code != kOk)
    bridge->reject_vault_status(operation_id);
  return code;
}

// 独立认证没有秘密缓冲；仍由同一操作注册表保持SDK完成回调的生命周期。 / Independent authentication has no secret buffer; the same operation registry still maintains the SDK to complete the callback lifecycle.
int32_t vault_authorize_add_accounts(
    void *context, uint64_t operation_id,
    citizensdk_host_wallet_key_ref_v1_t wallet,
    citizensdk_host_id128_t provisioning, void *sdk_context,
    citizensdk_host_status_completion_v1_t completion) {
  auto *bridge = static_cast<Host *>(context);
  bridge->remember_vault_status(operation_id, sdk_context, completion);
  ScopedEnv scoped(bridge->vm());
  if (scoped.env == nullptr) {
    bridge->reject_vault_status(operation_id);
    return kInternal;
  }
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(bridge->host_services());
  jmethodID id = env->GetMethodID(type, "authorizeAddAccounts", "(JJI[B[B)I");
  jbyteArray generation = java_id(env, wallet.generation);
  jbyteArray operation = java_id(env, provisioning);
  jint code =
      id == nullptr || generation == nullptr || operation == nullptr
          ? kInternal
          : env->CallIntMethod(
                bridge->host_services(), id,
                static_cast<jlong>(reinterpret_cast<intptr_t>(bridge)),
                static_cast<jlong>(operation_id),
                static_cast<jint>(wallet.wallet_index), generation, operation);
  env->DeleteLocalRef(type);
  if (generation != nullptr)
    env->DeleteLocalRef(generation);
  if (operation != nullptr)
    env->DeleteLocalRef(operation);
  if (env->ExceptionCheck())
    code = exception_code(env);
  if (code != kOk)
    bridge->reject_vault_status(operation_id);
  return code;
}

int32_t vault_retire(void *context, uint64_t operation_id,
                     citizensdk_host_wallet_key_ref_v1_t wallet,
                     citizensdk_host_id128_t cleanup, void *sdk_context,
                     citizensdk_host_status_completion_v1_t completion) {
  return vault_status_call(static_cast<Host *>(context),
                           "retireWalletKek", operation_id, wallet, cleanup,
                           sdk_context, completion);
}

// 外层run保持JVM附着和Kotlin连接锁，所有嵌套SQL在同一Rust请求线程完成。 / The outer run maintains JVM attachment and Kotlin connection lock, and all nested SQL are completed in the same Rust request thread.
struct DatabaseFrame {
  ScopedEnv scoped;
  bool valid;
  explicit DatabaseFrame(DatabaseContext *db)
      : scoped(db->vm),
        valid(scoped.env && scoped.env->PushLocalFrame(128) == JNI_OK) {}
  ~DatabaseFrame() {
    if (valid)
      scoped.env->PopLocalFrame(nullptr);
  }
};
jmethodID database_method(JNIEnv *env, DatabaseContext *db, const char *name,
                          const char *signature) {
  jclass type = env->GetObjectClass(db->host);
  if (!type)
    return nullptr;
  auto id = env->GetMethodID(type, name, signature);
  env->DeleteLocalRef(type);
  return id;
}
jstring database_text(JNIEnv *env, const uint8_t *bytes, uint64_t size) {
  if (size > 33554432 || (size && !bytes))
    return nullptr;
  jclass type = env->FindClass("java/lang/String");
  if (!type)
    return nullptr;
  auto ctor = env->GetMethodID(type, "<init>", "([BLjava/lang/String;)V");
  auto data = java_bytes(env, bytes, static_cast<size_t>(size));
  auto charset = env->NewStringUTF("UTF-8");
  auto value =
      ctor && data && charset
          ? static_cast<jstring>(env->NewObject(type, ctor, data, charset))
          : nullptr;
  if (data)
    env->DeleteLocalRef(data);
  if (charset)
    env->DeleteLocalRef(charset);
  env->DeleteLocalRef(type);
  return value;
}
jobjectArray database_values(JNIEnv *env, const citizensdk_sql_value_t *values,
                             uint64_t count) {
  if (count > 16 || (count && !values))
    return nullptr;
  jclass object = env->FindClass("java/lang/Object"),
         number = env->FindClass("java/lang/Long");
  if (!object || !number)
    return nullptr;
  auto ctor = env->GetMethodID(number, "<init>", "(J)V");
  auto result = env->NewObjectArray(static_cast<jsize>(count), object, nullptr);
  if (!ctor || !result)
    return nullptr;
  for (uint64_t i = 0; i < count; ++i) {
    const auto &cell = values[i];
    if (cell.reserved)
      return nullptr;
    jobject value = nullptr;
    switch (cell.kind) {
    case 0:
      break;
    case 1:
      value = env->NewObject(number, ctor, static_cast<jlong>(cell.integer));
      break;
    case 2:
      value = database_text(env, cell.bytes.data, cell.bytes.len);
      break;
    case 3:
      if (cell.bytes.len > 33554432 || (cell.bytes.len && !cell.bytes.data))
        return nullptr;
      value =
          java_bytes(env, cell.bytes.data, static_cast<size_t>(cell.bytes.len));
      break;
    default:
      return nullptr;
    }
    if ((cell.kind != 0 && !value) || env->ExceptionCheck())
      return nullptr;
    env->SetObjectArrayElement(result, static_cast<jsize>(i), value);
    if (value)
      env->DeleteLocalRef(value);
  }
  return result;
}
int32_t database_status(DatabaseContext *db, JNIEnv *env, const char *name) {
  auto id = database_method(env, db, name, "(Z)I");
  if (!id)
    return exception_code(env);
  const auto code =
      env->CallIntMethod(db->host, id, db->secure ? JNI_TRUE : JNI_FALSE);
  return env->ExceptionCheck() ? exception_code(env) : code;
}
int32_t database_run(void *context, citizensdk_store_job_t job,
                     void *job_context) noexcept {
  try {
    if (!context || !job)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto lock_id = database_method(env, db, "databaseLock", "(Z)I"),
         unlock_id = database_method(env, db, "databaseUnlock", "(Z)I");
    if (!lock_id || !unlock_id || env->ExceptionCheck())
      return exception_code(env);
    auto code = env->CallIntMethod(db->host, lock_id,
                                   db->secure ? JNI_TRUE : JNI_FALSE);
    if (env->ExceptionCheck())
      return exception_code(env);
    if (code != kOk)
      return code;
    code = job(job_context);
    auto unlock = env->CallIntMethod(db->host, unlock_id,
                                     db->secure ? JNI_TRUE : JNI_FALSE);
    if (env->ExceptionCheck())
      unlock = exception_code(env);
    return code == kOk ? unlock : code;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_execute(void *context, citizensdk_bytes_view_t sql,
                         const citizensdk_sql_value_t *values, uint64_t count,
                         uint64_t *changes) noexcept {
  try {
    if (!context || !changes || sql.len > 65536)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto text = database_text(env, sql.data, sql.len);
    auto args = database_values(env, values, count);
    auto id = database_method(env, db, "databaseExecute",
                              "(ZLjava/lang/String;[Ljava/lang/Object;)J");
    if (!text || !args || !id)
      return exception_code(env);
    auto value = env->CallLongMethod(
        db->host, id, db->secure ? JNI_TRUE : JNI_FALSE, text, args);
    if (env->ExceptionCheck())
      return exception_code(env);
    if (value < 0)
      return CITIZENSDK_ERROR_STORAGE;
    *changes = static_cast<uint64_t>(value);
    return kOk;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_query(void *context, citizensdk_bytes_view_t sql,
                       const citizensdk_sql_value_t *values, uint64_t count,
                       uint64_t maximum, uint64_t budget,
                       citizensdk_store_row_t receive,
                       void *row_context) noexcept {
  try {
    if (!context || !receive || sql.len > 65536 || maximum > 65537 ||
        budget > 33554432)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto text = database_text(env, sql.data, sql.len);
    auto args = database_values(env, values, count);
    auto method = database_method(
        env, db, "databaseCursor",
        "(ZLjava/lang/String;[Ljava/lang/Object;)Landroid/database/Cursor;");
    jclass cursor_type = env->FindClass("android/database/Cursor"),
           string_type = env->FindClass("java/lang/String");
    if (!text || !args || !method || !cursor_type || !string_type)
      return exception_code(env);
    // 取得游标前解析所有方法，包括close，任何退出都必须释放游标。 / All methods are resolved before obtaining the cursor, including close, and any exit must release the cursor.
    auto columns_id = env->GetMethodID(cursor_type, "getColumnCount", "()I"),
         next_id = env->GetMethodID(cursor_type, "moveToNext", "()Z"),
         type_id = env->GetMethodID(cursor_type, "getType", "(I)I"),
         integer_id = env->GetMethodID(cursor_type, "getLong", "(I)J"),
         text_id = env->GetMethodID(cursor_type, "getString",
                                    "(I)Ljava/lang/String;"),
         blob_id = env->GetMethodID(cursor_type, "getBlob", "(I)[B"),
         close_id = env->GetMethodID(cursor_type, "close", "()V"),
         bytes_id = env->GetMethodID(string_type, "getBytes",
                                     "(Ljava/lang/String;)[B");
    auto charset = env->NewStringUTF("UTF-8");
    if (!columns_id || !next_id || !type_id || !integer_id || !text_id ||
        !blob_id || !close_id || !bytes_id || !charset || env->ExceptionCheck())
      return exception_code(env);
    auto cursor = env->CallObjectMethod(
        db->host, method, db->secure ? JNI_TRUE : JNI_FALSE, text, args);
    if (env->ExceptionCheck())
      return exception_code(env);
    if (!cursor)
      return kInternal;
    int32_t result = kInternal;
    {
      struct Close {
        JNIEnv *env;
        jobject cursor;
        jmethodID id;
        int32_t &code;
        ~Close() {
          env->CallVoidMethod(cursor, id);
          if (env->ExceptionCheck()) {
            const auto failure = exception_code(env);
            if (code == kOk)
              code = failure;
          }
        }
      } close{env, cursor, close_id, result};
      try {
        result = [&]() -> int32_t {
          const auto n = env->CallIntMethod(cursor, columns_id);
          if (env->ExceptionCheck())
            return exception_code(env);
          if (n < 0 || n > 64)
            return CITIZENSDK_ERROR_STORAGE;
          uint64_t rows = 0;
          while (true) {
            const auto next = env->CallBooleanMethod(cursor, next_id);
            if (env->ExceptionCheck())
              return exception_code(env);
            if (next != JNI_TRUE)
              break;
            if (++rows > maximum)
              return CITIZENSDK_ERROR_STORAGE;
            if (env->PushLocalFrame(128) != JNI_OK)
              return exception_code(env);
            struct Pop {
              JNIEnv *env;
              ~Pop() { env->PopLocalFrame(nullptr); }
            } pop{env};
            uint64_t remaining = budget;
            std::vector<citizensdk_sql_value_t> cells(static_cast<size_t>(n));
            std::vector<std::vector<uint8_t>> bytes(static_cast<size_t>(n));
            for (jint column = 0; column < n; ++column) {
              auto &cell = cells[static_cast<size_t>(column)];
              const auto kind = env->CallIntMethod(cursor, type_id, column);
              if (env->ExceptionCheck())
                return exception_code(env);
              if (kind == 0)
                cell.kind = 0;
              else if (kind == 1) {
                cell.kind = 1;
                cell.integer = env->CallLongMethod(cursor, integer_id, column);
              } else {
                jbyteArray data = nullptr;
                if (kind == 3) {
                  cell.kind = 2;
                  auto value = env->CallObjectMethod(cursor, text_id, column);
                  if (env->ExceptionCheck())
                    return exception_code(env);
                  if (!value)
                    return CITIZENSDK_ERROR_STORAGE;
                  data = static_cast<jbyteArray>(
                      env->CallObjectMethod(value, bytes_id, charset));
                } else if (kind == 4) {
                  cell.kind = 3;
                  data = static_cast<jbyteArray>(
                      env->CallObjectMethod(cursor, blob_id, column));
                } else
                  return CITIZENSDK_ERROR_STORAGE;
                if (env->ExceptionCheck())
                  return exception_code(env);
                if (!data)
                  return CITIZENSDK_ERROR_STORAGE;
                const auto length = env->GetArrayLength(data);
                if (length < 0 || static_cast<uint64_t>(length) > remaining)
                  return CITIZENSDK_ERROR_STORAGE;
                remaining -= static_cast<uint64_t>(length);
                auto &copy = bytes[static_cast<size_t>(column)];
                copy.resize(static_cast<size_t>(length));
                if (length)
                  env->GetByteArrayRegion(
                      data, 0, length, reinterpret_cast<jbyte *>(copy.data()));
                cell.bytes = view(copy);
              }
              if (env->ExceptionCheck())
                return exception_code(env);
            }
            const auto code = receive(row_context, cells.data(), cells.size());
            if (code != kOk)
              return code;
          }
          return kOk;
        }();
      } catch (...) {
        result = kInternal;
      }
    }
    return result;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_begin(void *context) noexcept {
  try {
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    return frame.valid ? database_status(db, frame.scoped.env, "databaseBegin")
                       : kInternal;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_end(void *context, uint8_t commit) noexcept {
  try {
    if (commit > 1)
      return CITIZENSDK_ERROR_INVALID_ARGUMENT;
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    if (!frame.valid)
      return kInternal;
    auto *env = frame.scoped.env;
    auto id = database_method(env, db, "databaseEnd", "(ZZ)I");
    if (!id)
      return exception_code(env);
    const auto result =
        env->CallIntMethod(db->host, id, db->secure ? JNI_TRUE : JNI_FALSE,
                           commit ? JNI_TRUE : JNI_FALSE);
    return env->ExceptionCheck() ? exception_code(env) : result;
  } catch (...) {
    return kInternal;
  }
}
int32_t database_wal(void *context) noexcept {
  try {
    auto *db = static_cast<DatabaseContext *>(context);
    DatabaseFrame frame(db);
    return frame.valid ? database_status(db, frame.scoped.env, "databaseWal")
                       : kInternal;
  } catch (...) {
    return kInternal;
  }
}
citizensdk_store_v1_t database_config(DatabaseContext &db) {
  return {sizeof(citizensdk_store_v1_t),
          CITIZENSDK_ABI_VERSION,
          &db,
          database_run,
          database_execute,
          database_query,
          database_begin,
          database_end,
          database_wal};
}
bool id_bytes(JNIEnv *env, jbyteArray value, void *out, jsize length) {
  if (!value || env->GetArrayLength(value) != length)
    return false;
  env->GetByteArrayRegion(value, 0, length, static_cast<jbyte *>(out));
  return !env->ExceptionCheck();
}

void event_callback(void *context, const citizensdk_event_t *event) {
  if (context != nullptr && event != nullptr) {
    static_cast<Host *>(context)->dispatch_event(*event);
  }
}

} // namespace

jboolean store_generation(JNIEnv *env, jclass, jobject host, jint action,
                          jint index, jbyteArray generation,
                          jbyteArray operation) {
  try {
    DatabaseContext db{};
    env->GetJavaVM(&db.vm);
    db.host = host;
    db.secure = true;
    auto resource = database_config(db);
    citizensdk_host_wallet_key_ref_v1_t key{};
    key.struct_size = sizeof(key);
    key.abi_version = CITIZENSDK_ABI_VERSION;
    key.wallet_index = static_cast<uint32_t>(index);
    citizensdk_host_id128_t op{};
    uint8_t value = 0;
    if (!id_bytes(env, generation, key.generation.bytes, 16) ||
        !id_bytes(env, operation, op.bytes, 16)) {
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "vault identity length differs");
      return JNI_FALSE;
    }
    const auto code = citizensdk_store_generation(
        &resource, static_cast<uint32_t>(action), &key, &op, &value);
    if (code != kOk) {
      throw_sdk(env, code, "Rust vault state failed");
      return JNI_FALSE;
    }
    return value ? JNI_TRUE : JNI_FALSE;
  } catch (...) {
    throw_sdk(env, kInternal, "vault state failed");
    return JNI_FALSE;
  }
}
jbyteArray store_generations(JNIEnv *env, jclass, jobject host) {
  try {
    DatabaseContext db{};
    env->GetJavaVM(&db.vm);
    db.host = host;
    db.secure = true;
    auto resource = database_config(db);
    std::vector<citizensdk_host_wallet_key_ref_v1_t> keys(65536);
    uint64_t count = 0;
    const auto code = citizensdk_store_generations(&resource, keys.data(),
                                                   keys.size(), &count);
    if (code != kOk) {
      throw_sdk(env, code, "Rust vault enumeration failed");
      return nullptr;
    }
    if (count > keys.size()) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "vault count differs");
      return nullptr;
    }
    std::vector<uint8_t> bytes;
    bytes.reserve(static_cast<size_t>(count) * 20);
    for (size_t i = 0; i < static_cast<size_t>(count); ++i) {
      auto index = keys[i].wallet_index;
      for (unsigned shift = 0; shift < 32; shift += 8)
        bytes.push_back(static_cast<uint8_t>(index >> shift));
      bytes.insert(bytes.end(), std::begin(keys[i].generation.bytes),
                   std::end(keys[i].generation.bytes));
    }
    return java_bytes(env, bytes.data(), bytes.size());
  } catch (...) {
    throw_sdk(env, kInternal, "vault enumeration failed");
    return nullptr;
  }
}

Host::Host(JavaVM *vm, JNIEnv *env,
                                           jobject host_services)
    : vm_(vm), host_services_(env->NewGlobalRef(host_services)) {
  public_context_ = {vm_, host_services_, false};
  secure_context_ = {vm_, host_services_, true};
  database_ = database_config(public_context_);
  secure_database_ = database_config(secure_context_);

  vault_.struct_size = sizeof(vault_);
  vault_.abi_version = CITIZENSDK_ABI_VERSION;
  vault_.context = this;
  vault_.availability = vault_availability;
  vault_.ensure_wallet_kek = vault_ensure;
  vault_.has_wallet_kek = vault_has;
  vault_.wrap_dek = vault_wrap;
  vault_.unwrap_dek = vault_unwrap;
  vault_.retire_wallet_kek = vault_retire;
  vault_.authorize_add_accounts = vault_authorize_add_accounts;
  vault_.has_any_wallet_key = wallet_key_presence;
}

Host::~Host() {
  ScopedEnv scoped(vm_);
  if (scoped.env != nullptr) {
    if (native_owner_ != nullptr)
      scoped.env->DeleteGlobalRef(native_owner_);
    if (host_services_ != nullptr)
      scoped.env->DeleteGlobalRef(host_services_);
  }
}

bool Host::create(JNIEnv *env,
                                  const std::vector<uint8_t> &country,
                                  const std::vector<uint8_t> &network,
                                  const std::vector<uint8_t> &scope,
                                  uint32_t modules) {
  citizensdk_create_options_t options{};
  options.struct_size = sizeof(options);
  options.abi_version = CITIZENSDK_ABI_VERSION;
  options.country_code = view(country);
  options.network_config = view(network);
  static constexpr uint8_t kName[] = "CitizenSDK";
  static constexpr uint8_t kVersion[] = "1.0.0";
  options.system_name = {kName, sizeof(kName) - 1};
  options.system_version = {kVersion, sizeof(kVersion) - 1};
  // 只投影所选资源组；模块依赖和编译能力统一由 Rust 校验。 / Only the selected resource group is projected; module dependency and compilation ability are verified by Rust.
  const bool secrets =
      (modules & (CITIZENSDK_MODULE_WALLET | CITIZENSDK_MODULE_SIGNING)) != 0;
  const bool public_database =
      (modules & (CITIZENSDK_MODULE_CHAIN | CITIZENSDK_MODULE_HISTORY)) != 0;
  const citizensdk_stores_v1_t stores{
      sizeof(citizensdk_stores_v1_t), CITIZENSDK_ABI_VERSION,
      public_database ? &database_ : nullptr,
      secrets ? &secure_database_ : nullptr, secrets ? &vault_ : nullptr, view(scope)};
  int32_t code = citizensdk_create(&options, modules, &stores, &handle_);
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK Core creation failed");
    return false;
  }
  return true;
}

bool Host::bind(JNIEnv *env, jobject native_owner) {
  if (native_owner_ != nullptr) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_STATE,
              "CitizenSDK native callback is already bound");
    return false;
  }
  native_owner_ = env->NewGlobalRef(native_owner);
  if (native_owner_ == nullptr)
    return false;
  int32_t code = citizensdk_set_event_callback(handle_, event_callback, this);
  callback_bound_ = code == kOk;
  if (code == kOk) {
    code = citizensdk_subscribe_capability_changes(handle_);
    capability_subscribed_ = code == kOk;
  }
  if (code != kOk) {
    if (callback_bound_ &&
        citizensdk_set_event_callback(handle_, nullptr, nullptr) == kOk) {
      callback_bound_ = false;
    }
    if (!callback_bound_) {
      env->DeleteGlobalRef(native_owner_);
      native_owner_ = nullptr;
    }
    throw_sdk(env, code, "CitizenSDK callback binding failed");
    return false;
  }
  return true;
}

bool Host::destroy(JNIEnv *env) {
  {
    std::lock_guard<std::mutex> lock(inspection_mutex_);
    if (!inspection_requests_.empty()) {
      throw_sdk(env, CITIZENSDK_ERROR_BUSY, "钱包检查请求尚未排空");
      return false;
    }
    // SDK关闭也回收未被上层领取的检查结果，避免丢失页面引用后永久BUSY。 / SDK shutdown also recovers the inspection results that have not been received by the upper layer to avoid permanent BUSY after losing the page reference.
    for (auto it = wallet_inspections_.begin();
         it != wallet_inspections_.end();) {
      const auto code = citizensdk_result_release(*it);
      if (code != kOk) {
        throw_sdk(env, code, "钱包检查资源释放失败");
        return false;
      }
      it = wallet_inspections_.erase(it);
    }
  }
  {
    std::lock_guard<std::mutex> lock(qr_mutex_);
    if (!qr_reviews_.empty()) {
      throw_sdk(env, CITIZENSDK_ERROR_BUSY,
                "CitizenSDK QR review is still owned by its window");
      return false;
    }
  }
  {
    std::lock_guard<std::mutex> lock(vault_status_mutex_);
    if (!vault_status_operations_.empty()) {
      throw_sdk(env, CITIZENSDK_ERROR_BUSY,
                "CitizenSDK hardware authentication is still pending");
      return false;
    }
  }
  while (true) {
    uint64_t token = 0;
    citizensdk_prepared_wallet_handle_t prepared = 0;
    {
      std::lock_guard<std::mutex> lock(prepared_mutex_);
      if (prepared_.empty())
        break;
      token = prepared_.begin()->first;
      prepared = prepared_.begin()->second;
    }
    const int32_t code = citizensdk_prepared_wallet_release(handle_, prepared);
    if (code != kOk) {
      throw_sdk(env, code, "CitizenSDK prepared wallet is busy");
      return false;
    }
    std::lock_guard<std::mutex> lock(prepared_mutex_);
    const auto found = prepared_.find(token);
    if (found != prepared_.end() && found->second == prepared) {
      prepared_.erase(found);
    }
  }
  if (native_owner_ != nullptr) {
    if (capability_subscribed_) {
      const int32_t code = citizensdk_unsubscribe_capability_changes(handle_);
      if (code != kOk) {
        throw_sdk(env, code, "CitizenSDK capability monitor is busy");
        return false;
      }
      capability_subscribed_ = false;
    }
    if (callback_bound_) {
      const int32_t code =
          citizensdk_set_event_callback(handle_, nullptr, nullptr);
      if (code != kOk) {
        throw_sdk(env, code, "CitizenSDK callback could not be cleared");
        return false;
      }
      callback_bound_ = false;
    }
  }
  const int32_t code = citizensdk_destroy(handle_);
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK destruction failed");
    return false;
  }
  handle_ = 0;
  if (native_owner_ != nullptr) {
    env->DeleteGlobalRef(native_owner_);
    native_owner_ = nullptr;
  }
  return true;
}

void Host::remember_prepared(
    uint64_t token, citizensdk_prepared_wallet_handle_t handle) {
  std::lock_guard<std::mutex> lock(prepared_mutex_);
  prepared_.emplace(token, handle);
}

bool Host::prepared(
    uint64_t token, citizensdk_prepared_wallet_handle_t *out) const {
  std::lock_guard<std::mutex> lock(prepared_mutex_);
  const auto found = prepared_.find(token);
  if (found == prepared_.end())
    return false;
  *out = found->second;
  return true;
}

bool Host::forget_prepared(
    uint64_t token, citizensdk_prepared_wallet_handle_t *out) {
  std::lock_guard<std::mutex> lock(prepared_mutex_);
  const auto found = prepared_.find(token);
  if (found == prepared_.end())
    return false;
  *out = found->second;
  prepared_.erase(found);
  return true;
}

void Host::remember_vault_status(
    uint64_t operation_id, void *sdk_context,
    citizensdk_host_status_completion_v1_t completion) {
  std::lock_guard<std::mutex> lock(vault_status_mutex_);
  vault_status_operations_.emplace(operation_id,
                                   PendingVaultStatus{sdk_context, completion});
}

bool Host::reject_vault_status(uint64_t operation_id) {
  std::lock_guard<std::mutex> lock(vault_status_mutex_);
  return vault_status_operations_.erase(operation_id) == 1;
}

void Host::complete_vault_status(uint64_t operation_id,
                                                 int32_t error_code) {
  PendingVaultStatus pending{};
  {
    std::lock_guard<std::mutex> lock(vault_status_mutex_);
    const auto found = vault_status_operations_.find(operation_id);
    if (found == vault_status_operations_.end())
      return;
    pending = found->second;
    vault_status_operations_.erase(found);
  }
  complete_status(operation_id, pending.sdk_context, pending.completion,
                  error_code);
}

int32_t Host::inspect_wallets(citizensdk_request_id_t *out) {
  // 与真实请求接纳共锁，完成回调不能早于标记登记；不分配第二请求编号。 / It is locked with the real request acceptance, and the completion of the callback cannot be registered earlier than the mark registration; the second request number is not assigned.
  std::lock_guard<std::mutex> lock(inspection_mutex_);
  if (inspection_requests_.size() + wallet_inspections_.size() >= 64)
    return CITIZENSDK_ERROR_QUEUE_FULL;
  const auto code = citizensdk_get_wallet_state(handle_, out);
  if (code == kOk)
    inspection_requests_.insert(*out);
  return code;
}

bool Host::has_wallet_inspection(uint64_t result) const {
  std::lock_guard<std::mutex> lock(inspection_mutex_);
  return wallet_inspections_.count(result) != 0;
}

int32_t Host::release_wallet_inspection(uint64_t result) {
  std::lock_guard<std::mutex> lock(inspection_mutex_);
  if (wallet_inspections_.count(result) == 0)
    return CITIZENSDK_ERROR_NOT_FOUND;
  const auto code = citizensdk_result_release(result);
  if (code == kOk)
    wallet_inspections_.erase(result);
  return code;
}

bool Host::has_qr_review(uint64_t result) const {
  std::lock_guard<std::mutex> lock(qr_mutex_);
  return qr_reviews_.count(result) != 0;
}

void Host::release_qr_review(uint64_t result) {
  bool owned;
  {
    std::lock_guard<std::mutex> lock(qr_mutex_);
    owned = qr_reviews_.erase(result) != 0;
  }
  if (owned)
    citizensdk_result_release(result);
}

int32_t Host::release_completion(uint64_t result, bool keep) {
  if (has_qr_review(result)) {
    if (!keep)
      release_qr_review(result);
    return kOk;
  }
  if (has_wallet_inspection(result)) {
    return keep ? kOk : release_wallet_inspection(result);
  }
  citizensdk_result_info_t info{};
  info.struct_size = sizeof(info);
  info.abi_version = CITIZENSDK_ABI_VERSION;
  const auto status = citizensdk_result_get_info(result, &info);
  if (status != kOk)
    return status;
  if (!keep && info.error_code == kOk &&
      info.kind == CITIZENSDK_RESULT_PREPARED_WALLET) {
    citizensdk_prepared_wallet_info_t value{};
    value.struct_size = sizeof(value);
    value.abi_version = CITIZENSDK_ABI_VERSION;
    if (citizensdk_result_get_prepared_wallet(result, &value) == kOk) {
      citizensdk_prepared_wallet_handle_t owned{};
      forget_prepared(value.prepared_wallet, &owned);
      (void)citizensdk_prepared_wallet_release(handle_, value.prepared_wallet);
    }
  }
  if (!keep && info.error_code == kOk &&
      info.kind == CITIZENSDK_RESULT_PREPARED_TRANSACTION) {
    citizensdk_prepared_transaction_info_t value{};
    value.struct_size = sizeof(value);
    value.abi_version = CITIZENSDK_ABI_VERSION;
    if (citizensdk_result_get_prepared_transaction(result, &value) == kOk)
      (void)citizensdk_prepared_transaction_release(handle_,
                                                    value.prepared_transaction);
  }
  return citizensdk_result_release(result);
}

void Host::dispatch_event(const citizensdk_event_t &event) {
  if (native_owner_ == nullptr)
    return;
  ScopedEnv scoped(vm_);
  if (scoped.env == nullptr)
    return;
  JNIEnv *env = scoped.env;
  jclass type = env->GetObjectClass(native_owner_);
  if (event.event_type == CITIZENSDK_EVENT_REQUEST_COMPLETED) {
    citizensdk_result_info_t info{};
    info.struct_size = sizeof(info);
    info.abi_version = CITIZENSDK_ABI_VERSION;
    const auto status = citizensdk_result_get_info(event.result, &info);
    {
      std::lock_guard<std::mutex> lock(inspection_mutex_);
      const bool requested = inspection_requests_.erase(event.request_id) != 0;
      if (requested && status == kOk && info.error_code == kOk &&
          info.kind == CITIZENSDK_RESULT_WALLET_STATE)
        wallet_inspections_.insert(event.result);
    }
    if (status == kOk && info.error_code == kOk &&
        info.kind == CITIZENSDK_RESULT_QR_REVIEW) {
      std::lock_guard<std::mutex> lock(qr_mutex_);
      qr_reviews_.insert(event.result);
    }
    auto method = env->GetMethodID(type, "onNativeRequestCompleted", "(JJ)Z");
    const auto accepted =
        method ? env->CallBooleanMethod(native_owner_, method,
                                        static_cast<jlong>(event.request_id),
                                        static_cast<jlong>(event.result))
               : JNI_FALSE;
    if (accepted != JNI_TRUE || env->ExceptionCheck())
      release_completion(event.result, false);
  } else if (event.event_type == CITIZENSDK_EVENT_WATCH_UPDATE) {
    citizensdk_result_release(event.result);
  } else if (event.event_type == CITIZENSDK_EVENT_CAPABILITIES_CHANGED) {
    auto method = env->GetMethodID(type, "onNativeCapabilities", "(J)V");
    if (method)
      env->CallVoidMethod(native_owner_, method,
                          static_cast<jlong>(event.sequence));
  } else if (event.event_type == CITIZENSDK_EVENT_HISTORY_CHANGED &&
             event.request_id == 0 && event.result == 0 &&
             event.capability_revision == 0 && event.reserved == 0) {
    jmethodID method = env->GetMethodID(type, "onNativeHistoryChanged", "(J)V");
    if (method != nullptr)
      env->CallVoidMethod(native_owner_, method,
                          static_cast<jlong>(event.sequence));
  } else if (event.event_type == CITIZENSDK_EVENT_WALLET_CHANGED &&
             event.request_id == 0 && event.result == 0 &&
             event.capability_revision == 0 && event.reserved == 0) {
    jmethodID method = env->GetMethodID(type, "onNativeWalletChanged", "(J)V");
    if (method != nullptr)
      env->CallVoidMethod(native_owner_, method,
                          static_cast<jlong>(event.sequence));
  } else if (event.event_type == CITIZENSDK_EVENT_FINALIZED_BLOCK_CHANGED) {
    jboolean accepted = JNI_FALSE;
    if (event.request_id == 0 && event.result &&
        event.capability_revision == 0 && event.reserved == 0) {
      auto method =
          env->GetMethodID(type, "onNativeFinalizedBlockChanged", "(JJ)Z");
      if (method)
        accepted = env->CallBooleanMethod(native_owner_, method,
                                          static_cast<jlong>(event.sequence),
                                          static_cast<jlong>(event.result));
    }
    if (event.result && (accepted != JNI_TRUE || env->ExceptionCheck()))
      release_completion(event.result, false);
  } else if (event.event_type == CITIZENSDK_EVENT_LIFECYCLE_CHANGED) {
    citizensdk_lifecycle_t lifecycle = 0;
    if (citizensdk_get_lifecycle(handle_, &lifecycle) == kOk) {
      jmethodID method = env->GetMethodID(type, "onNativeLifecycle", "(JI)V");
      if (method != nullptr) {
        env->CallVoidMethod(native_owner_, method,
                            static_cast<jlong>(event.sequence),
                            static_cast<jint>(lifecycle));
      }
    }
  }
  if (env->ExceptionCheck())
    env->ExceptionClear();
  env->DeleteLocalRef(type);
}

} // namespace citizen::sdk::jni

// Core结果直接构造实际Kotlin模型；不产生第二份二进制业务协议。 / Core results directly construct the actual Kotlin model; it does not generate a second binary business protocol.
#include <array>
#include <climits>
#include <limits>
#include <string>
#include <vector>

namespace citizen::sdk::jni {
namespace {
struct JavaFailure {};
void checked(JNIEnv *env) {
  if (env->ExceptionCheck())
    throw JavaFailure{};
}
void require(JNIEnv *env, int32_t code) {
  if (code != CITIZENSDK_OK) {
    throw_sdk(env, code, "Core结果读取失败");
    throw JavaFailure{};
  }
}
template <class T> T output() {
  T value{};
  value.struct_size = sizeof(T);
  value.abi_version = CITIZENSDK_ABI_VERSION;
  return value;
}
jclass type(JNIEnv *env, const char *name) {
  auto value = env->FindClass(name);
  checked(env);
  if (!value)
    throw JavaFailure{};
  return value;
}
template <class... A>
jobject model(JNIEnv *env, const char *name, const char *signature, A... args) {
  auto clazz = type(env, (std::string("org/citizen/sdk/") + name).c_str());
  const auto init = env->GetMethodID(clazz, "<init>", signature);
  checked(env);
  auto value = env->NewObject(clazz, init, args...);
  env->DeleteLocalRef(clazz);
  checked(env);
  return value;
}
jstring decimal(JNIEnv *env, uint64_t value) {
  auto out = env->NewStringUTF(std::to_string(value).c_str());
  checked(env);
  return out;
}
jbyteArray bytes(JNIEnv *env, const uint8_t *data, uint64_t length) {
  if (length > INT_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core字节长度超界");
    throw JavaFailure{};
  }
  auto value = env->NewByteArray(static_cast<jsize>(length));
  checked(env);
  if (length)
    env->SetByteArrayRegion(value, 0, static_cast<jsize>(length),
                            reinterpret_cast<const jbyte *>(data));
  checked(env);
  return value;
}
jstring text(JNIEnv *env, const uint8_t *data, uint64_t length) {
  // Java String(byte[], UTF_8)正确处理NUL和非BMP字符，不把UTF-8误当modified / Java String(byte[], UTF_8) correctly handles NUL and non-BMP characters, and does not mistake UTF-8 for modified.
  // UTF-8。
  auto encoded = bytes(env, data, length);
  auto charset = type(env, "java/nio/charset/StandardCharsets");
  auto key =
      env->GetStaticFieldID(charset, "UTF_8", "Ljava/nio/charset/Charset;");
  checked(env);
  auto utf8 = env->GetStaticObjectField(charset, key);
  auto clazz = type(env, "java/lang/String");
  auto init =
      env->GetMethodID(clazz, "<init>", "([BLjava/nio/charset/Charset;)V");
  checked(env);
  auto value = static_cast<jstring>(env->NewObject(clazz, init, encoded, utf8));
  env->DeleteLocalRef(encoded);
  env->DeleteLocalRef(utf8);
  env->DeleteLocalRef(charset);
  env->DeleteLocalRef(clazz);
  checked(env);
  return value;
}
jstring text(JNIEnv *env, const std::vector<uint8_t> &value) {
  return text(env, value.data(), value.size());
}
jstring hex(JNIEnv *env, const uint8_t *data, size_t length) {
  constexpr char digits[] = "0123456789abcdef";
  std::string value = "0x";
  value.reserve(2 + length * 2);
  for (size_t i = 0; i < length; ++i) {
    value += digits[data[i] >> 4];
    value += digits[data[i] & 15];
  }
  auto result = env->NewStringUTF(value.c_str());
  checked(env);
  return result;
}
jobject number(JNIEnv *env, uint64_t value) {
  auto clazz = type(env, "java/lang/Long");
  auto method = env->GetStaticMethodID(clazz, "valueOf", "(J)Ljava/lang/Long;");
  checked(env);
  auto result =
      env->CallStaticObjectMethod(clazz, method, static_cast<jlong>(value));
  env->DeleteLocalRef(clazz);
  checked(env);
  return result;
}
jobject enumeration(JNIEnv *env, const char *name, uint32_t value,
                    uint32_t first = 1) {
  auto full = std::string("org/citizen/sdk/") + name;
  auto clazz = type(env, full.c_str());
  const auto signature = std::string("()[L") + full + ";";
  auto method = env->GetStaticMethodID(clazz, "values", signature.c_str());
  checked(env);
  auto all =
      static_cast<jobjectArray>(env->CallStaticObjectMethod(clazz, method));
  checked(env);
  auto count = env->GetArrayLength(all);
  if (value < first || value - first >= static_cast<uint32_t>(count)) {
    env->DeleteLocalRef(all);
    env->DeleteLocalRef(clazz);
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core枚举值超界");
    throw JavaFailure{};
  }
  auto result =
      env->GetObjectArrayElement(all, static_cast<jsize>(value - first));
  env->DeleteLocalRef(all);
  env->DeleteLocalRef(clazz);
  checked(env);
  return result;
}
struct List {
  JNIEnv *env;
  jobject value;
  jmethodID add;
  explicit List(JNIEnv *environment, uint32_t capacity) : env(environment) {
    if (capacity > INT_MAX) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core列表长度超界");
      throw JavaFailure{};
    }
    auto clazz = type(env, "java/util/ArrayList");
    auto init = env->GetMethodID(clazz, "<init>", "(I)V");
    add = env->GetMethodID(clazz, "add", "(Ljava/lang/Object;)Z");
    checked(env);
    value = env->NewObject(clazz, init, static_cast<jint>(capacity));
    env->DeleteLocalRef(clazz);
    checked(env);
  }
  void push(jobject item) {
    env->CallBooleanMethod(value, add, item);
    checked(env);
  }
};
struct Local {
  JNIEnv *env;
  explicit Local(JNIEnv *value) : env(value) {
    if (env->PushLocalFrame(64) < 0)
      throw JavaFailure{};
  }
  ~Local() { env->PopLocalFrame(nullptr); }
};
template <class Call>
std::vector<uint8_t> copy(JNIEnv *env, Call call,
                          uint64_t maximum = 64U * 1024U * 1024U) {
  uint64_t size = 0;
  require(env, call(nullptr, 0, &size));
  if (size > maximum || size > INT_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core缓冲长度超界");
    throw JavaFailure{};
  }
  std::vector<uint8_t> value(static_cast<size_t>(size));
  require(env, call(value.empty() ? nullptr : value.data(), size, &size));
  if (size != value.size()) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core缓冲长度变化");
    throw JavaFailure{};
  }
  return value;
}
jobject block(JNIEnv *env, const citizensdk_block_ref_t &value) {
  return model(env, "CitizenBlockRef",
               "([BLjava/lang/String;Lorg/citizen/sdk/CitizenFinality;)V",
               bytes(env, value.hash, 32), decimal(env, value.number),
               enumeration(env, "CitizenFinality", value.finality));
}
jobject amount(JNIEnv *env, const citizensdk_u128_t &value) {
  std::array<uint8_t, 16> magnitude{};
  for (size_t i = 0; i < 8; ++i) {
    magnitude[15 - i] = static_cast<uint8_t>(value.low >> (i * 8));
    magnitude[7 - i] = static_cast<uint8_t>(value.high >> (i * 8));
  }
  auto clazz = type(env, "java/math/BigInteger");
  auto init = env->GetMethodID(clazz, "<init>", "(I[B)V");
  auto method = env->GetMethodID(clazz, "toString", "()Ljava/lang/String;");
  checked(env);
  auto integer = env->NewObject(clazz, init, 1,
                                bytes(env, magnitude.data(), magnitude.size()));
  checked(env);
  auto decimalValue =
      static_cast<jstring>(env->CallObjectMethod(integer, method));
  checked(env);
  auto result =
      model(env, "CitizenU128", "(Ljava/lang/String;)V", decimalValue);
  env->DeleteLocalRef(clazz);
  env->DeleteLocalRef(integer);
  return result;
}
jobject balance(JNIEnv *env, const citizensdk_account_balance_info_t &value) {
  return model(
      env, "CitizenAccountBalance",
      "(Lorg/citizen/sdk/CitizenBlockRef;[BLorg/citizen/sdk/CitizenU128;Lorg/"
      "citizen/sdk/CitizenU128;Lorg/citizen/sdk/CitizenU128;)V",
      block(env, value.block), bytes(env, value.account_id.bytes, 32),
      amount(env, value.free_fen), amount(env, value.reserved_fen),
      amount(env, value.total_fen));
}
jobject execution(JNIEnv *env, const citizensdk_execution_info_t &value) {
  return model(
      env, "CitizenExecution",
      "(Lorg/citizen/sdk/CitizenExecutionStatus;JLorg/citizen/sdk/"
      "CitizenBlockRef;Ljava/lang/Long;Ljava/lang/Long;Ljava/lang/Long;)V",
      enumeration(env, "CitizenExecutionStatus", value.status),
      static_cast<jlong>(value.reason_or_dispatch_variant),
      value.has_block ? block(env, value.block) : nullptr,
      value.has_extrinsic_index ? number(env, value.extrinsic_index) : nullptr,
      value.has_module ? number(env, value.pallet_index) : nullptr,
      value.has_module ? number(env, value.error_index) : nullptr);
}
jobject profile(JNIEnv *env, uint64_t result) {
  auto info = output<citizensdk_wallet_profile_info_t>();
  require(env, citizensdk_result_get_wallet_profile(result, &info));
  if (!info.present)
    return nullptr;
  List accounts(env, info.account_count);
  for (uint32_t i = 0; i < info.account_count; ++i) {
    Local local(env);
    auto value = output<citizensdk_wallet_account_info_t>();
    uint64_t addressSize = 0, nameSize = 0;
    require(env, citizensdk_result_get_wallet_account(result, i, &value,
                                                      nullptr, 0, &addressSize,
                                                      nullptr, 0, &nameSize));
    if (addressSize > 128 || nameSize > 120) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core账户文本超界");
      throw JavaFailure{};
    }
    std::vector<uint8_t> address(static_cast<size_t>(addressSize)),
        name(static_cast<size_t>(nameSize));
    require(env, citizensdk_result_get_wallet_account(
                     result, i, &value, address.data(), addressSize,
                     &addressSize, name.data(), nameSize, &nameSize));
    accounts.push(model(
        env, "CitizenWalletAccount",
        "(J[BLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
        static_cast<jlong>(value.index), bytes(env, value.account_id.bytes, 32),
        text(env, address), name.empty() ? nullptr : text(env, name),
        decimal(env, value.created_at_millis),
        static_cast<jboolean>(value.is_active)));
  }
  auto name = copy(
      env,
      [&](auto b, auto n, auto r) {
        return citizensdk_wallet_profile_copy_name(result, b, n, r);
      },
      120);
  return model(env, "CitizenWalletProfile",
               "(Lorg/citizen/sdk/CitizenWalletOrigin;JLjava/lang/"
               "String;[B[BLjava/util/List;Ljava/lang/String;)V",
               enumeration(env, "CitizenWalletOrigin", info.origin),
               static_cast<jlong>(info.wallet_index),
               decimal(env, info.created_at_millis),
               bytes(env, info.master_account_id.bytes, 32),
               bytes(env, info.active_account_id.bytes, 32), accounts.value,
               text(env, name));
}
jobject wallet(JNIEnv *env, uint64_t result) {
  auto info = output<citizensdk_wallet_state_info_t>();
  require(env, citizensdk_result_get_wallet_state(result, &info));
  List accounts(env, info.account_count);
  for (uint32_t i = 0; i < info.account_count; ++i) {
    Local local(env);
    auto value = output<citizensdk_wallet_state_account_info_t>();
    uint64_t addressSize = 0, nameSize = 0;
    require(env, citizensdk_result_get_wallet_state_account(
                     result, i, &value, nullptr, 0, &addressSize, nullptr, 0,
                     &nameSize));
    if (addressSize > 128 || nameSize > 120) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core账户文本超界");
      throw JavaFailure{};
    }
    std::vector<uint8_t> address(static_cast<size_t>(addressSize)),
        name(static_cast<size_t>(nameSize));
    require(env, citizensdk_result_get_wallet_state_account(
                     result, i, &value, address.data(), addressSize,
                     &addressSize, name.data(), nameSize, &nameSize));
    accounts.push(model(
        env, "CitizenWalletStateAccount",
        "(Lorg/citizen/sdk/CitizenWalletSignMode;JLjava/lang/Long;[BLjava/lang/"
        "String;Ljava/lang/String;Ljava/lang/String;Z)V",
        enumeration(env, "CitizenWalletSignMode", value.sign_mode),
        static_cast<jlong>(value.wallet_index),
        value.has_account_index ? number(env, value.account_index) : nullptr,
        bytes(env, value.account_id.bytes, 32), text(env, address),
        text(env, name), decimal(env, value.created_at_millis),
        static_cast<jboolean>(value.is_default)));
  }
  uint32_t initialization = 0, count = 0, selected = 0;
  uint8_t pending = 0, present = 0;
  require(env, citizensdk_wallet_state_get_initialization(
                   result, &initialization, &pending));
  require(env, citizensdk_wallet_state_get_active_wallet(result, &present,
                                                         &selected));
  require(env, citizensdk_wallet_state_get_diagnostic_count(result, &count));
  List diagnostics(env, count);
  for (uint32_t i = 0; i < count; ++i) {
    Local local(env);
    auto value = output<citizensdk_wallet_diagnostic_info_v1_t>();
    require(env, citizensdk_wallet_state_get_diagnostic_at(result, i, &value));
    auto name = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_wallet_state_copy_diagnostic_text(result, i, 1, b,
                                                              n, r);
        },
        120);
    std::vector<uint8_t> address;
    if (value.has_cc58_address)
      address = copy(
          env,
          [&](auto b, auto n, auto r) {
            return citizensdk_wallet_state_copy_diagnostic_text(result, i, 2, b,
                                                                n, r);
          },
          128);
    jobject cleanup = nullptr;
    if (value.cleanup_account_count || value.delete_wallet_wide_key) {
      List identities(env, value.cleanup_account_count);
      for (uint32_t j = 0; j < value.cleanup_account_count; ++j) {
        Local item(env);
        citizensdk_account_id_t id{};
        require(env, citizensdk_wallet_state_get_diagnostic_cleanup_account(
                         result, i, j, &id));
        identities.push(bytes(env, id.bytes, 32));
      }
      cleanup = model(env, "CitizenWalletCleanupTargets",
                      "(Ljava/util/List;Z)V", identities.value,
                      static_cast<jboolean>(value.delete_wallet_wide_key));
    }
    diagnostics.push(model(
        env, "CitizenWalletDiagnostic",
        "(JLjava/lang/String;[BLjava/lang/String;ILorg/citizen/sdk/"
        "CitizenWalletSignMode;Lorg/citizen/sdk/CitizenWalletCleanupTargets;)V",
        static_cast<jlong>(value.wallet_index), text(env, name),
        bytes(env, value.account_id.bytes, 32),
        value.has_cc58_address ? text(env, address) : nullptr,
        static_cast<jint>(value.diagnostic_reason),
        value.sign_mode
            ? enumeration(env, "CitizenWalletSignMode", value.sign_mode)
            : nullptr,
        cleanup));
  }
  List removed(env, info.removed_account_count);
  for (uint32_t i = 0; i < info.removed_account_count; ++i) {
    Local local(env);
    citizensdk_account_id_t id{};
    require(env, citizensdk_wallet_state_get_removed_account(result, i, &id));
    removed.push(bytes(env, id.bytes, 32));
  }
  return model(env, "CitizenWalletState",
               "(Ljava/lang/String;Lorg/citizen/sdk/CitizenWalletProfile;Ljava/"
               "util/List;IZLjava/lang/Long;Ljava/util/List;Ljava/util/List;)V",
               decimal(env, info.revision), profile(env, result),
               accounts.value, static_cast<jint>(initialization),
               static_cast<jboolean>(pending),
               present ? number(env, selected) : nullptr, diagnostics.value, removed.value);
}
jobject signing(JNIEnv *env, uint64_t result, bool change) {
  uint32_t status = 0, transport = 0;
  uint64_t expires = 0, revision = 0;
  const uint8_t *account = nullptr;
  const uint8_t *hash = nullptr;
  auto normal = output<citizensdk_signing_outcome_info_t>();
  auto next = output<citizensdk_default_account_change_info_t>();
  uint64_t signatureSize = 0, sessionSize = 0, requestSize = 0;
  if (change) {
    require(env, citizensdk_result_get_default_account_change(
                     result, &next, nullptr, 0, &sessionSize, nullptr, 0,
                     &requestSize));
    status = next.status;
    transport = next.transport;
    expires = next.expires_at;
    revision = next.committed_revision;
    account = next.current_default_account_id.bytes;
    hash = next.payload_hash;
  } else {
    require(env, citizensdk_result_get_signing_outcome(
                     result, &normal, nullptr, 0, &signatureSize, nullptr, 0,
                     &sessionSize, nullptr, 0, &requestSize));
    status = normal.status;
    transport = normal.transport;
    expires = normal.expires_at;
    account = normal.account_id.bytes;
    hash = normal.payload_hash;
  }
  if (signatureSize > 5261 || sessionSize > 128 || requestSize > 2331) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core签名文本超界");
    throw JavaFailure{};
  }
  std::vector<uint8_t> signature(static_cast<size_t>(signatureSize)),
      session(static_cast<size_t>(sessionSize)),
      request(static_cast<size_t>(requestSize));
  if (change)
    require(env, citizensdk_result_get_default_account_change(
                     result, &next, session.data(), sessionSize, &sessionSize,
                     request.data(), requestSize, &requestSize));
  else
    require(env, citizensdk_result_get_signing_outcome(
                     result, &normal, signature.data(), signatureSize,
                     &signatureSize, session.data(), sessionSize, &sessionSize,
                     request.data(), requestSize, &requestSize));
  auto id = bytes(env, account, 32), digest = bytes(env, hash, 32);
  const char *prefix =
      change ? "CitizenDefaultAccountChangeOutcome$" : "CitizenSigningOutcome$";
  if (status == CITIZENSDK_SIGNING_COMPLETED) {
    if (change)
      return model(env, (std::string(prefix) + "Completed").c_str(),
                   "([B[BLjava/lang/String;)V", id, digest,
                   decimal(env, revision));
    return model(env, (std::string(prefix) + "Completed").c_str(),
                 "([B[BLorg/citizen/sdk/CitizenSignature;)V", id, digest,
                 model(env, "CitizenSignature", "([B)V",
                       bytes(env, signature.data(), signature.size())));
  }
  return model(env, (std::string(prefix) + "ExternalPending").c_str(),
               "([B[BLorg/citizen/sdk/CitizenExternalSignerTransport;Ljava/"
               "lang/String;Ljava/lang/String;Ljava/lang/String;)V",
               id, digest,
               enumeration(env, "CitizenExternalSignerTransport", transport),
               decimal(env, expires), text(env, session), text(env, request));
}
jobject history(JNIEnv *env, uint64_t result) {
  auto page = output<citizensdk_transaction_history_page_info_t>();
  require(env, citizensdk_result_get_transaction_history_page(result, &page));
  List records(env, page.record_count);
  for (uint32_t i = 0; i < page.record_count; ++i) {
    Local local(env);
    auto item = output<citizensdk_transaction_history_record_info_t>();
    auto reason = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_result_get_transaction_history_record(
              result, i, &item, b, n, r);
        },
        4096);
    records.push(model(
        env, "CitizenTransactionHistoryRecord",
        "([B[B[B[BLorg/citizen/sdk/CitizenTransactionHistoryStatus;Lorg/"
        "citizen/sdk/CitizenBlockRef;Lorg/citizen/sdk/CitizenExecution;[BLjava/"
        "lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        bytes(env, item.execution_id.bytes, 16),
        bytes(env, item.source_account_id.bytes, 32),
        bytes(env, item.call_data_hash, 32),
        bytes(env, item.transaction_hash, 32),
        enumeration(env, "CitizenTransactionHistoryStatus", item.status),
        item.has_block ? block(env, item.block) : nullptr,
        item.has_execution ? execution(env, item.execution) : nullptr,
        item.has_replacement_hash ? bytes(env, item.replacement_hash, 32)
                                  : nullptr,
        decimal(env, item.created_at_millis),
        decimal(env, item.updated_at_millis),
        reason.empty() ? nullptr : text(env, reason)));
  }
  return model(env, "CitizenTransactionHistoryPage",
               "(Ljava/lang/String;Ljava/util/List;[B)V",
               decimal(env, page.revision), records.value,
               page.has_next_before_execution_id
                   ? bytes(env, page.next_before_execution_id.bytes, 16)
                   : nullptr);
}
jobject transaction(JNIEnv *env, uint64_t result) {
  auto value = output<citizensdk_transaction_execution_info_t>();
  uint64_t sessionSize = 0, requestSize = 0, reasonSize = 0;
  require(env, citizensdk_result_get_transaction_execution(
                   result, &value, nullptr, 0, &sessionSize, nullptr, 0,
                   &requestSize, nullptr, 0, &reasonSize));
  if (sessionSize > 128 || requestSize > 2331 || reasonSize > 4096) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core交易文本超界");
    throw JavaFailure{};
  }
  std::vector<uint8_t> session(static_cast<size_t>(sessionSize)),
      request(static_cast<size_t>(requestSize)),
      reason(static_cast<size_t>(reasonSize));
  require(env, citizensdk_result_get_transaction_execution(
                   result, &value, session.data(), sessionSize, &sessionSize,
                   request.data(), requestSize, &requestSize, reason.data(),
                   reasonSize, &reasonSize));
  auto id = hex(env, value.execution_id, 16);
  auto source = bytes(env, value.source_account_id.bytes, 32);
  auto hash = bytes(env, value.call_data_hash, 32);
  if (value.status == CITIZENSDK_TRANSACTION_EXECUTION_EXTERNAL_PENDING)
    return model(
        env, "CitizenTransactionExecution$ExternalSigningPending",
        "(Ljava/lang/String;[B[BLjava/lang/String;Ljava/lang/String;)V", id,
        source, hash, decimal(env, value.expires_at), text(env, request));
  jobject conclusion = nullptr;
  if (value.status != CITIZENSDK_TRANSACTION_EXECUTION_POOL_REJECTED) {
    auto info = output<citizensdk_execution_info_t>();
    info.status =
        value.status == CITIZENSDK_TRANSACTION_EXECUTION_FINALIZED_SUCCESS
            ? CITIZENSDK_EXECUTION_SUCCESS
            : CITIZENSDK_EXECUTION_FAILED;
    info.reason_or_dispatch_variant = value.dispatch_variant;
    info.has_block = value.has_block;
    info.block = value.block;
    info.has_extrinsic_index = value.has_extrinsic_index;
    info.extrinsic_index = value.extrinsic_index;
    info.has_module = static_cast<uint8_t>(value.has_module_failure);
    info.pallet_index = value.pallet_index;
    info.error_index = value.error_index;
    conclusion = execution(env, info);
  }
  return model(
      env, "CitizenTransactionExecution$Completed",
      "(Ljava/lang/String;[B[B[BLorg/citizen/sdk/"
      "CitizenTransactionResolution;Lorg/citizen/sdk/CitizenExecution;Ljava/"
      "lang/String;[B)V",
      id, source, hash, bytes(env, value.transaction_hash, 32),
      enumeration(env, "CitizenTransactionResolution", value.status - 1),
      conclusion, reason.empty() ? nullptr : text(env, reason),
      value.has_replacement_hash ? bytes(env, value.replacement_hash, 32)
                                 : nullptr);
}
void failure(JNIEnv *env, uint64_t result, int32_t code) {
  auto message = copy(
      env,
      [&](auto b, auto n, auto r) {
        return citizensdk_result_copy_error_message(result, b, n, r);
      },
      65536);
  citizensdk_failure_stage_t stage = 0;
  require(env, citizensdk_result_get_failure_stage(result, &stage));
  auto exception = model(
      env, "CitizenSdkException",
      "(Lorg/citizen/sdk/CitizenSdkErrorCode;Ljava/lang/String;Ljava/lang/"
      "Throwable;Lorg/citizen/sdk/CitizenSdkFailureStage;)V",
      enumeration(env, "CitizenSdkErrorCode", static_cast<uint32_t>(code), 0),
      text(env, message), nullptr,
      enumeration(env, "CitizenSdkFailureStage", stage));
  env->Throw(static_cast<jthrowable>(exception));
  throw JavaFailure{};
}
jobject result_value(JNIEnv *env, Host *bridge,
                     uint64_t result) {
  auto info = output<citizensdk_result_info_t>();
  require(env, citizensdk_result_get_info(result, &info));
  if (info.error_code != CITIZENSDK_OK)
    failure(env, result, info.error_code);
  switch (info.kind) {
  case CITIZENSDK_RESULT_EMPTY: {
    auto clazz = type(env, "kotlin/Unit");
    auto field = env->GetStaticFieldID(clazz, "INSTANCE", "Lkotlin/Unit;");
    checked(env);
    auto value = env->GetStaticObjectField(clazz, field);
    env->DeleteLocalRef(clazz);
    checked(env);
    return value;
  }
  case CITIZENSDK_RESULT_BLOCK_REF: {
    auto value = output<citizensdk_block_ref_t>();
    require(env, citizensdk_result_get_block_ref(result, &value));
    return block(env, value);
  }
  case CITIZENSDK_RESULT_STORAGE_VALUE: {
    uint8_t present = 0;
    auto value = copy(env, [&](auto b, auto n, auto r) {
      return citizensdk_result_copy_storage(result, &present, b, n, r);
    });
    return present ? bytes(env, value.data(), value.size()) : nullptr;
  }
  case CITIZENSDK_RESULT_STORAGE_BATCH: {
    uint32_t count = 0;
    require(env, citizensdk_result_get_storage_batch_count(result, &count));
    List values(env, count);
    for (uint32_t i = 0; i < count; ++i) {
      Local local(env);
      uint8_t present = 0;
      auto value = copy(env, [&](auto b, auto n, auto r) {
        return citizensdk_result_copy_storage_batch_item(result, i, &present, b,
                                                         n, r);
      });
      values.push(present ? bytes(env, value.data(), value.size()) : nullptr);
    }
    return values.value;
  }
  case CITIZENSDK_RESULT_RUNTIME_CONTEXT: {
    auto value = output<citizensdk_runtime_context_info_t>();
    auto metadata = copy(env, [&](auto b, auto n, auto r) {
      return citizensdk_result_get_runtime_context(result, &value, b, n, r);
    });
    return model(env, "CitizenRuntimeContext",
                 "(Lorg/citizen/sdk/CitizenBlockRef;JJ[B)V",
                 block(env, value.block),
                 static_cast<jlong>(value.spec_version),
                 static_cast<jlong>(value.transaction_version),
                 bytes(env, metadata.data(), metadata.size()));
  }
  case CITIZENSDK_RESULT_EXPORTED_STATE: {
    auto value = output<citizensdk_exported_state_info_t>();
    auto database = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_result_get_exported_state(result, &value, b, n, r);
        },
        256U * 1024U);
    return model(
        env, "CitizenChainState", "(JLorg/citizen/sdk/CitizenBlockRef;[B)V",
        static_cast<jlong>(value.format_version), block(env, value.finalized),
        bytes(env, database.data(), database.size()));
  }
  case CITIZENSDK_RESULT_ACCOUNT_BALANCE: {
    auto value = output<citizensdk_account_balance_info_t>();
    require(env, citizensdk_result_get_account_balance(result, &value));
    return balance(env, value);
  }
  case CITIZENSDK_RESULT_ACCOUNT_NONCE: {
    auto value = output<citizensdk_account_nonce_info_t>();
    require(env, citizensdk_result_get_account_nonce(result, &value));
    return model(env, "CitizenAccountNonce",
                 "(Lorg/citizen/sdk/CitizenBlockRef;[BLjava/lang/String;)V",
                 block(env, value.best_block),
                 bytes(env, value.account_id.bytes, 32),
                 decimal(env, value.nonce));
  }
  case CITIZENSDK_RESULT_FEE_SNAPSHOT: {
    auto value = output<citizensdk_fee_snapshot_info_t>();
    require(env, citizensdk_result_get_fee_snapshot(result, &value));
    return model(env, "CitizenFeeSnapshot",
                 "(Lorg/citizen/sdk/CitizenBlockRef;JLorg/citizen/sdk/"
                 "CitizenU128;Lorg/citizen/sdk/CitizenU128;Lorg/citizen/sdk/CitizenU128;)V",
                 block(env, value.best_block),
                 static_cast<jlong>(value.fee_rate_parts),
                 amount(env, value.minimum_fee_fen),
                 amount(env, value.existential_deposit_fen),
                 amount(env, value.FLAT_FEE));
  }
  case CITIZENSDK_RESULT_WALLET_PROFILE:
    return profile(env, result);
  case CITIZENSDK_RESULT_WALLET_ACCOUNTS: {
    uint32_t count = 0;
    require(env, citizensdk_result_get_wallet_account_count(result, &count));
    List accounts(env, count);
    for (uint32_t i = 0; i < count; ++i) {
      Local local(env);
      auto value = output<citizensdk_wallet_account_info_t>();
      uint64_t addressSize = 0, nameSize = 0;
      require(env, citizensdk_result_get_wallet_account(
                       result, i, &value, nullptr, 0, &addressSize, nullptr, 0,
                       &nameSize));
      if (addressSize > 128 || nameSize > 120) {
        throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core账户文本超界");
        throw JavaFailure{};
      }
      std::vector<uint8_t> address(static_cast<size_t>(addressSize)),
          name(static_cast<size_t>(nameSize));
      require(env, citizensdk_result_get_wallet_account(
                       result, i, &value, address.data(), addressSize,
                       &addressSize, name.data(), nameSize, &nameSize));
      accounts.push(
          model(env, "CitizenWalletAccount",
                "(J[BLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
                static_cast<jlong>(value.index),
                bytes(env, value.account_id.bytes, 32), text(env, address),
                name.empty() ? nullptr : text(env, name),
                decimal(env, value.created_at_millis),
                static_cast<jboolean>(value.is_active)));
    }
    return accounts.value;
  }
  case CITIZENSDK_RESULT_SIGNATURE: {
    uint64_t required = 0;
    require(env, citizensdk_result_get_signature_bytes(result, nullptr, 0, &required));
    if (required != 64 && required != 5261) { throw std::runtime_error("invalid signature envelope"); }
    std::vector<uint8_t> value(required);
    require(env, citizensdk_result_get_signature_bytes(result, value.data(), value.size(), &required));
    return model(env, "CitizenSignature", "([B)V",
                 bytes(env, value.data(), value.size()));
  }
  case CITIZENSDK_RESULT_PREPARED_WALLET: {
    auto value = output<citizensdk_prepared_wallet_info_t>();
    require(env, citizensdk_result_get_prepared_wallet(result, &value));
    bridge->remember_prepared(value.prepared_wallet, value.prepared_wallet);
    return number(env, value.prepared_wallet);
  }
  case CITIZENSDK_RESULT_TRANSACTION_HISTORY_PAGE:
    return history(env, result);
  case CITIZENSDK_RESULT_ACCOUNT_BALANCES: {
    uint32_t count = 0;
    require(env, citizensdk_result_get_account_balance_count(result, &count));
    List values(env, count);
    for (uint32_t i = 0; i < count; ++i) {
      Local local(env);
      auto value = output<citizensdk_account_balance_info_t>();
      require(env, citizensdk_result_get_account_balance_at(result, i, &value));
      values.push(balance(env, value));
    }
    return values.value;
  }
  case CITIZENSDK_RESULT_QR_REVIEW:
  case CITIZENSDK_RESULT_QR_SIGNED:
    return text(env, copy(
                         env,
                         [&](auto b, auto n, auto r) {
                           return citizensdk_result_copy_qr(result, b, n, r);
                         },
                         65536));
  case CITIZENSDK_RESULT_WALLET_STATE:
    return wallet(env, result);
  case CITIZENSDK_RESULT_SIGNING_OUTCOME:
    return signing(env, result, false);
  case CITIZENSDK_RESULT_DEFAULT_ACCOUNT_CHANGE:
    return signing(env, result, true);
  case CITIZENSDK_RESULT_CHAIN_SYNC_STATUS: {
    auto value = output<citizensdk_chain_sync_status_info_t>();
    require(env, citizensdk_result_get_sync_status(result, &value));
    return model(env, "CitizenChainSyncStatus",
                 "(Ljava/lang/String;ZZLorg/citizen/sdk/CitizenBlockRef;Lorg/"
                 "citizen/sdk/CitizenBlockRef;)V",
                 decimal(env, value.peer_count),
                 static_cast<jboolean>(value.is_syncing),
                 static_cast<jboolean>(value.is_usable), block(env, value.best),
                 block(env, value.finalized));
  }
  case CITIZENSDK_RESULT_BLOCK_HEADER: {
    auto value = output<citizensdk_block_header_info_t>();
    auto digest = copy(
        env,
        [&](auto b, auto n, auto r) {
          return citizensdk_result_get_block_header(result, &value, b, n, r);
        },
        1024U * 1024U);
    return model(env, "CitizenBlockHeader",
                 "(Lorg/citizen/sdk/CitizenBlockRef;[B[B[B[B)V",
                 block(env, value.block), bytes(env, value.parent_hash, 32),
                 bytes(env, value.state_root, 32),
                 bytes(env, value.extrinsics_root, 32),
                 bytes(env, digest.data(), digest.size()));
  }
  case CITIZENSDK_RESULT_BLOCK_BODY: {
    auto value = output<citizensdk_block_body_info_t>();
    require(env, citizensdk_result_get_block_body_info(result, &value));
    List extrinsics(env, value.extrinsic_count);
    for (uint32_t i = 0; i < value.extrinsic_count; ++i) {
      Local local(env);
      auto item = copy(env, [&](auto b, auto n, auto r) {
        return citizensdk_result_copy_block_body_extrinsic(result, i, b, n, r);
      });
      extrinsics.push(bytes(env, item.data(), item.size()));
    }
    return model(env, "CitizenBlockBody",
                 "(Lorg/citizen/sdk/CitizenBlockRef;Ljava/util/List;)V",
                 block(env, value.block), extrinsics.value);
  }
  case CITIZENSDK_RESULT_PREPARED_TRANSACTION: {
    auto value = output<citizensdk_prepared_transaction_info_t>();
    require(env, citizensdk_result_get_prepared_transaction(result, &value));
    return model(env, "CitizenPreparedTransaction",
                 "(Ljava/lang/String;[B[BLorg/citizen/sdk/"
                 "CitizenBlockRef;JJLjava/lang/String;J)V",
                 hex(env, value.preparation_id, 16),
                 bytes(env, value.source_account_id.bytes, 32),
                 bytes(env, value.call_data_hash, 32),
                 block(env, value.best_block),
                 static_cast<jlong>(value.runtime_spec_number),
                 static_cast<jlong>(value.transaction_format_number),
                 decimal(env, value.nonce),
                 static_cast<jlong>(value.prepared_transaction));
  }
  case CITIZENSDK_RESULT_TRANSACTION_EXECUTION:
    return transaction(env, result);
  default:
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core结果类型不匹配");
    throw JavaFailure{};
  }
}
} // namespace
jobject read_result(JNIEnv *env, Host *bridge,
                    uint64_t result) {
  try {
    return result_value(env, bridge, result);
  } catch (const JavaFailure &) {
    return nullptr;
  } catch (...) {
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL, "Core结果构造失败");
    return nullptr;
  }
}

jobject read_capabilities(JNIEnv *env, uint64_t handle) {
  try {
    auto value = output<citizensdk_capability_snapshot_t>();
    require(env, citizensdk_get_capabilities(handle, &value));
    if (value.count != CITIZENSDK_CAPABILITY_COUNT) {
      throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "Core能力数量不匹配");
      throw JavaFailure{};
    }
    List statuses(env, value.count);
    for (uint32_t i = 0; i < value.count; ++i) {
      Local local(env);
      const auto &item = value.statuses[i];
      statuses.push(
          model(env, "CitizenCapabilityStatus",
                "(Lorg/citizen/sdk/CitizenCapabilityName;Lorg/citizen/sdk/"
                "CitizenCapabilityReason;ZZZZ)V",
                enumeration(env, "CitizenCapabilityName", item.name),
                enumeration(env, "CitizenCapabilityReason", item.reason, 0),
                static_cast<jboolean>(item.supported),
                static_cast<jboolean>(item.available),
                static_cast<jboolean>(item.enabled),
                static_cast<jboolean>(item.ready)));
    }
    return model(env, "CitizenSdkCapabilities",
                 "(Ljava/lang/String;Ljava/util/List;)V",
                 decimal(env, value.revision), statuses.value);
  } catch (const JavaFailure &) {
    return nullptr;
  } catch (...) {
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL, "Core能力构造失败");
    return nullptr;
  }
}
} // namespace citizen::sdk::jni

// 实现Android JNI到Core的调用、参数转换及受控资源交付。 / Implement calls from Android JNI to Core, argument conversion, and controlled resource delivery.

#include <algorithm>
#include <array>
#include <cstring>
#include <limits>
#include <memory>
#include <mutex>
#include <new>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

// Android 专用内部 Core 入口；Context 仅用于系统证书验证器初始化，不进入公开 C / Android dedicated internal Core entrance; Context is only used for system certificate verifier initialization, and does not enter public C
// ABI。
extern "C" int32_t citizensdk_android_init_tls(void *env, void *context);

namespace citizen::sdk::jni {
namespace {

constexpr jsize kMaxWalletSecretBytes = 1024;
constexpr jsize kMaxWalletAccountIndices = 1989;
// 热派生范围独立于批次和冷账户容量，按实际输入增长集合。 / The hot derivation range is independent of the batch and cold account capacity, and the growth set is set according to the actual input.
constexpr uint32_t kMaxWalletAccountIndex = 19890604;
constexpr uint32_t kMaxWalletAccounts = kMaxWalletAccountIndex + 1;
constexpr uint32_t kMaxColdAccounts = 1990;
constexpr uint32_t kMaxCatalogAccounts = kMaxWalletAccounts + kMaxColdAccounts;
constexpr size_t kMaxQrTextBytes = 2U * 1024U * 1024U;
constexpr size_t kMaxQrProjectionBytes = 3U * kMaxQrTextBytes;
constexpr size_t kMaxQrReviewBytes = kMaxQrTextBytes;
constexpr size_t kMaxQrImageBytes = 16U * 1024U * 1024U;
std::mutex g_bridges_mutex;
std::unordered_map<intptr_t, std::shared_ptr<Host>> g_bridges;

// 私有显示 context 不进入公开头或普通结果编码；只在 Core / Private display context does not enter the open header or ordinary result coding; only in Core
// 全生命周期请求结束后释放。 / Release after the full lifecycle request is completed.
struct PrivateKeyViewContext {
  JavaVM *vm;
  jobject owner;
  jmethodID display;
  jmethodID settled;
  jmethodID authorizing;
};

class PrivateKeyViewEnv final {
public:
  explicit PrivateKeyViewEnv(JavaVM *vm) : vm_(vm) {
    const jint code =
        vm_->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6);
    if (code == JNI_EDETACHED)
      attached_ = vm_->AttachCurrentThread(&env, nullptr) == JNI_OK;
    else if (code != JNI_OK)
      env = nullptr;
  }
  ~PrivateKeyViewEnv() {
    if (attached_)
      vm_->DetachCurrentThread();
  }
  JNIEnv *env = nullptr;

private:
  JavaVM *vm_;
  bool attached_ = false;
};

int32_t private_key_display(void *raw, uint64_t view_id,
                            citizensdk_bytes_view_t bytes) {
  auto *context = static_cast<PrivateKeyViewContext *>(raw);
  if (bytes.len != 32 || bytes.data == nullptr)
    return CITIZENSDK_ERROR_INTEGRITY;
  PrivateKeyViewEnv scope(context->vm);
  if (scope.env == nullptr)
    return CITIZENSDK_ERROR_UNAVAILABLE;
  // direct buffer 仅在同步调用期间借用 Rust 内存；JVM 立即转入 SDK / Direct buffer only borrows Rust memory during synchronous calls; JVM is immediately transferred to SDK
  // 自有可擦字符数组。 / It has its own array of erasable characters.
  auto buffer =
      scope.env->NewDirectByteBuffer(const_cast<uint8_t *>(bytes.data), 32);
  if (buffer == nullptr) {
    scope.env->ExceptionClear();
    return CITIZENSDK_ERROR_INTERNAL;
  }
  const jint code = scope.env->CallIntMethod(
      context->owner, context->display, static_cast<jlong>(view_id), buffer);
  scope.env->DeleteLocalRef(buffer);
  if (scope.env->ExceptionCheck()) {
    scope.env->ExceptionClear();
    return CITIZENSDK_ERROR_INTERNAL;
  }
  return code;
}

void private_key_settled(void *raw, uint64_t view_id, int32_t code) {
  auto *context = static_cast<PrivateKeyViewContext *>(raw);
  PrivateKeyViewEnv scope(context->vm);
  if (scope.env == nullptr)
    return;
  scope.env->CallVoidMethod(context->owner, context->settled,
                            static_cast<jlong>(view_id), code);
  if (scope.env->ExceptionCheck())
    scope.env->ExceptionClear();
}

int32_t private_key_authorizing(void *raw, uint64_t view_id,
                                uint64_t operation_id) {
  auto *context = static_cast<PrivateKeyViewContext *>(raw);
  PrivateKeyViewEnv scope(context->vm);
  if (scope.env == nullptr)
    return CITIZENSDK_ERROR_UNAVAILABLE;
  const jint code = scope.env->CallIntMethod(
      context->owner, context->authorizing, static_cast<jlong>(view_id),
      static_cast<jlong>(operation_id));
  if (scope.env->ExceptionCheck()) {
    scope.env->ExceptionClear();
    return CITIZENSDK_ERROR_INTERNAL;
  }
  return code;
}

std::shared_ptr<Host> bridge_from(JNIEnv *env, jlong raw) {
  const intptr_t key = static_cast<intptr_t>(raw);
  std::lock_guard<std::mutex> lock(g_bridges_mutex);
  const auto found = g_bridges.find(key);
  if (key == 0 || found == g_bridges.end()) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "CitizenSDK native session is closed");
    return {};
  }
  return found->second;
}


void secure_zero(std::vector<uint8_t> *bytes) {
  volatile uint8_t *cursor = bytes->data();
  for (size_t index = 0; index < bytes->size(); ++index)
    cursor[index] = 0;
  bytes->clear();
}

/** 持有 JNI 秘密数据副本，并在每条成功或错误返回路径上清除它。 / Owns a JNI secret copy and clears it on every success/error return path. */
class SensitiveBytes final {
public:
  SensitiveBytes() = default;
  ~SensitiveBytes() { secure_zero(&value_); }
  SensitiveBytes(const SensitiveBytes &) = delete;
  SensitiveBytes &operator=(const SensitiveBytes &) = delete;

  std::vector<uint8_t> *out() { return &value_; }
  const std::vector<uint8_t> &value() const { return value_; }

private:
  std::vector<uint8_t> value_;
};

bool take_wallet_secret(JNIEnv *env, jbyteArray source,
                        std::vector<uint8_t> *out) {
  if (source == nullptr) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet secret must not be null");
    return false;
  }
  const jsize length = env->GetArrayLength(source);
  if (env->ExceptionCheck())
    return false;
  if (length < 0 || length > kMaxWalletSecretBytes) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet secret exceeds 1024 UTF-8 bytes");
    return false;
  }
  out->resize(static_cast<size_t>(length));
  if (length != 0) {
    env->GetByteArrayRegion(source, 0, length,
                            reinterpret_cast<jbyte *>(out->data()));
  }
  return !env->ExceptionCheck();
}

template <typename Info> Info info_value() {
  Info value{};
  value.struct_size = sizeof(Info);
  value.abi_version = CITIZENSDK_ABI_VERSION;
  return value;
}

// 名称从同一Core结果有界复制，不能拿账户0标签替代钱包名称。 / The name is copied from the same Core result with a boundary, and the account 0 tag cannot replace the wallet name.

template <typename Call>
jlong begin_request(JNIEnv *env,
                    const std::shared_ptr<Host> &bridge,
                    Call call) {
  citizensdk_request_id_t request = 0;
  const int32_t code = call(bridge->handle(), &request);
  if (code != kOk || request == 0 ||
      request > static_cast<uint64_t>(std::numeric_limits<jlong>::max())) {
    if (code == kOk && request != 0) {
      // 核心接受了这项工作，但它的身份不能跨越Java 边界。 取消那个确切的请求，而不是创建一个孤儿。
      // The Core accepted the work but its identity cannot cross the Java
      // boundary. Cancel that exact request instead of creating an orphan.
      citizensdk_cancel_request(bridge->handle(), request);
    }
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTERNAL : code,
              "CitizenSDK request was rejected");
    return 0;
  }
  return static_cast<jlong>(request);
}

bool account(JNIEnv *env, jbyteArray source, citizensdk_account_id_t *out) {
  std::vector<uint8_t> bytes;
  if (!take_bytes(env, source, &bytes) || bytes.size() != 32) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenChain AccountId must contain 32 bytes");
    return false;
  }
  std::memcpy(out->bytes, bytes.data(), 32);
  return true;
}

bool block_ref(JNIEnv *env, jbyteArray hash, jlong number, jint finality,
               citizensdk_block_ref_t *out) {
  std::vector<uint8_t> bytes;
  if (!take_bytes(env, hash, &bytes) || bytes.size() != 32 ||
      (finality != CITIZENSDK_FINALITY_BEST &&
       finality != CITIZENSDK_FINALITY_FINALIZED)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenChain block reference is invalid");
    return false;
  }
  *out = info_value<citizensdk_block_ref_t>();
  std::memcpy(out->hash, bytes.data(), 32);
  out->number = static_cast<uint64_t>(number);
  out->finality = static_cast<uint32_t>(finality);
  return true;
}

bool accounts(JNIEnv *env, jbyteArray source, jint count,
              std::vector<citizensdk_account_id_t> *out,
              bool allow_empty = false, jint maximum = 1990) {
  std::vector<uint8_t> bytes;
  if (count < 0 || (!allow_empty && count == 0) || count > maximum ||
      !take_bytes(env, source, &bytes) ||
      bytes.size() != static_cast<size_t>(count) * 32) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenChain account array is invalid");
    return false;
  }
  out->resize(static_cast<size_t>(count));
  if (!bytes.empty())
    std::memcpy(out->data(), bytes.data(), bytes.size());
  return true;
}

// JNI方法---------------------------------------------------------------- / JNI methods ----------------------------------------------------------------


bool take_ascii(JNIEnv *env,jstring input,std::vector<uint8_t>*out,size_t limit) {
  if(!input)return false;
  const char *text=env->GetStringUTFChars(input,nullptr);
  if(!text)return false;
  const auto length=std::strlen(text);
  bool valid=length<=limit;
  if(valid)for(size_t i=0;i<length;++i)if(static_cast<unsigned char>(text[i])>=128){valid=false;break;}
  if(valid)out->assign(text,text+length);
  env->ReleaseStringUTFChars(input,text);
  return valid;
}
citizensdk_bytes_view_t network_view(const std::vector<uint8_t>&bytes) {
  return {bytes.empty()?nullptr:bytes.data(),static_cast<uint64_t>(bytes.size())};
}
template<class Copy> jbyteArray network_output(JNIEnv *env,Copy copy) {
  uint64_t length=0;auto code=copy(nullptr,0,&length);
  if(code!=CITIZENSDK_OK || length>16*1024*1024){throw_sdk(env,code?code:CITIZENSDK_ERROR_INTEGRITY,"SDK网络结果无效");return nullptr;}
  std::vector<uint8_t> bytes(static_cast<size_t>(length));
  code=copy(bytes.data(),length,&length);
  if(code!=CITIZENSDK_OK){throw_sdk(env,code,"SDK网络结果复制失败");return nullptr;}
  auto output=env->NewByteArray(static_cast<jsize>(length));
  if(output&&length)env->SetByteArrayRegion(output,0,static_cast<jsize>(length),reinterpret_cast<const jbyte*>(bytes.data()));
  return output;
}
jbyteArray native_network_info(JNIEnv*env,jobject,jstring country,jbyteArray data,jint modules) {
  std::vector<uint8_t> c,b;if(!take_ascii(env,country,&c,2)||!take_bytes(env,data,&b)){throw_sdk(env,CITIZENSDK_ERROR_INVALID_ARGUMENT,"国家输入无效");return nullptr;}
  return network_output(env,[&](uint8_t*out,uint64_t cap,uint64_t*n){return citizensdk_validate_network(network_view(c),network_view(b),static_cast<uint32_t>(modules),out,cap,n);});
}
jlong native_storage_open(JNIEnv*env,jobject,jstring country,jbyteArray data,jbyteArray root,jboolean isolated,jint modules) {
  std::vector<uint8_t> c,b,r;if(!take_ascii(env,country,&c,2)||!take_bytes(env,data,&b)||!take_bytes(env,root,&r)){throw_sdk(env,CITIZENSDK_ERROR_INVALID_ARGUMENT,"空间输入无效");return 0;}
  uint64_t handle=0;auto code=citizensdk_storage_open(network_view(c),network_view(b),network_view(r),isolated?1:0,static_cast<uint32_t>(modules),&handle);
  if(code!=CITIZENSDK_OK){
    uint64_t required=0;
    if(citizensdk_last_error_copy(nullptr,0,&required)==CITIZENSDK_OK && required>0 && required<4096){
      std::vector<uint8_t> message(static_cast<size_t>(required)+1,0);
      if(citizensdk_last_error_copy(message.data(),required,&required)==CITIZENSDK_OK){
        throw_sdk(env,code,reinterpret_cast<const char*>(message.data()));return 0;
      }
    }
    throw_sdk(env,code,"SDK空间认领失败");return 0;
  }return static_cast<jlong>(handle);
}
jbyteArray native_storage_info(JNIEnv*env,jobject,jlong handle) {
  return network_output(env,[&](uint8_t*out,uint64_t cap,uint64_t*n){return citizensdk_storage_info(static_cast<uint64_t>(handle),out,cap,n);});
}
void native_storage_close(JNIEnv*env,jobject,jlong handle) {
  auto code=citizensdk_storage_close(static_cast<uint64_t>(handle));if(code!=CITIZENSDK_OK)throw_sdk(env,code,"SDK空间关闭失败");
}

jlong native_create(JNIEnv *env, jobject, jobject context,
                    jobject host_services, jstring country,
                    jbyteArray network, jstring scope,
                    jint modules) {
  std::vector<uint8_t> country_bytes;
  std::vector<uint8_t> network_bytes;
  std::vector<uint8_t> scope_bytes;
  if (context == nullptr || host_services == nullptr ||
      !take_ascii(env, country, &country_bytes,2) ||
      !take_bytes(env, network, &network_bytes) ||
      !take_ascii(env, scope, &scope_bytes,256)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "CitizenSDK assets or host services are invalid");
    return 0;
  }
  // 链实例创建前完成 Android 系统证书验证器初始化；异常统一封闭成固定 SDK / Complete the initialization of the Android system certificate verifier before the chain instance is created; the exception is unifiedly closed into a fixed SDK
  // 错误。 / Wrong.
  if ((static_cast<uint32_t>(modules) & CITIZENSDK_MODULE_CHAIN) != 0) {
    jclass verifier =
        env->FindClass("org/rustls/platformverifier/CertificateVerifier");
    if (verifier == nullptr) {
      if (env->ExceptionCheck())
        env->ExceptionClear();
      throw_sdk(env, CITIZENSDK_ERROR_UNAVAILABLE,
                "Android TLS verifier component is missing");
      return 0;
    }
    env->DeleteLocalRef(verifier);
    if (citizensdk_android_init_tls(env, context) != CITIZENSDK_OK) {
      if (env->ExceptionCheck())
        env->ExceptionClear();
      throw_sdk(env, CITIZENSDK_ERROR_UNAVAILABLE,
                "Android TLS verifier initialization failed");
      return 0;
    }
  }
  JavaVM *vm = nullptr;
  if (env->GetJavaVM(&vm) != JNI_OK)
    return 0;
  auto bridge = std::shared_ptr<Host>(
      new (std::nothrow) Host(vm, env, host_services));
  if (!bridge) {
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL,
              "CitizenSDK JNI allocation failed");
    return 0;
  }
  if (!bridge->create(env, country_bytes, network_bytes, scope_bytes,
                      static_cast<uint32_t>(modules))) {
    return 0;
  }
  {
    std::lock_guard<std::mutex> lock(g_bridges_mutex);
    g_bridges.emplace(reinterpret_cast<intptr_t>(bridge.get()), bridge);
  }
  return static_cast<jlong>(reinterpret_cast<intptr_t>(bridge.get()));
}

void native_bind(JNIEnv *env, jclass, jlong raw, jobject owner) {
  if (auto bridge = bridge_from(env, raw))
    bridge->bind(env, owner);
}

jint native_lifecycle(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  citizensdk_lifecycle_t lifecycle = 0;
  const int32_t code = citizensdk_get_lifecycle(bridge->handle(), &lifecycle);
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK lifecycle query failed");
    return 0;
  }
  return static_cast<jint>(lifecycle);
}

jobject native_capabilities(JNIEnv *env, jclass, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge ? read_capabilities(env, bridge->handle()) : nullptr;
}
jobjectArray native_estimate_fee(JNIEnv *env, jclass, jlong raw, jlong result,
                               jlong low, jlong high) {
  auto bridge = bridge_from(env, raw);
  if (!bridge) return nullptr;
  try {
    const citizensdk_u128_t input{static_cast<uint64_t>(low), static_cast<uint64_t>(high)};
    citizensdk_u128_t fee{}, minimum{};
    require(env, citizensdk_result_estimate_fee(static_cast<uint64_t>(result), input, &fee, &minimum));
    auto clazz = type(env, "org/citizen/sdk/CitizenU128");
    auto values = env->NewObjectArray(2, clazz, nullptr);
    checked(env);
    auto fee_value = amount(env, fee), minimum_value = amount(env, minimum);
    env->SetObjectArrayElement(values, 0, fee_value);
    env->SetObjectArrayElement(values, 1, minimum_value);
    env->DeleteLocalRef(fee_value); env->DeleteLocalRef(minimum_value); env->DeleteLocalRef(clazz);
    checked(env);
    return values;
  } catch (const JavaFailure &) { return nullptr; }
  catch (...) { throw_sdk(env, CITIZENSDK_ERROR_INTERNAL, "Core fee estimation failed"); return nullptr; }
}

jobject native_read_result(JNIEnv *env, jclass, jlong raw, jlong result) {
  auto bridge = bridge_from(env, raw);
  return bridge ? read_result(env, bridge.get(), static_cast<uint64_t>(result))
                : nullptr;
}
void native_release_completion(JNIEnv *env, jclass, jlong raw, jlong result,
                               jboolean keep) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const auto code = bridge->release_completion(static_cast<uint64_t>(result),
                                               keep == JNI_TRUE);
  if (code != kOk)
    throw_sdk(env, code, "Core结果归还失败");
}

jlong native_refresh_capabilities(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_refresh_capabilities(handle, out);
               });
}

jlong native_start(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_start(handle, out);
               });
}

jlong native_stop(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_stop(handle, out);
               });
}

jboolean native_cancel(JNIEnv *env, jobject, jlong raw, jlong request_id) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || request_id <= 0)
    return JNI_FALSE;
  const int32_t code = citizensdk_cancel_request(
      bridge->handle(), static_cast<uint64_t>(request_id));
  if (code == kOk)
    return JNI_TRUE;
  if (code == CITIZENSDK_ERROR_NOT_FOUND ||
      code == CITIZENSDK_ERROR_INVALID_STATE)
    return JNI_FALSE;
  throw_sdk(env, code, "CitizenSDK request cannot be cancelled");
  return JNI_FALSE;
}

jlong native_finalized_head(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_finalized_head(handle, out);
               });
}

jlong native_sync_status(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_sync_status(handle, out);
               });
}

jlong native_best_head(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_best_head(handle, out);
               });
}

jlong native_finalized_block_at(JNIEnv *env, jobject, jlong raw, jlong number) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [number](auto handle, auto *out) {
                 return citizensdk_get_finalized_block_at(
                     handle, static_cast<uint64_t>(number), out);
               });
}

jlong native_resolve_finalized_block(JNIEnv *env, jobject, jlong raw,
                                     jbyteArray hash, jlong number) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> bytes;
  if (bridge == nullptr || !take_bytes(env, hash, &bytes) ||
      bytes.size() != 32) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "block hash must contain 32 bytes");
    return 0;
  }
  return begin_request(env, bridge, [&bytes, number](auto handle, auto *out) {
    return citizensdk_resolve_finalized_block(
        handle, bytes.data(), static_cast<uint64_t>(number), out);
  });
}

template <typename Call>
jlong native_block_request(JNIEnv *env, jlong raw, jbyteArray hash,
                           jlong number, jint finality, Call call) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block))
    return 0;
  return begin_request(env, bridge, [&block, &call](auto handle, auto *out) {
    return call(handle, &block, out);
  });
}

jlong native_block_header(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                          jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_block_header_at(
                                    handle, block, out);
                              });
}

jlong native_block_body(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                        jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_block_body_at(handle,
                                                                    block, out);
                              });
}

jlong native_runtime_context(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                             jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_runtime_context_at(
                                    handle, block, out);
                              });
}

jlong native_system_events(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                           jlong number, jint finality) {
  return native_block_request(env, raw, hash, number, finality,
                              [](auto handle, auto *block, auto *out) {
                                return citizensdk_get_system_events_at(
                                    handle, block, out);
                              });
}

jlong native_storage(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                     jlong number, jint finality, jbyteArray key) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      !take_bytes(env, key, &bytes) || bytes.empty() || bytes.size() > 4096) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "storage key is invalid");
    return 0;
  }
  return begin_request(env, bridge, [&block, &bytes](auto handle, auto *out) {
    return citizensdk_get_storage_at(handle, &block, view(bytes), out);
  });
}

jlong native_storage_batch(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                           jlong number, jint finality, jobjectArray keys) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      keys == nullptr)
    return 0;
  const jsize count = env->GetArrayLength(keys);
  if (env->ExceptionCheck() || count <= 0 || count > 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "storage key batch is invalid");
    return 0;
  }
  std::vector<std::vector<uint8_t>> owned(static_cast<size_t>(count));
  size_t total = 0;
  for (jsize index = 0; index < count; ++index) {
    auto item =
        static_cast<jbyteArray>(env->GetObjectArrayElement(keys, index));
    const bool copied =
        item != nullptr &&
        take_bytes(env, item, &owned[static_cast<size_t>(index)]);
    if (item != nullptr)
      env->DeleteLocalRef(item);
    const size_t length = owned[static_cast<size_t>(index)].size();
    if (!copied || length == 0 || length > 4096 ||
        total > 1024U * 1024U - length) {
      if (!env->ExceptionCheck())
        throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                  "storage key batch is invalid");
      return 0;
    }
    total += length;
  }
  std::vector<citizensdk_bytes_view_t> views;
  views.reserve(owned.size());
  for (const auto &item : owned)
    views.push_back(view(item));
  return begin_request(env, bridge, [&block, &views](auto handle, auto *out) {
    return citizensdk_get_storage_batch_at(
        handle, &block, views.data(), static_cast<uint32_t>(views.size()), out);
  });
}

jlong native_storage_keys_paged(JNIEnv *env, jobject, jlong raw,
                                jbyteArray hash, jlong number, jint finality,
                                jbyteArray prefix, jbyteArray start_key,
                                jint limit) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> prefix_bytes;
  std::vector<uint8_t> start_bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      !take_bytes(env, prefix, &prefix_bytes) || prefix_bytes.empty() ||
      prefix_bytes.size() > 4096 || limit <= 0 || limit > 1000 ||
      (start_key != nullptr &&
       (!take_bytes(env, start_key, &start_bytes) || start_bytes.empty() ||
        start_bytes.size() > 4096))) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "storage keys page request is invalid");
    return 0;
  }
  return begin_request(env, bridge,
                       [&block, &prefix_bytes, &start_bytes, start_key,
                        limit](auto handle, auto *out) {
                         return citizensdk_get_storage_keys_paged(
                             handle, &block, view(prefix_bytes),
                             start_key == nullptr ? 0 : 1, view(start_bytes),
                             static_cast<uint32_t>(limit), out);
                       });
}

jlong native_runtime_api(JNIEnv *env, jobject, jlong raw, jbyteArray hash,
                         jlong number, jint finality, jbyteArray method,
                         jbyteArray arguments) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> method_bytes;
  std::vector<uint8_t> argument_bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      !take_bytes(env, method, &method_bytes) || method_bytes.empty() ||
      method_bytes.size() > 128 ||
      !take_bytes(env, arguments, &argument_bytes) ||
      argument_bytes.size() > 1024U * 1024U) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "runtime API request is invalid");
    return 0;
  }
  return begin_request(
      env, bridge,
      [&block, &method_bytes, &argument_bytes](auto handle, auto *out) {
        return citizensdk_call_runtime_api(handle, &block, view(method_bytes),
                                           view(argument_bytes), out);
      });
}

jlong native_export_state(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_export_state(handle, out);
               });
}

jlong native_import_state(JNIEnv *env, jobject, jlong raw, jint format_version,
                          jbyteArray hash, jlong number, jint finality,
                          jbyteArray database) {
  auto bridge = bridge_from(env, raw);
  citizensdk_block_ref_t block{};
  std::vector<uint8_t> bytes;
  if (bridge == nullptr || !block_ref(env, hash, number, finality, &block) ||
      block.finality != CITIZENSDK_FINALITY_FINALIZED ||
      !take_bytes(env, database, &bytes) || bytes.empty() ||
      bytes.size() > 256U * 1024U) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "chain state is invalid");
    return 0;
  }
  return begin_request(
      env, bridge, [&block, &bytes, format_version](auto handle, auto *out) {
        return citizensdk_import_state(handle, &block,
                                       static_cast<uint32_t>(format_version),
                                       view(bytes), out);
      });
}

jbyteArray native_genesis_hash(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return nullptr;
  std::vector<uint8_t> output(32);
  const int32_t code =
      citizensdk_get_genesis_hash(bridge->handle(), output.data());
  if (code != kOk) {
    throw_sdk(env, code, "CitizenSDK genesis hash query failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

jlong native_balance(JNIEnv *env, jobject, jlong raw,
                     jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_get_finalized_account_balance(handle, &value, out);
  });
}

jlong native_balances(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes,
                      jint count) {
  auto bridge = bridge_from(env, raw);
  std::vector<citizensdk_account_id_t> values;
  if (bridge == nullptr || !accounts(env, account_bytes, count, &values, true))
    return 0;
  // 空列表也提交 Core，让模块与生命周期校验沿同一入口执行。 / The empty list is also submitted to Core, so that the module and the lifecycle check can be executed along the same entrance.
  return begin_request(env, bridge, [&values](auto handle, auto *out) {
    return citizensdk_get_finalized_account_balances(
        handle, values.data(), static_cast<uint32_t>(values.size()), out);
  });
}

jlong native_nonce(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_get_account_nonce(handle, &value, out);
  });
}

jlong native_fee(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_best_fee_snapshot(handle, out);
               });
}

jlong native_wallet_profile(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_wallet_profile(handle, out);
               });
}

jlong native_wallet_state(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_get_wallet_state(handle, out);
               });
}

jlong native_inspect_wallets(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr ? 0
                           : begin_request(env, bridge, [&](auto, auto *out) {
                               return bridge->inspect_wallets(out);
                             });
}

void native_release_wallet_inspection(JNIEnv *env, jobject, jlong raw,
                                      jlong token) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const auto code =
      token > 0
          ? bridge->release_wallet_inspection(static_cast<uint64_t>(token))
          : CITIZENSDK_ERROR_INVALID_HANDLE;
  if (code != kOk)
    throw_sdk(env, code, "钱包检查资源释放失败");
}

jlong native_change_diagnostic(JNIEnv *env, jobject, jlong raw, jlong token,
                               jlong index, jint action,
                               jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return 0;
  if (token <= 0 || index < 0 || static_cast<uint64_t>(index) > UINT32_MAX ||
      action < 1 || action > 3 ||
      !bridge->has_wallet_inspection(static_cast<uint64_t>(token))) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "钱包检查引用或目标无效");
    return 0;
  }
  std::vector<uint8_t> name;
  if (action == 2 &&
      (name_bytes == nullptr || env->GetArrayLength(name_bytes) > 120 ||
       !take_bytes(env, name_bytes, &name))) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "钱包名称无效");
    return 0;
  }
  return begin_request(env, bridge, [&](auto handle, auto *out) {
    if (action == 1)
      return citizensdk_repair_hot_wallet(handle, token,
                                          static_cast<uint32_t>(index), out);
    if (action == 2)
      return citizensdk_rename_diagnostic_wallet(
          handle, token, static_cast<uint32_t>(index), view(name), out);
    return citizensdk_delete_diagnostic_wallet(
        handle, token, static_cast<uint32_t>(index), out);
  });
}

jlong native_import_cold_id(JNIEnv *env, jobject, jlong raw,
                            jbyteArray account_bytes, jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> name;
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&value, &name](auto handle, auto *out) {
    return citizensdk_import_cold_account_id(handle, &value, view(name), out);
  });
}

jlong native_import_cold_cc58(JNIEnv *env, jobject, jlong raw,
                              jbyteArray address_bytes, jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> address;
  std::vector<uint8_t> name;
  if (bridge == nullptr || !take_bytes(env, address_bytes, &address) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&address, &name](auto handle, auto *out) {
    return citizensdk_import_cold_account_cc58(handle, view(address),
                                               view(name), out);
  });
}

jlong native_reorder_wallet(JNIEnv *env, jobject, jlong raw, jlong revision,
                            jbyteArray account_bytes, jint count) {
  auto bridge = bridge_from(env, raw);
  std::vector<citizensdk_account_id_t> values;
  if (bridge == nullptr ||
      !accounts(env, account_bytes, count, &values, false, kMaxCatalogAccounts))
    return 0;
  return begin_request(
      env, bridge, [&values, revision](auto handle, auto *out) {
        return citizensdk_reorder_wallet_accounts_without_default_change(
            handle, static_cast<uint64_t>(revision), values.data(),
            static_cast<uint32_t>(values.size()), out);
      });
}

jlong native_select_wallet(JNIEnv *env, jobject, jlong raw, jlong revision,
                           jlong index) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  if (index < 0 || static_cast<uint64_t>(index) > UINT32_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet index exceeds u32");
    return 0;
  }
  return begin_request(env, bridge, [revision, index](auto handle, auto *out) {
    return citizensdk_set_active_wallet(handle, static_cast<uint64_t>(revision),
                                        static_cast<uint32_t>(index), out);
  });
}

jlong native_rename_wallet(JNIEnv *env, jobject, jlong raw, jlong revision,
                           jlong index, jbyteArray bytes) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  if (index < 0 || static_cast<uint64_t>(index) > UINT32_MAX) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet index exceeds u32");
    return 0;
  }
  std::vector<uint8_t> name;
  if (!take_bytes(env, bytes, &name))
    return 0;
  return begin_request(
      env, bridge, [revision, index, &name](auto handle, auto *out) {
        return citizensdk_rename_wallet(handle, static_cast<uint64_t>(revision),
                                        static_cast<uint32_t>(index),
                                        view(name), out);
      });
}

jlong native_rename_any(JNIEnv *env, jobject, jlong raw,
                        jbyteArray account_bytes, jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> name;
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&value, &name](auto handle, auto *out) {
    return citizensdk_rename_account(handle, &value, view(name), out);
  });
}

jlong native_delete_any(JNIEnv *env, jobject, jlong raw,
                        jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_delete_account(handle, &value, out);
  });
}

jlongArray native_open_private_key_view(JNIEnv *env, jobject, jlong raw,
                                        jbyteArray account_bytes,
                                        jobject owner) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (!bridge || owner == nullptr || !account(env, account_bytes, &value))
    return nullptr;
  auto output = env->NewLongArray(3);
  if (output == nullptr)
    return nullptr;
  auto type = env->GetObjectClass(owner);
  auto display = env->GetMethodID(type, "receive", "(JLjava/nio/ByteBuffer;)I");
  auto settled = env->GetMethodID(type, "settled", "(JI)V");
  auto authorizing = env->GetMethodID(type, "authorizing", "(JJ)I");
  env->DeleteLocalRef(type);
  if (env->ExceptionCheck())
    return nullptr;
  auto context = std::unique_ptr<PrivateKeyViewContext>(new (
      std::nothrow) PrivateKeyViewContext{
      bridge->vm(), env->NewGlobalRef(owner), display, settled, authorizing});
  if (!context || context->owner == nullptr)
    return nullptr;
  citizensdk_private_key_receiver_v1_t view{};
  view.struct_size = sizeof(view);
  view.abi_version = CITIZENSDK_ABI_VERSION;
  view.context = context.get();
  view.receive = private_key_display;
  view.settled = private_key_settled;
  view.authorizing = private_key_authorizing;
  uint64_t view_id = 0;
  citizensdk_request_id_t request_id = 0;
  const int32_t code = citizensdk_private_key_open(
      bridge->handle(), &value, &view, &view_id, &request_id);
  if (code != CITIZENSDK_OK) {
    env->DeleteGlobalRef(context->owner);
    throw_sdk(env, code, "Private key view admission failed");
    return nullptr;
  }
  const jlong identities[] = {
      static_cast<jlong>(request_id), static_cast<jlong>(view_id),
      static_cast<jlong>(reinterpret_cast<intptr_t>(context.release()))};
  env->SetLongArrayRegion(output, 0, 3, identities);
  return output;
}

void native_reveal_private_key_view(JNIEnv *env, jobject, jlong raw,
                                    jlong view_id) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const int32_t code = citizensdk_private_key_reveal(bridge->handle(), view_id);
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Private key view reveal failed");
}
void native_cancel_private_key_view(JNIEnv *env, jobject, jlong raw,
                                    jlong view_id) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const int32_t code = citizensdk_private_key_cancel(bridge->handle(), view_id);
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Private key view cancellation failed");
}
void native_finish_private_key_view(JNIEnv *env, jobject, jlong raw,
                                    jlong view_id) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return;
  const int32_t code = citizensdk_private_key_finish(bridge->handle(), view_id);
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Private key view finish failed");
}
void native_release_private_key_view_context(JNIEnv *env, jobject, jlong raw) {
  auto context = std::unique_ptr<PrivateKeyViewContext>(
      reinterpret_cast<PrivateKeyViewContext *>(raw));
  if (context)
    env->DeleteGlobalRef(context->owner);
}

jlong native_set_active(JNIEnv *env, jobject, jlong raw,
                        jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_set_active_wallet_account(handle, &value, out);
  });
}

jlong native_rename(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes,
                    jbyteArray name_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> name;
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, name_bytes, &name))
    return 0;
  return begin_request(env, bridge, [&value, &name](auto handle, auto *out) {
    return citizensdk_rename_wallet_account(handle, &value, view(name), out);
  });
}

jlong native_delete_account(JNIEnv *env, jobject, jlong raw,
                            jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  if (bridge == nullptr || !account(env, account_bytes, &value))
    return 0;
  return begin_request(env, bridge, [&value](auto handle, auto *out) {
    return citizensdk_delete_wallet_account(handle, &value, out);
  });
}

jlong native_delete_wallet(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_delete_wallet(handle, out);
               });
}

// 普通清除与用户主动“签名并删除”共用 Core 清理，仅后者要求真实授权签名。 / Ordinary cleaning and the user's active "signature and deletion" shared Core cleaning, and only the latter requires a real authorization signature.
jlong native_sign_and_delete_wallet(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_sign_and_delete_wallet(handle, out);
               });
}

jlong native_reconcile(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  return bridge == nullptr
             ? 0
             : begin_request(env, bridge, [](auto handle, auto *out) {
                 return citizensdk_reconcile_wallet_cleanup(handle, out);
               });
}

jlong native_sign(JNIEnv *env, jobject, jlong raw, jbyteArray account_bytes,
                  jbyteArray message_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t value{};
  std::vector<uint8_t> message;
  if (message_bytes == nullptr ||
      env->GetArrayLength(message_bytes) > 16 * 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Sign payload exceeds 16 MiB");
    return 0;
  }
  if (bridge == nullptr || !account(env, account_bytes, &value) ||
      !take_bytes(env, message_bytes, &message))
    return 0;
  return begin_request(env, bridge, [&value, &message](auto handle, auto *out) {
    return citizensdk_sign_wallet_payload(handle, &value, view(message), out);
  });
}

// 通用签名故意将有效负载/域/操作视为 应用程序拥有的不透明值。 仅核心选择热库签名或 冷的外部会议。
// Generic signing deliberately treats payload/domain/action as
// application-owned opaque values. Core alone selects hot Vault signing or a
// cold external session.
jlong native_begin_signing(JNIEnv *env, jobject, jlong raw,
                           jbyteArray account_bytes, jbyteArray payload_bytes,
                           jint transform, jbyteArray domain_bytes,
                           jint transport, jint action, jlong ttl_seconds) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t account_id{};
  std::vector<uint8_t> payload;
  std::vector<uint8_t> domain;
  if (payload_bytes == nullptr ||
      env->GetArrayLength(payload_bytes) > 16 * 1024 * 1024 ||
      domain_bytes == nullptr || env->GetArrayLength(domain_bytes) > 32 ||
      action < 0 || action > 0xffff || ttl_seconds < 0) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Generic signing input is invalid");
    return 0;
  }
  if (bridge == nullptr || !account(env, account_bytes, &account_id) ||
      !take_bytes(env, payload_bytes, &payload) ||
      !take_bytes(env, domain_bytes, &domain))
    return 0;
  return begin_request(
      env, bridge,
      [&account_id, &payload, transform, &domain, transport, action,
       ttl_seconds](auto handle, auto *out) {
        return citizensdk_begin_signing(
            handle, &account_id, view(payload),
            static_cast<citizensdk_signing_transform_t>(transform),
            view(domain),
            static_cast<citizensdk_external_signer_transport_t>(transport),
            static_cast<uint16_t>(action), static_cast<uint64_t>(ttl_seconds),
            out);
      });
}

jlong native_consume_external_signature(JNIEnv *env, jobject, jlong raw,
                                        jbyteArray session_bytes,
                                        jbyteArray response_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session;
  std::vector<uint8_t> response;
  if (bridge == nullptr || !take_bytes(env, session_bytes, &session) ||
      !take_bytes(env, response_bytes, &response))
    return 0;
  return begin_request(env, bridge,
                       [&session, &response](auto handle, auto *out) {
                         return citizensdk_consume_external_signature(
                             handle, view(session), view(response), out);
                       });
}

jboolean native_cancel_signing_session(JNIEnv *env, jobject, jlong raw,
                                       jbyteArray session_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session;
  if (bridge == nullptr || !take_bytes(env, session_bytes, &session))
    return JNI_FALSE;
  uint8_t cancelled = 0;
  const int32_t code = citizensdk_cancel_signing_session(
      bridge->handle(), view(session), &cancelled);
  if (code != kOk || cancelled > 1) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "Generic signing session cancellation failed");
    return JNI_FALSE;
  }
  return cancelled == 0 ? JNI_FALSE : JNI_TRUE;
}

jlong native_begin_default_account_change(JNIEnv *env, jobject, jlong raw,
                                          jlong expected_revision,
                                          jbyteArray account_bytes, jint count,
                                          jlong ttl_seconds) {
  auto bridge = bridge_from(env, raw);
  std::vector<citizensdk_account_id_t> values;
  if (ttl_seconds < 0 || bridge == nullptr ||
      !accounts(env, account_bytes, count, &values, false, 256))
    return 0;
  return begin_request(
      env, bridge,
      [expected_revision, &values, ttl_seconds](auto handle, auto *out) {
        return citizensdk_begin_default_account_change(
            handle, static_cast<uint64_t>(expected_revision), values.data(),
            static_cast<uint32_t>(values.size()),
            static_cast<uint64_t>(ttl_seconds), out);
      });
}

jlong native_consume_default_account_change(JNIEnv *env, jobject, jlong raw,
                                            jbyteArray session_bytes,
                                            jbyteArray response_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session;
  std::vector<uint8_t> response;
  if (bridge == nullptr || !take_bytes(env, session_bytes, &session) ||
      !take_bytes(env, response_bytes, &response))
    return 0;
  return begin_request(env, bridge,
                       [&session, &response](auto handle, auto *out) {
                         return citizensdk_consume_default_account_change(
                             handle, view(session), view(response), out);
                       });
}

void native_validate_modules(JNIEnv *env, jclass, jint modules) {
  const int32_t code =
      citizensdk_validate_modules(static_cast<uint32_t>(modules));
  if (code != CITIZENSDK_OK)
    throw_sdk(env, code, "Invalid CitizenSDK modules");
}

// 验签无实例和金库依赖；JNI 只做有界公开输入复制与结果投影。 / Signature verification depends on neither an instance nor a vault; JNI only copies bounded public inputs and exposes results.
jboolean native_verify(JNIEnv *env, jclass, jbyteArray account_bytes,
                       jbyteArray signature_bytes, jbyteArray message_bytes) {
  citizensdk_account_id_t value{};
  std::vector<uint8_t> signature;
  std::vector<uint8_t> message;
  if (signature_bytes == nullptr ||
      (env->GetArrayLength(signature_bytes) != 64 && env->GetArrayLength(signature_bytes) != 5261) || message_bytes == nullptr ||
      env->GetArrayLength(message_bytes) > 16 * 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Verification input length is invalid");
    return JNI_FALSE;
  }
  if (!account(env, account_bytes, &value) ||
      !take_bytes(env, signature_bytes, &signature) ||
      !take_bytes(env, message_bytes, &message))
    return JNI_FALSE;
  uint8_t valid = 0;
  const int32_t code = citizensdk_verify_signature(&value, view(signature),
                                                   view(message), &valid);
  if (code != CITIZENSDK_OK) {
    throw_sdk(env, code, "CitizenSDK signature verification failed");
    return JNI_FALSE;
  }
  if (valid > 1) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY,
              "Invalid Core verification result");
    return JNI_FALSE;
  }
  return valid == 1 ? JNI_TRUE : JNI_FALSE;
}

jlong native_onchain_transfer(JNIEnv *env, jobject, jlong raw,
                              jbyteArray request_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> request;
  if (request_bytes == nullptr || env->GetArrayLength(request_bytes) <= 0 ||
      env->GetArrayLength(request_bytes) > 4096) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "Invalid transfer request size");
    return 0;
  }
  if (bridge == nullptr || !take_bytes(env, request_bytes, &request))
    return 0;
  return begin_request(env, bridge, [&request](auto handle, auto *out) {
    return citizensdk_onchain_transfer(handle, view(request), out);
  });
}

jlong native_citizenpay(JNIEnv *env, jobject, jlong raw, jbyteArray input) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> request;
  if (input == nullptr || env->GetArrayLength(input) <= 0 ||
      env->GetArrayLength(input) > 4096) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "Invalid CitizenPay request size");
    return 0;
  }
  if (bridge == nullptr || !take_bytes(env, input, &request))
    return 0;
  return begin_request(env, bridge, [&request](auto handle, auto *out) {
    return citizensdk_citizenpay(handle, view(request), out);
  });
}

jlong native_prepare_transaction(JNIEnv *env, jobject, jlong raw,
                                 jbyteArray source_bytes,
                                 jbyteArray call_data_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t source{};
  std::vector<uint8_t> call_data;
  if (call_data_bytes == nullptr || env->GetArrayLength(call_data_bytes) <= 0 ||
      env->GetArrayLength(call_data_bytes) > 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Transaction callData must contain 1..1 MiB bytes");
    return 0;
  }
  if (bridge == nullptr || !account(env, source_bytes, &source) ||
      !take_bytes(env, call_data_bytes, &call_data))
    return 0;
  return begin_request(env, bridge,
                       [&source, &call_data](auto handle, auto *out) {
                         return citizensdk_prepare_transaction(
                             handle, &source, view(call_data), out);
                       });
}

void native_release_prepared_transaction(JNIEnv *env, jobject, jlong raw,
                                         jlong token) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || token <= 0) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared transaction handle is invalid");
    return;
  }
  const int32_t code = citizensdk_prepared_transaction_release(
      bridge->handle(), static_cast<uint64_t>(token));
  if (code != kOk) {
    throw_sdk(env, code, "Prepared transaction release failed");
  }
}

jlong native_execute_prepared_transaction(JNIEnv *env, jobject, jlong raw,
                                          jlong token) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || token <= 0) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared transaction handle is invalid");
    return 0;
  }
  return begin_request(env, bridge, [token](auto handle, auto *out) {
    return citizensdk_execute_prepared_transaction(
        handle, static_cast<uint64_t>(token), out);
  });
}

jlong native_consume_prepared_transaction_qr(JNIEnv *env, jobject, jlong raw,
                                             jbyteArray id_bytes,
                                             jbyteArray response_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> id;
  std::vector<uint8_t> response;
  if (bridge == nullptr || !take_bytes(env, id_bytes, &id) || id.size() != 16 ||
      !take_bytes(env, response_bytes, &response) || response.empty()) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Execution id/QR_V1 response is invalid");
    return 0;
  }
  citizensdk_transaction_execution_id_t execution{};
  std::copy(id.begin(), id.end(), execution.bytes);
  return begin_request(
      env, bridge, [&execution, &response](auto handle, auto *out) {
        return citizensdk_transaction_execution_consume_qr_response(
            handle, &execution, view(response), out);
      });
}

void native_cancel_prepared_transaction_execution(JNIEnv *env, jobject,
                                                  jlong raw,
                                                  jbyteArray id_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> id;
  if (bridge == nullptr || !take_bytes(env, id_bytes, &id) || id.size() != 16) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Execution id is invalid");
    return;
  }
  citizensdk_transaction_execution_id_t execution{};
  std::copy(id.begin(), id.end(), execution.bytes);
  const auto code =
      citizensdk_transaction_execution_cancel(bridge->handle(), &execution);
  if (code != kOk)
    throw_sdk(env, code, "Transaction execution cancel failed");
}

jlong native_get_transaction_history(JNIEnv *env, jobject, jlong raw,
                                     jbyteArray before_bytes, jint limit) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || limit < 1 || limit > 100) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Transaction history limit is invalid");
    return 0;
  }
  citizensdk_transaction_execution_id_t before{};
  std::vector<uint8_t> bytes;
  const bool has_before = before_bytes != nullptr;
  if (has_before &&
      (!take_bytes(env, before_bytes, &bytes) || bytes.size() != 16)) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Transaction history cursor is invalid");
    return 0;
  }
  if (has_before)
    std::copy(bytes.begin(), bytes.end(), before.bytes);
  return begin_request(env, bridge,
                       [&before, has_before, limit](auto handle, auto *out) {
                         return citizensdk_get_transaction_history(
                             handle, has_before ? &before : nullptr,
                             static_cast<uint32_t>(limit), out);
                       });
}

jlong native_sync_transaction_history(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr)
    return 0;
  return begin_request(env, bridge, [](auto handle, auto *out) {
    return citizensdk_sync_transaction_history(handle, out);
  });
}

// 输入检查无持久化副作用，错误消息来自 Core 固定模板，不回显秘密。 / The input check has no persistent side effects. The error message comes from the Core fixed template and does not reveal the secret.
void wallet_input_error(JNIEnv *env, int32_t code) {
  if (code == kOk)
    return;
  uint64_t required = 0;
  std::vector<uint8_t> message;
  if (citizensdk_last_error_copy(nullptr, 0, &required) == kOk &&
      required < 4096) {
    message.resize(static_cast<size_t>(required) + 1, 0);
    if (citizensdk_last_error_copy(message.data(), required, &required) ==
        kOk) {
      throw_sdk(env, code, reinterpret_cast<const char *>(message.data()));
      return;
    }
  }
  throw_sdk(env, code, "Wallet input validation failed");
}

jintArray native_validate_wallet_input(JNIEnv *env, jobject, jint kind,
                                       jbyteArray input, jint words) {
  SensitiveBytes bytes;
  if (!take_wallet_secret(env, input, bytes.out()))
    return nullptr;
  auto validation = info_value<citizensdk_wallet_input_validation_v1_t>();
  const auto code = citizensdk_validate_wallet_input(
      static_cast<uint32_t>(kind), view(bytes.value()),
      static_cast<uint32_t>(words), &validation);
  if (code != kOk) {
    wallet_input_error(env, code);
    return nullptr;
  }
  const jint values[] = {static_cast<jint>(validation.reason),
                         validation.position == UINT32_MAX
                             ? -1
                             : static_cast<jint>(validation.position)};
  auto result = env->NewIntArray(2);
  if (result != nullptr)
    env->SetIntArrayRegion(result, 0, 2, values);
  return result;
}

jbyteArray native_word_suggestions(JNIEnv *env, jobject, jbyteArray input) {
  SensitiveBytes bytes;
  if (!take_wallet_secret(env, input, bytes.out()))
    return nullptr;
  uint64_t required = 0;
  auto code = citizensdk_wallet_word_suggestions(view(bytes.value()), nullptr,
                                                 0, &required);
  if (code != kOk) {
    wallet_input_error(env, code);
    return nullptr;
  }
  if (required > 128) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY,
              "Wallet suggestions exceed limit");
    return nullptr;
  }
  SensitiveBytes output;
  output.out()->resize(static_cast<size_t>(required));
  code = citizensdk_wallet_word_suggestions(
      view(bytes.value()), output.out()->data(), required, &required);
  if (code != kOk) {
    wallet_input_error(env, code);
    return nullptr;
  }
  auto result = env->NewByteArray(static_cast<jsize>(required));
  if (result != nullptr && required != 0)
    env->SetByteArrayRegion(
        result, 0, static_cast<jsize>(required),
        reinterpret_cast<const jbyte *>(output.value().data()));
  return result;
}

jlong native_prepare(JNIEnv *env, jobject, jlong raw, jint words,
                     jbyteArray password_bytes) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes password;
  if (bridge == nullptr ||
      !take_wallet_secret(env, password_bytes, password.out()))
    return 0;
  return begin_request(env, bridge, [&password, words](auto handle, auto *out) {
    return citizensdk_prepare_wallet_creation(
        handle, static_cast<uint32_t>(words), view(password.value()), out);
  });
}

jlong native_import(JNIEnv *env, jobject, jlong raw, jbyteArray mnemonic_bytes,
                    jbyteArray password_bytes) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes mnemonic;
  SensitiveBytes password;
  if (bridge == nullptr ||
      !take_wallet_secret(env, mnemonic_bytes, mnemonic.out()) ||
      !take_wallet_secret(env, password_bytes, password.out()))
    return 0;
  return begin_request(
      env, bridge, [&mnemonic, &password](auto handle, auto *out) {
        return citizensdk_import_wallet(handle, view(mnemonic.value()),
                                        view(password.value()), out);
      });
}

jlong native_add_accounts(JNIEnv *env, jobject, jlong raw,
                          jbyteArray mnemonic_bytes, jbyteArray password_bytes,
                          jintArray index_values, jint algorithm) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes mnemonic;
  SensitiveBytes password;
  std::vector<uint32_t> indices;
  if (bridge == nullptr ||
      !take_wallet_secret(env, mnemonic_bytes, mnemonic.out()) ||
      !take_wallet_secret(env, password_bytes, password.out()) ||
      !take_ints(env, index_values, &indices))
    return 0;
  return begin_request(
      env, bridge, [&mnemonic, &password, &indices, algorithm](auto handle, auto *out) {
        return citizensdk_add_wallet_accounts_with_algorithm(
            handle, view(mnemonic.value()), view(password.value()),
            indices.data(), static_cast<uint32_t>(indices.size()), static_cast<uint32_t>(algorithm), out);
      });
}

jlong native_add_next_account(JNIEnv *env, jobject, jlong raw,
                              jbyteArray mnemonic_bytes,
                              jbyteArray password_bytes, jint algorithm) {
  auto bridge = bridge_from(env, raw);
  SensitiveBytes mnemonic;
  SensitiveBytes password;
  if (bridge == nullptr ||
      !take_wallet_secret(env, mnemonic_bytes, mnemonic.out()) ||
      !take_wallet_secret(env, password_bytes, password.out()))
    return 0;
  return begin_request(
      env, bridge, [&mnemonic, &password, algorithm](auto handle, auto *out) {
        return citizensdk_add_next_wallet_account_with_algorithm(
            handle, view(mnemonic.value()), view(password.value()), static_cast<uint32_t>(algorithm), out);
      });
}

jbyteArray native_copy_prepared(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  citizensdk_prepared_wallet_handle_t prepared = 0;
  if (bridge == nullptr ||
      !bridge->prepared(static_cast<uint64_t>(token), &prepared)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared wallet is unknown or consumed");
    return nullptr;
  }
  uint64_t required = 0;
  int32_t code = citizensdk_prepared_wallet_copy_mnemonic(
      bridge->handle(), prepared, nullptr, 0, &required);
  if (code != kOk || required > 1024) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "Prepared recovery phrase is invalid");
    return nullptr;
  }
  std::vector<uint8_t> bytes(static_cast<size_t>(required));
  code = citizensdk_prepared_wallet_copy_mnemonic(
      bridge->handle(), prepared, bytes.data(), required, &required);
  if (code != kOk) {
    secure_zero(&bytes);
    throw_sdk(env, code, "Prepared recovery phrase could not be copied");
    return nullptr;
  }
  jbyteArray result = to_byte_array(env, bytes);
  secure_zero(&bytes);
  return result;
}

jlong native_commit_prepared(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  citizensdk_prepared_wallet_handle_t prepared = 0;
  if (bridge == nullptr ||
      !bridge->prepared(static_cast<uint64_t>(token), &prepared)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared wallet is unknown or consumed");
    return 0;
  }
  citizensdk_request_id_t request = 0;
  const int32_t code =
      citizensdk_commit_wallet_creation(bridge->handle(), prepared, &request);
  if (code != kOk) {
    throw_sdk(env, code, "Prepared wallet commit was rejected");
    return 0;
  }
  citizensdk_prepared_wallet_handle_t removed = 0;
  bridge->forget_prepared(static_cast<uint64_t>(token), &removed);
  if (request == 0 || request > static_cast<citizensdk_request_id_t>(
                                    std::numeric_limits<jlong>::max())) {
    if (request != 0)
      citizensdk_cancel_request(bridge->handle(), request);
    throw_sdk(env, CITIZENSDK_ERROR_INTERNAL,
              "Core returned a request ID outside the Android contract");
    return 0;
  }
  return static_cast<jlong>(request);
}

void native_release_prepared(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  citizensdk_prepared_wallet_handle_t prepared = 0;
  if (bridge == nullptr ||
      !bridge->forget_prepared(static_cast<uint64_t>(token), &prepared)) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_HANDLE,
              "Prepared wallet is unknown or consumed");
    return;
  }
  const int32_t code =
      citizensdk_prepared_wallet_release(bridge->handle(), prepared);
  if (code != kOk) {
    // 释放被拒绝并未消耗 Core 句柄；应恢复不透明的外观层令牌，让调用方能够重试，避免秘密资源失去所有者。
    // A rejected release did not consume the Core handle. Restore the opaque
    // facade token so the caller can retry instead of orphaning the secret.
    bridge->remember_prepared(static_cast<uint64_t>(token), prepared);
    throw_sdk(env, code, "Prepared wallet release failed");
  }
}

template <typename Call>
jbyteArray
qr_core_bytes(JNIEnv *env, const std::shared_ptr<Host> &bridge,
              Call call, size_t prefix = 0, size_t maximum = kMaxQrProjectionBytes) {
  (void)bridge; // 保持 Host/Core 租约贯穿两次变长输出调用。 / Keep the Host/Core lease running through two variable-length output calls.
  uint64_t required = 0;
  int32_t code = call(nullptr, 0, &required);
  if (code != kOk || required == 0 || required > maximum || prefix > 32) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "CitizenSDK QR output query failed");
    return nullptr;
  }
  std::vector<uint8_t> output(prefix + static_cast<size_t>(required));
  code = call(output.data() + prefix, required, &required);
  if (code != kOk || prefix + required != output.size()) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "CitizenSDK QR output copy failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

bool qr_input(JNIEnv *env, jbyteArray source, size_t maximum,
              std::vector<uint8_t> *out, const char *message) {
  if (source == nullptr || env->GetArrayLength(source) <= 0 ||
      static_cast<size_t>(env->GetArrayLength(source)) > maximum ||
      !take_bytes(env, source, out)) {
    if (!env->ExceptionCheck())
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, message);
    return false;
  }
  return true;
}

jbyteArray native_encode_signing_payload(JNIEnv *env, jclass, jint kind,
                                         jbyteArray fields_bytes,
                                         jbyteArray payload_bytes) {
  std::vector<uint8_t> fields, payload;
  if (kind < 1 || kind > 6 || fields_bytes == nullptr ||
      payload_bytes == nullptr || env->GetArrayLength(fields_bytes) > 4096 ||
      env->GetArrayLength(payload_bytes) > 16 * 1024 * 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Payload input boundary is invalid");
    return nullptr;
  }
  if (!take_bytes(env, fields_bytes, &fields) ||
      !take_bytes(env, payload_bytes, &payload))
    return nullptr;
  // 复用同一变长结果复制路径；纯编码没有Host/Core实例租约。 / Reuse the same variable length result to copy the path; pure coding without Host/Core instance lease.
  return qr_core_bytes(
      env, nullptr,
      [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
        return citizensdk_encode_signing_payload(static_cast<uint32_t>(kind),
                                                 view(fields), view(payload),
                                                 out, capacity, required);
      },
      0, 16 * 1024 * 1024);
}

jbyteArray native_qr_encode_document(JNIEnv *env, jobject, jlong raw,
                                     jbyteArray input_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> input;
  if (!bridge || !qr_input(env, input_bytes, kMaxQrProjectionBytes, &input,
                           "QR content boundary is invalid"))
    return nullptr;
  return qr_core_bytes(
      env, bridge,
      [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_encode_document(bridge->handle(), view(input), out,
                                             capacity, required);
      },
      0, kMaxQrProjectionBytes);
}

jbyteArray native_qr_prepare_account_authorization(JNIEnv *env, jobject,
                                                   jlong raw, jint action,
                                                   jbyteArray payload_bytes,
                                                   jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> payload, account;
  if (!bridge)
    return nullptr;
  if (payload_bytes == nullptr || account_bytes == nullptr ||
      env->GetArrayLength(payload_bytes) > 1920 ||
      env->GetArrayLength(account_bytes) > 1024) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Authorization input boundary is invalid");
    return nullptr;
  }
  if (!take_bytes(env, payload_bytes, &payload) ||
      !take_bytes(env, account_bytes, &account))
    return nullptr;
  return qr_core_bytes(
      env, bridge,
      [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_prepare_account_authorization(
            bridge->handle(), static_cast<uint32_t>(action), view(payload),
            view(account), out, capacity, required);
      },
      0, 65536);
}

// 公共文本传输会话，不读取Host/Core账户，不执行签名。 / Public text transmission session, do not read the Host/Core account, do not execute the signature.
jlong native_qr_transport_open(JNIEnv *env, jobject, jint mode, jbyteArray input) {
  std::vector<uint8_t> bytes;
  if (!take_bytes(env, input, &bytes) || bytes.size() > 2U * 1024U * 1024U) return 0;
  return static_cast<jlong>(citizensdk_qr_transport_open(static_cast<uint32_t>(mode), bytes.data(), bytes.size()));
}
jbyteArray native_qr_transport_step(JNIEnv *env, jobject, jlong handle, jbyteArray input) {
  std::vector<uint8_t> bytes;
  if (handle < 0 || static_cast<uint64_t>(handle) > UINT32_MAX || !take_bytes(env, input, &bytes) || bytes.size() > 2048) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT, "QR transport input is invalid"); return nullptr;
  }
  std::vector<uint8_t> output(2048);
  auto count = citizensdk_qr_transport_step(static_cast<uint32_t>(handle), bytes.data(), bytes.size(), output.data(), output.size());
  if (count < -1 && count >= -(2 * 1024 * 1024 + 2048)) {
    output.resize(static_cast<size_t>(-count));
    count = citizensdk_qr_transport_step(static_cast<uint32_t>(handle), bytes.data(), bytes.size(), output.data(), output.size());
  }
  if (count < 2 || static_cast<size_t>(count) > output.size()) {
    throw_sdk(env, CITIZENSDK_ERROR_INTEGRITY, "QR transport output is invalid"); return nullptr;
  }
  output.resize(static_cast<size_t>(count)); return to_byte_array(env, output);
}
void native_qr_transport_close(JNIEnv *, jobject, jlong handle) {
  if (handle > 0 && static_cast<uint64_t>(handle) <= UINT32_MAX) citizensdk_qr_transport_close(static_cast<uint32_t>(handle));
}

void native_qr_reset_scan(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (!bridge) return;
  const auto code = citizensdk_qr_reset_scan(bridge->handle());
  if (code != CITIZENSDK_OK) throw_sdk(env, code, "QR scan reset failed");
}

jbyteArray native_qr_parse(JNIEnv *env, jobject, jlong raw,
                           jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge ||
      !qr_input(env, text_bytes, kMaxQrTextBytes, &text, "QR text is invalid"))
    return nullptr;
  return qr_core_bytes(
      env, bridge,
      [&](uint8_t *output, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_parse(bridge->handle(), view(text), 0, output,
                                   capacity, required);
      },
      0, 65536);
}

jbyteArray native_qr_create_request(JNIEnv *env, jobject, jlong raw,
                                    jint action, jbyteArray account_bytes,
                                    jbyteArray payload_bytes, jlong ttl) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t signer{};
  std::vector<uint8_t> payload;
  if (!bridge || action <= 0 || action > 0xffff || ttl <= 0 || ttl > 300 ||
      !account(env, account_bytes, &signer) ||
      !qr_input(env, payload_bytes, kMaxQrReviewBytes, &payload,
                "QR review payload is invalid"))
    return nullptr;
  return qr_core_bytes(
      env, bridge, [&](uint8_t *output, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_create_sign_request(
            bridge->handle(), static_cast<uint16_t>(action), &signer,
            view(payload), static_cast<uint64_t>(ttl), output, capacity,
            required);
      });
}

jlong native_review_qr_request(JNIEnv *env, jobject, jlong raw,
                               jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge || !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                           "QR sign request is invalid"))
    return 0;
  return begin_request(env, bridge, [&text](auto handle, auto *out) {
    return citizensdk_review_qr_sign_request(handle, view(text), out);
  });
}

jlong native_sign_qr_request(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  if (!bridge)
    return 0;
  if (token <= 0 || !bridge->has_qr_review(static_cast<uint64_t>(token))) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "QR review is not owned by this SDK");
    return 0;
  }
  return begin_request(env, bridge, [token](auto handle, auto *out) {
    return citizensdk_sign_qr_request(handle, static_cast<uint64_t>(token),
                                      out);
  });
}

void native_release_qr_review(JNIEnv *env, jobject, jlong raw, jlong token) {
  auto bridge = bridge_from(env, raw);
  if (bridge && token > 0)
    bridge->release_qr_review(static_cast<uint64_t>(token));
}

// 非消费预检只调用同一Core验证，不把宿主布尔结果视为验签。 / Non-consumption pre-inspection only calls the same Core verification, and does not regard the host Boolean results as signature verification.
void native_qr_validate_response(JNIEnv *env, jobject, jlong raw,
                                 jbyteArray session_bytes,
                                 jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> session, text;
  if (!bridge ||
      !qr_input(env, session_bytes, 128, &session,
                "QR session ID is invalid") ||
      !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                "QR response is invalid"))
    return;
  const auto code = citizensdk_qr_validate_sign_response(
      bridge->handle(), view(session), view(text));
  if (code != kOk)
    throw_sdk(env, code, "QR response preflight failed");
}

jbyteArray native_qr_consume_response(JNIEnv *env, jobject, jlong raw,
                                      jbyteArray text_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge || !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                           "QR sign response is invalid"))
    return nullptr;
  return qr_core_bytes(env, bridge, [&](uint8_t *out, uint64_t capacity, uint64_t *required) {
      return citizensdk_qr_consume_sign_response_bytes(bridge->handle(), view(text), out, capacity, required);
  }, 0, 5261);
}

jboolean native_qr_cancel_request(JNIEnv *env, jobject, jlong raw,
                                  jbyteArray request_bytes) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> request;
  if (!bridge ||
      !qr_input(env, request_bytes, 128, &request, "QR request ID is invalid"))
    return JNI_FALSE;
  uint8_t cancelled = 0;
  const auto code = citizensdk_qr_cancel_sign_request(
      bridge->handle(), view(request), &cancelled);
  if (code != kOk || cancelled > 1) {
    throw_sdk(env, code == kOk ? CITIZENSDK_ERROR_INTEGRITY : code,
              "QR request cancellation failed");
    return JNI_FALSE;
  }
  return cancelled == 1 ? JNI_TRUE : JNI_FALSE;
}

jbyteArray native_qr_encode_account(JNIEnv *env, jobject, jlong raw,
                                    jbyteArray account_bytes) {
  auto bridge = bridge_from(env, raw);
  citizensdk_account_id_t account_id{};
  if (!bridge || !account(env, account_bytes, &account_id))
    return nullptr;
  return qr_core_bytes(
      env, bridge, [&](uint8_t *output, uint64_t capacity, uint64_t *required) {
        return citizensdk_qr_encode_account_id(bridge->handle(), &account_id,
                                               output, capacity, required);
      });
}

citizensdk_error_code_t qr_image_error(citizensdk_qr_image_status_t status) {
  switch (status) {
  case CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT:
  case CITIZENSDK_QR_IMAGE_CAPACITY_EXCEEDED:
    return CITIZENSDK_ERROR_INVALID_ARGUMENT;
  case CITIZENSDK_QR_IMAGE_NO_CODE:
    return CITIZENSDK_ERROR_NOT_FOUND;
  case CITIZENSDK_QR_IMAGE_MULTIPLE_CODES:
    return CITIZENSDK_ERROR_CONFLICT;
  case CITIZENSDK_QR_IMAGE_INVALID_UTF8:
    return CITIZENSDK_ERROR_DECODE;
  default:
    return CITIZENSDK_ERROR_INTERNAL;
  }
}

jbyteArray native_qr_decode_luminance(JNIEnv *env, jobject, jlong raw,
                                      jbyteArray data_bytes, jint width,
                                      jint height, jint stride, jboolean all) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> data;
  if (!bridge || width <= 0 || height <= 0 || stride <= 0 ||
      data_bytes == nullptr || env->GetArrayLength(data_bytes) <= 0 ||
      env->GetArrayLength(data_bytes) > static_cast<jsize>(kMaxQrImageBytes) ||
      !take_bytes(env, data_bytes, &data))
    return nullptr;
  size_t required = 0;
  const auto decode = all == JNI_TRUE ? citizensdk_qr_image_decode_luminance_all
                                      : citizensdk_qr_image_decode_luminance;
  const size_t maximum =
      all == JNI_TRUE ? 4 + 64 * (4 + kMaxQrTextBytes) : kMaxQrTextBytes;
  auto status = decode(data.data(), data.size(), static_cast<uint32_t>(width),
                       static_cast<uint32_t>(height),
                       static_cast<uint32_t>(stride), nullptr, 0, &required);
  if (status != CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL || required == 0 ||
      required > maximum) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR decode failed");
    return nullptr;
  }
  std::vector<uint8_t> output(required);
  status = decode(data.data(), data.size(), static_cast<uint32_t>(width),
                  static_cast<uint32_t>(height), static_cast<uint32_t>(stride),
                  output.data(), output.size(), &required);
  if (status != CITIZENSDK_QR_IMAGE_OK) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR decode failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

jbyteArray native_qr_encode_image(JNIEnv *env, jobject, jlong raw,
                                  jbyteArray text_bytes, jint scale) {
  auto bridge = bridge_from(env, raw);
  std::vector<uint8_t> text;
  if (!bridge || scale < 1 || scale > 16 ||
      !qr_input(env, text_bytes, kMaxQrTextBytes, &text,
                "QR text is invalid")) {
    if (!env->ExceptionCheck() && (scale < 1 || scale > 16))
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "QR scale must be 1..16");
    return nullptr;
  }
  uint32_t width = 0, height = 0;
  size_t required = 0;
  auto status = citizensdk_qr_image_encode_text(
      text.data(), text.size(), static_cast<uint32_t>(scale), nullptr, 0,
      &width, &height, &required);
  if (status != CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL || required == 0 ||
      required > kMaxQrImageBytes) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR encode failed");
    return nullptr;
  }
  std::vector<uint8_t> output(required + 8);
  for (uint32_t index = 0; index < 4; ++index) {
    output[index] = static_cast<uint8_t>(width >> (index * 8));
    output[index + 4] = static_cast<uint8_t>(height >> (index * 8));
  }
  status = citizensdk_qr_image_encode_text(
      text.data(), text.size(), static_cast<uint32_t>(scale), output.data() + 8,
      required, &width, &height, &required);
  if (status != CITIZENSDK_QR_IMAGE_OK) {
    throw_sdk(env, qr_image_error(status), "ZXing-C++ QR encode failed");
    return nullptr;
  }
  return to_byte_array(env, output);
}

void native_destroy(JNIEnv *env, jobject, jlong raw) {
  auto bridge = bridge_from(env, raw);
  if (bridge == nullptr || !bridge->destroy(env))
    return;
  {
    std::lock_guard<std::mutex> lock(g_bridges_mutex);
    g_bridges.erase(static_cast<intptr_t>(raw));
  }
}

void native_complete_vault_status(JNIEnv *env, jclass, jlong raw,
                                  jlong operation_id, jint error_code) {
  if (auto bridge = bridge_from(env, raw)) {
    bridge->complete_vault_status(static_cast<uint64_t>(operation_id),
                                  error_code);
  }
}

jint native_default_derivation(JNIEnv *, jclass) {
  return static_cast<jint>(citizensdk_default_account_algorithm());
}

const JNINativeMethod kMethods[] = {
    {const_cast<char *>("defaultAccountDerivation"), const_cast<char *>("()I"),
     reinterpret_cast<void *>(native_default_derivation)},
    {const_cast<char *>("nativeEstimateFee"), const_cast<char *>("(JJJJ)[Lorg/citizen/sdk/CitizenU128;"),
     reinterpret_cast<void *>(native_estimate_fee)},
    {const_cast<char *>("nativeReadResult"),
     const_cast<char *>("(JJ)Ljava/lang/Object;"),
     reinterpret_cast<void *>(native_read_result)},
    {const_cast<char *>("nativeReleaseCompletion"),
     const_cast<char *>("(JJZ)V"),
     reinterpret_cast<void *>(native_release_completion)},

    {const_cast<char *>("storeGeneration"),
     const_cast<char *>(
         "(Lorg/citizen/sdk/Host;II[B[B)Z"),
     reinterpret_cast<void *>(store_generation)},
    {const_cast<char *>("storeGenerations"),
     const_cast<char *>(
         "(Lorg/citizen/sdk/Host;)[B"),
     reinterpret_cast<void *>(store_generations)},
    {const_cast<char *>("validateModules"), const_cast<char *>("(I)V"),
     reinterpret_cast<void *>(native_validate_modules)},
    {const_cast<char *>("verifySignature"), const_cast<char *>("([B[B[B)Z"),
     reinterpret_cast<void *>(native_verify)},
    {const_cast<char *>("encodeSigningPayload"),
     const_cast<char *>("(I[B[B)[B"),
     reinterpret_cast<void *>(native_encode_signing_payload)},
    {const_cast<char *>("nativeNetworkInfo"),const_cast<char *>("(Ljava/lang/String;[BI)[B"),reinterpret_cast<void *>(native_network_info)},
    {const_cast<char *>("nativeStorageOpen"),const_cast<char *>("(Ljava/lang/String;[B[BZI)J"),reinterpret_cast<void *>(native_storage_open)},
    {const_cast<char *>("nativeStorageInfo"),const_cast<char *>("(J)[B"),reinterpret_cast<void *>(native_storage_info)},
    {const_cast<char *>("nativeStorageClose"),const_cast<char *>("(J)V"),reinterpret_cast<void *>(native_storage_close)},
    {const_cast<char *>("nativeCreate"),
     const_cast<char *>("(Landroid/content/Context;Lorg/citizen/sdk/"
                        "Host;Ljava/lang/String;[BLjava/lang/String;I)J"),
     reinterpret_cast<void *>(native_create)},
    {const_cast<char *>("nativeBind"),
     const_cast<char *>("(JLorg/citizen/sdk/CitizenSdk;)V"),
     reinterpret_cast<void *>(native_bind)},
    {const_cast<char *>("nativeLifecycle"), const_cast<char *>("(J)I"),
     reinterpret_cast<void *>(native_lifecycle)},
    {const_cast<char *>("nativeCapabilities"),
     const_cast<char *>("(J)Lorg/citizen/sdk/CitizenSdkCapabilities;"),
     reinterpret_cast<void *>(native_capabilities)},
    {const_cast<char *>("nativeRefreshCapabilities"),
     const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_refresh_capabilities)},
    {const_cast<char *>("nativeStart"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_start)},
    {const_cast<char *>("nativeStop"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_stop)},
    {const_cast<char *>("nativeCancel"), const_cast<char *>("(JJ)Z"),
     reinterpret_cast<void *>(native_cancel)},
    {const_cast<char *>("nativeGetFinalizedHead"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_finalized_head)},
    {const_cast<char *>("nativeGetSyncStatus"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_sync_status)},
    {const_cast<char *>("nativeGetBestHead"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_best_head)},
    {const_cast<char *>("nativeGetFinalizedBlockAt"),
     const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_finalized_block_at)},
    {const_cast<char *>("nativeResolveFinalizedBlock"),
     const_cast<char *>("(J[BJ)J"),
     reinterpret_cast<void *>(native_resolve_finalized_block)},
    {const_cast<char *>("nativeGetBlockHeader"), const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_block_header)},
    {const_cast<char *>("nativeGetBlockBody"), const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_block_body)},
    {const_cast<char *>("nativeGetRuntimeContext"),
     const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_runtime_context)},
    {const_cast<char *>("nativeGetStorage"), const_cast<char *>("(J[BJI[B)J"),
     reinterpret_cast<void *>(native_storage)},
    {const_cast<char *>("nativeGetStorageBatch"),
     const_cast<char *>("(J[BJI[[B)J"),
     reinterpret_cast<void *>(native_storage_batch)},
    {const_cast<char *>("nativeGetStorageKeysPaged"),
     const_cast<char *>("(J[BJI[B[BI)J"),
     reinterpret_cast<void *>(native_storage_keys_paged)},
    {const_cast<char *>("nativeCallRuntimeApi"),
     const_cast<char *>("(J[BJI[B[B)J"),
     reinterpret_cast<void *>(native_runtime_api)},
    {const_cast<char *>("nativeGetSystemEvents"),
     const_cast<char *>("(J[BJI)J"),
     reinterpret_cast<void *>(native_system_events)},
    {const_cast<char *>("nativeExportState"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_export_state)},
    {const_cast<char *>("nativeImportState"), const_cast<char *>("(JI[BJI[B)J"),
     reinterpret_cast<void *>(native_import_state)},
    {const_cast<char *>("nativeGetGenesisHash"), const_cast<char *>("(J)[B"),
     reinterpret_cast<void *>(native_genesis_hash)},
    {const_cast<char *>("nativeGetAccountBalance"),
     const_cast<char *>("(J[B)J"), reinterpret_cast<void *>(native_balance)},
    {const_cast<char *>("nativeGetAccountBalances"),
     const_cast<char *>("(J[BI)J"), reinterpret_cast<void *>(native_balances)},
    {const_cast<char *>("nativeGetAccountNonce"), const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_nonce)},
    {const_cast<char *>("nativeGetFeeSnapshot"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_fee)},
    {const_cast<char *>("nativeGetWalletProfile"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_wallet_profile)},
    {const_cast<char *>("nativeGetWalletState"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_wallet_state)},
    {const_cast<char *>("nativeInspectWallets"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_inspect_wallets)},
    {const_cast<char *>("nativeReleaseWalletInspection"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_wallet_inspection)},
    {const_cast<char *>("nativeChangeDiagnostic"),
     const_cast<char *>("(JJJI[B)J"),
     reinterpret_cast<void *>(native_change_diagnostic)},
    {const_cast<char *>("nativeImportColdAccountId"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_import_cold_id)},
    {const_cast<char *>("nativeImportColdAccountCc58"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_import_cold_cc58)},
    {const_cast<char *>("nativeReorderWalletAccounts"),
     const_cast<char *>("(JJ[BI)J"),
     reinterpret_cast<void *>(native_reorder_wallet)},
    {const_cast<char *>("nativeSetActiveWallet"), const_cast<char *>("(JJJ)J"),
     reinterpret_cast<void *>(native_select_wallet)},
    {const_cast<char *>("nativeRenameWallet"), const_cast<char *>("(JJJ[B)J"),
     reinterpret_cast<void *>(native_rename_wallet)},
    {const_cast<char *>("nativeRenameAccount"), const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_rename_any)},
    {const_cast<char *>("nativeDeleteAccount"), const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_delete_any)},
    {const_cast<char *>("nativeOpenPrivateKeyView"),
     const_cast<char *>(
         "(J[BLorg/citizen/sdk/PrivateKeyReceiver;)[J"),
     reinterpret_cast<void *>(native_open_private_key_view)},
    {const_cast<char *>("nativeRevealPrivateKeyView"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_reveal_private_key_view)},
    {const_cast<char *>("nativeCancelPrivateKeyView"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_cancel_private_key_view)},
    {const_cast<char *>("nativeFinishPrivateKeyView"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_finish_private_key_view)},
    {const_cast<char *>("nativeReleasePrivateKeyViewContext"),
     const_cast<char *>("(J)V"),
     reinterpret_cast<void *>(native_release_private_key_view_context)},
    {const_cast<char *>("nativeSetActiveWalletAccount"),
     const_cast<char *>("(J[B)J"), reinterpret_cast<void *>(native_set_active)},
    {const_cast<char *>("nativeRenameWalletAccount"),
     const_cast<char *>("(J[B[B)J"), reinterpret_cast<void *>(native_rename)},
    {const_cast<char *>("nativeDeleteWalletAccount"),
     const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_delete_account)},
    {const_cast<char *>("nativeDeleteWallet"), const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_delete_wallet)},
    {const_cast<char *>("nativeSignAndDeleteWallet"),
     const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_sign_and_delete_wallet)},
    {const_cast<char *>("nativeReconcileWalletCleanup"),
     const_cast<char *>("(J)J"), reinterpret_cast<void *>(native_reconcile)},
    {const_cast<char *>("nativeSignWalletPayload"),
     const_cast<char *>("(J[B[B)J"), reinterpret_cast<void *>(native_sign)},
    {const_cast<char *>("nativeBeginSigning"),
     const_cast<char *>("(J[B[BI[BIIJ)J"),
     reinterpret_cast<void *>(native_begin_signing)},
    {const_cast<char *>("nativeConsumeExternalSignature"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_consume_external_signature)},
    {const_cast<char *>("nativeCancelSigningSession"),
     const_cast<char *>("(J[B)Z"),
     reinterpret_cast<void *>(native_cancel_signing_session)},
    {const_cast<char *>("nativeBeginDefaultAccountChange"),
     const_cast<char *>("(JJ[BIJ)J"),
     reinterpret_cast<void *>(native_begin_default_account_change)},
    {const_cast<char *>("nativeConsumeDefaultAccountChange"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_consume_default_account_change)},
    {const_cast<char *>("nativeQrTransportOpen"), const_cast<char *>("(I[B)J"), reinterpret_cast<void *>(native_qr_transport_open)},
    {const_cast<char *>("nativeQrTransportStep"), const_cast<char *>("(J[B)[B"), reinterpret_cast<void *>(native_qr_transport_step)},
    {const_cast<char *>("nativeQrTransportClose"), const_cast<char *>("(J)V"), reinterpret_cast<void *>(native_qr_transport_close)},
    {const_cast<char *>("nativeQrResetScan"), const_cast<char *>("(J)V"), reinterpret_cast<void *>(native_qr_reset_scan)},
    {const_cast<char *>("nativeQrParse"), const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_parse)},
    {const_cast<char *>("nativeQrEncodeDocument"),
     const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_encode_document)},
    {const_cast<char *>("nativeQrPrepareAccountAuthorization"),
     const_cast<char *>("(JI[B[B)[B"),
     reinterpret_cast<void *>(native_qr_prepare_account_authorization)},
    {const_cast<char *>("nativeQrCreateSignRequest"),
     const_cast<char *>("(JI[B[BJ)[B"),
     reinterpret_cast<void *>(native_qr_create_request)},
    {const_cast<char *>("nativeReviewQrSignRequest"),
     const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_review_qr_request)},
    {const_cast<char *>("nativeSignQrRequest"), const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_sign_qr_request)},
    {const_cast<char *>("nativeReleaseQrReview"), const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_qr_review)},
    {const_cast<char *>("nativeQrValidateSignResponse"),
     const_cast<char *>("(J[B[B)V"),
     reinterpret_cast<void *>(native_qr_validate_response)},
    {const_cast<char *>("nativeQrConsumeSignResponse"),
     const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_consume_response)},
    {const_cast<char *>("nativeQrCancelSignRequest"),
     const_cast<char *>("(J[B)Z"),
     reinterpret_cast<void *>(native_qr_cancel_request)},
    {const_cast<char *>("nativeQrEncodeAccountId"),
     const_cast<char *>("(J[B)[B"),
     reinterpret_cast<void *>(native_qr_encode_account)},
    {const_cast<char *>("nativeQrDecodeLuminance"),
     const_cast<char *>("(J[BIIIZ)[B"),
     reinterpret_cast<void *>(native_qr_decode_luminance)},
    {const_cast<char *>("nativeQrEncode"), const_cast<char *>("(J[BI)[B"),
     reinterpret_cast<void *>(native_qr_encode_image)},
    {const_cast<char *>("nativeOnchainTransfer"),
     const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_onchain_transfer)},
    {const_cast<char *>("nativeCitizenPay"), const_cast<char *>("(J[B)J"),
     reinterpret_cast<void *>(native_citizenpay)},
    {const_cast<char *>("nativePrepareTransaction"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_prepare_transaction)},
    {const_cast<char *>("nativeReleasePreparedTransaction"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_prepared_transaction)},
    {const_cast<char *>("nativeExecutePreparedTransaction"),
     const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_execute_prepared_transaction)},
    {const_cast<char *>("nativeConsumePreparedTransactionQrResponse"),
     const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_consume_prepared_transaction_qr)},
    {const_cast<char *>("nativeCancelPreparedTransactionExecution"),
     const_cast<char *>("(J[B)V"),
     reinterpret_cast<void *>(native_cancel_prepared_transaction_execution)},
    {const_cast<char *>("nativeGetTransactionHistory"),
     const_cast<char *>("(J[BI)J"),
     reinterpret_cast<void *>(native_get_transaction_history)},
    {const_cast<char *>("nativeSyncTransactionHistory"),
     const_cast<char *>("(J)J"),
     reinterpret_cast<void *>(native_sync_transaction_history)},
    {const_cast<char *>("nativePrepareWalletCreation"),
     const_cast<char *>("(JI[B)J"), reinterpret_cast<void *>(native_prepare)},
    {const_cast<char *>("nativeValidateWalletInput"),
     const_cast<char *>("(I[BI)[I"),
     reinterpret_cast<void *>(native_validate_wallet_input)},
    {const_cast<char *>("nativeWalletWordSuggestions"),
     const_cast<char *>("([B)[B"),
     reinterpret_cast<void *>(native_word_suggestions)},
    {const_cast<char *>("nativeImportWallet"), const_cast<char *>("(J[B[B)J"),
     reinterpret_cast<void *>(native_import)},
    {const_cast<char *>("nativeAddWalletAccounts"),
     const_cast<char *>("(J[B[B[II)J"),
     reinterpret_cast<void *>(native_add_accounts)},
    {const_cast<char *>("nativeAddNextWalletAccount"),
     const_cast<char *>("(J[B[BI)J"),
     reinterpret_cast<void *>(native_add_next_account)},
    {const_cast<char *>("nativeCopyPreparedMnemonic"),
     const_cast<char *>("(JJ)[B"),
     reinterpret_cast<void *>(native_copy_prepared)},
    {const_cast<char *>("nativeCommitPreparedWallet"),
     const_cast<char *>("(JJ)J"),
     reinterpret_cast<void *>(native_commit_prepared)},
    {const_cast<char *>("nativeReleasePreparedWallet"),
     const_cast<char *>("(JJ)V"),
     reinterpret_cast<void *>(native_release_prepared)},
    {const_cast<char *>("nativeDestroy"), const_cast<char *>("(J)V"),
     reinterpret_cast<void *>(native_destroy)},
    {const_cast<char *>("completeVaultStatus"), const_cast<char *>("(JJI)V"),
     reinterpret_cast<void *>(native_complete_vault_status)},
};

} // namespace

void throw_sdk(JNIEnv *env, citizensdk_error_code_t code,
               const char *fallback_message) {
  jclass code_class = env->FindClass("org/citizen/sdk/CitizenSdkErrorCode");
  jmethodID from =
      code_class == nullptr
          ? nullptr
          : env->GetStaticMethodID(code_class, "fromValue",
                                   "(I)Lorg/citizen/sdk/CitizenSdkErrorCode;");
  jobject code_value =
      from == nullptr ? nullptr
                      : env->CallStaticObjectMethod(code_class, from, code);
  jclass exception_class =
      env->FindClass("org/citizen/sdk/CitizenSdkException");
  jmethodID constructor =
      exception_class == nullptr
          ? nullptr
          : env->GetMethodID(exception_class, "<init>",
                             "(Lorg/citizen/sdk/CitizenSdkErrorCode;Ljava/lang/"
                             "String;Ljava/lang/Throwable;)V");
  jstring message = env->NewStringUTF(fallback_message);
  if (!env->ExceptionCheck() && constructor != nullptr &&
      code_value != nullptr && message != nullptr) {
    jobject exception = env->NewObject(exception_class, constructor, code_value,
                                       message, nullptr);
    if (exception != nullptr)
      env->Throw(static_cast<jthrowable>(exception));
  }
  if (!env->ExceptionCheck()) {
    jclass fallback = env->FindClass("java/lang/IllegalStateException");
    if (fallback != nullptr)
      env->ThrowNew(fallback, fallback_message);
  }
}

bool take_bytes(JNIEnv *env, jbyteArray source, std::vector<uint8_t> *out) {
  if (source == nullptr)
    return false;
  const jsize length = env->GetArrayLength(source);
  out->resize(static_cast<size_t>(length));
  if (length != 0) {
    env->GetByteArrayRegion(source, 0, length,
                            reinterpret_cast<jbyte *>(out->data()));
  }
  return !env->ExceptionCheck();
}

bool take_ints(JNIEnv *env, jintArray source, std::vector<uint32_t> *out) {
  if (source == nullptr)
    return false;
  const jsize length = env->GetArrayLength(source);
  if (length <= 0 || length > kMaxWalletAccountIndices) {
    throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
              "Wallet index list must contain 1..1989 items");
    return false;
  }
  std::vector<jint> values(static_cast<size_t>(length));
  env->GetIntArrayRegion(source, 0, length, values.data());
  if (env->ExceptionCheck())
    return false;
  out->reserve(values.size());
  std::unordered_set<jint> seen;
  seen.reserve(values.size());
  for (const jint value : values) {
    if (value < 1 || static_cast<uint32_t>(value) > kMaxWalletAccountIndex ||
        !seen.insert(value).second) {
      throw_sdk(env, CITIZENSDK_ERROR_INVALID_ARGUMENT,
                "Wallet indices must be unique values in 1..19890604");
      return false;
    }
    out->push_back(static_cast<uint32_t>(value));
  }
  return true;
}

jbyteArray to_byte_array(JNIEnv *env, const std::vector<uint8_t> &bytes) {
  if (bytes.size() > static_cast<size_t>(std::numeric_limits<jsize>::max()))
    return nullptr;
  jbyteArray result = env->NewByteArray(static_cast<jsize>(bytes.size()));
  if (result != nullptr && !bytes.empty()) {
    env->SetByteArrayRegion(result, 0, static_cast<jsize>(bytes.size()),
                            reinterpret_cast<const jbyte *>(bytes.data()));
  }
  return result;
}

// 单项与批量只共享公开余额结构的编码，不在 JNI 计算或查询链状态。 / Only the code of the public balance structure is shared between single items and batches, and the status of the JNI calculation or query chain is not.

} // namespace citizen::sdk::jni

extern "C" JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *) {
  JNIEnv *env = nullptr;
  if (vm->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6) != JNI_OK)
    return JNI_ERR;
  jclass type = env->FindClass("org/citizen/sdk/Bindings");
  if (type == nullptr)
    return JNI_ERR;
  const jint result = env->RegisterNatives(
      type, citizen::sdk::jni::kMethods,
      static_cast<jint>(sizeof(citizen::sdk::jni::kMethods) /
                        sizeof(citizen::sdk::jni::kMethods[0])));
  env->DeleteLocalRef(type);
  return result == JNI_OK ? JNI_VERSION_1_6 : JNI_ERR;
}

// 公开同步纯值入口：只展平C参数，CC58、SCALE和事件校验仍由同一Core执行。
// 输入仅在调用期间借用；输出沿Core的空缓冲查询合同，不含终止NUL。
extern "C" JNIEXPORT int32_t citizensdk_cc58_encode_flat(
    const uint8_t *country, uint64_t country_size,
    const uint8_t *config, uint64_t config_size,
    const uint8_t *account, uint8_t *output, uint64_t capacity,
    uint64_t *required) {
  return citizensdk_cc58_encode({country, country_size}, {config, config_size},
      reinterpret_cast<const citizensdk_account_id_t *>(account), output,
      capacity, required);
}

extern "C" JNIEXPORT int32_t citizensdk_cc58_decode_flat(
    const uint8_t *country, uint64_t country_size,
    const uint8_t *config, uint64_t config_size,
    const uint8_t *address, uint64_t address_size, uint8_t *account) {
  return citizensdk_cc58_decode({country, country_size}, {config, config_size},
      {address, address_size}, reinterpret_cast<citizensdk_account_id_t *>(account));
}

extern "C" JNIEXPORT int32_t citizensdk_chain_codec_flat(
    const uint8_t *metadata, uint64_t metadata_size,
    const uint8_t *request, uint64_t request_size,
    uint8_t *output, uint64_t capacity, uint64_t *required) {
  return citizensdk_chain_codec({metadata, metadata_size}, {request, request_size},
      output, capacity, required);
}

extern "C" JNIEXPORT int32_t citizensdk_decode_system_events_flat(
    const uint8_t *metadata, uint64_t metadata_size,
    const uint8_t *events, uint64_t events_size,
    uint8_t *output, uint64_t capacity, uint64_t *required) {
  return citizensdk_decode_system_events({metadata, metadata_size}, {events, events_size},
      output, capacity, required);
}
