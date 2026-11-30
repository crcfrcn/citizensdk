// 平台无关部分直接验证生产UserAuth的回调状态所有权；不冒充WBF/TPM实机。 / The unrelated part of the platform directly verifies the ownership of the callback state of the production UserAuth; it does not pretend to be a WBF/TPM real machine.
#include "security.hpp"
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
#include "../host/host.hpp"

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
